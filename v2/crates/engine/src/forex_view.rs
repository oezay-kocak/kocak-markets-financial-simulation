//! Call-local filtering and stable sorting; materialize only the visible FX page.
use crate::{
    finance_view::{ForexRow, currency_code, currency_strengths},
    world_start::GenesisWorld,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
};

#[derive(Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub search: String,
    pub currency: String,
    pub sort: String,
    pub descending: bool,
    pub offset: usize,
}
#[derive(Serialize)]
pub struct Page {
    pub world_id: String,
    pub step: u64,
    pub rows: Vec<ForexRow>,
    pub total: usize,
    pub currencies: Vec<String>,
    pub strengths: Vec<Value>,
}
struct Row<'a> {
    source: Cow<'a, str>,
    base: &'a str,
    quote: &'a str,
    rate: f64,
    change: f64,
}
pub fn page(w: &GenesisWorld, request: &Request) -> Page {
    let book = &w.finance.opening;
    // Codes/strengths are computed once per currency, never once per pair.
    let mut names: HashSet<&str> = book.waehrungen_staerke.keys().map(String::as_str).collect();
    for h in &book.forex_history {
        if !h.pair.contains("BTC") {
            if let Some((a, b)) = h.pair.split_once('/') {
                names.extend([a, b]);
            }
        }
    }
    let codes: HashMap<_, _> = names.iter().map(|&n| (n, currency_code(n))).collect();
    let strengths: HashMap<_, _> = names
        .iter()
        .map(|&n| (n, crate::investor_market::strength(w, n)))
        .collect();
    let mut currencies = HashSet::new();
    let mut sources: BTreeMap<Cow<'_, str>, (Option<&[_]>, &str, &str)> = BTreeMap::new();
    let query = request.search.trim().to_lowercase();
    let matches = |a: &str, b: &str| {
        let a = codes[a].as_str();
        let b = codes[b].as_str();
        (request.currency.is_empty() || a == request.currency || b == request.currency)
            && (query.is_empty() || format!("{a}/{b} {a} {b}").to_lowercase().contains(&query))
    };
    for h in &book.forex_history {
        if h.pair.contains("BTC") {
            continue;
        }
        let Some((a, b)) = h.pair.split_once('/') else {
            continue;
        };
        currencies.extend([codes[a].as_str(), codes[b].as_str()]);
        if matches(a, b) {
            sources.entry(Cow::Borrowed(h.pair.as_str())).or_insert((
                Some(h.points.as_slice()),
                a,
                b,
            ));
        }
    }
    for a in book.waehrungen_staerke.keys() {
        for b in book.waehrungen_staerke.keys() {
            if a == b || a.contains("BTC") || b.contains("BTC") {
                continue;
            }
            currencies.extend([codes[a.as_str()].as_str(), codes[b.as_str()].as_str()]);
            if matches(a, b) {
                sources
                    .entry(Cow::Owned(format!("{a}/{b}")))
                    .or_insert((None, a, b));
            }
        }
    }
    let mut rows: Vec<_> = sources
        .into_iter()
        .map(|(source, (history, a, b))| {
            let h = history.unwrap_or(&[]);
            let av = crate::investor_market::currency_strength(&book.waehrungen_staerke,a);
            let bv = crate::investor_market::currency_strength(&book.waehrungen_staerke,b);
            let current = if bv != 0. { av / bv } else { 1. };
            let first = if w.daily.clock.is_some() {
                h.last().map_or(current, |p| p.0)
            } else if h.len() >= 2 {
                h[h.len() - 2].0
            } else {
                current
            };
            let last = if w.daily.clock.is_some() {
                strengths[a] / strengths[b]
            } else {
                h.last().map_or(current, |p| p.0)
            };
            Row {
                source,
                base: &codes[a],
                quote: &codes[b],
                rate: last,
                change: if first != 0. {
                    (last - first) / first * 100.
                } else {
                    0.
                },
            }
        })
        .collect();
    // The old forex() first sorted display pairs; JS then used stable sorting.
    // Catalog currency codes contain uppercase ASCII letters only, so code
    // order agrees with localeCompare. Retain source order for duplicate codes.
    let pair_order =
        |a: &Row<'_>, b: &Row<'_>| a.base.cmp(b.base).then_with(|| a.quote.cmp(b.quote));
    rows.sort_by(pair_order);
    rows.sort_by(|a, b| {
        let n = match request.sort.as_str() {
            "base" => a.base.cmp(b.base),
            "quote" => a.quote.cmp(b.quote),
            "rate" => a
                .rate
                .partial_cmp(&b.rate)
                .unwrap_or(std::cmp::Ordering::Equal),
            "change_percent" => a
                .change
                .partial_cmp(&b.change)
                .unwrap_or(std::cmp::Ordering::Equal),
            _ => pair_order(a, b),
        };
        if request.descending { n.reverse() } else { n }
    });
    Page {
        world_id: w.config.world_id.clone(),
        step: crate::world_clock::step_id(w),
        total: rows.len(),
        rows: rows
            .into_iter()
            .skip(request.offset)
            .take(100)
            .map(|r| ForexRow {
                pair: format!("{}/{}", r.base, r.quote),
                base: r.base.into(),
                quote: r.quote.into(),
                source_pair: r.source.into_owned(),
                rate: r.rate,
                change_percent: r.change,
            })
            .collect(),
        currencies: {
            let mut values: Vec<_> = currencies.into_iter().map(str::to_owned).collect();
            values.sort();
            values
        },
        strengths: currency_strengths(w),
    }
}
