//! Read-only V1 Qt financial queries. Explicit asset identity avoids ticker collisions.
use crate::{
    investor_market::InvestorQuote,
    world_start::GenesisWorld,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub fn number(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}
pub fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}
fn display_catalog() -> &'static Value {
    static C: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        serde_json::from_str(include_str!("../data/v1-financial-display.json")).unwrap()
    })
}
pub fn label(s: &str) -> String {
    display_catalog()["translations"][s]
        .as_str()
        .unwrap_or(s)
        .into()
}
pub fn display_text(s: &str) -> String {
    static REFERENCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let optimized=!*REFERENCE.get_or_init(||std::env::var_os("KM_P43_REFERENCE").is_some());
    static TERMS: std::sync::OnceLock<Vec<(&str, &str, [u64; 4])>> = std::sync::OnceLock::new();
    let terms = TERMS.get_or_init(|| {
        let mut terms: Vec<_> = display_catalog()["translations"].as_object().unwrap()
            .iter().map(|(s,t)| (s.as_str(),t.as_str().unwrap())).collect();
        terms.sort_by_key(|(s, _)| std::cmp::Reverse(s.chars().count()));
        terms.into_iter().map(|(s,t)|(s,t,text_pairs(s))).collect()
    });
    let mut out = s.to_string();
    let mut pairs=if optimized {text_pairs(&out)}else{[0;4]};
    for &(s, t, required) in terms {
        // A missing hashed adjacent byte pair proves a literal cannot occur.
        // Collisions only retain an unnecessary original contains() check.
        if (!optimized || s.len()<=out.len() && required.iter().zip(pairs).all(|(need,have)|need & have == *need)) && out.contains(s) {
            if let Some(translated)=replace_display_term(&out,s,t){
                out=translated;
                if optimized {pairs=text_pairs(&out);}
            }
        }
    }
    out
}
fn replace_display_term(text:&str,source:&str,target:&str)->Option<String>{
    if source==target{return None;}
    if source.is_empty(){return Some(text.replace(source,target));}
    let boundaries=|at:usize|{
        text[..at].chars().next_back().is_none_or(|c|!c.is_alphanumeric()&&c!='_')
        &&text[at+source.len()..].chars().next().is_none_or(|c|!c.is_alphanumeric()&&c!='_')
    };
    let mut matches=text.match_indices(source).filter(|(at,_)|boundaries(*at)).peekable();
    matches.peek()?;let mut out=String::with_capacity(text.len());let mut end=0;
    for(at,_)in matches{out.push_str(&text[end..at]);out.push_str(target);end=at+source.len();}
    out.push_str(&text[end..]);Some(out)
}
fn text_pairs(s: &str) -> [u64; 4] {
    let mut mask=[0;4];
    for pair in s.as_bytes().windows(2) {
        let key=pair[0].wrapping_mul(31)^pair[1];
        mask[(key>>6) as usize]|=1u64<<(key&63);
    }
    mask
}
pub fn display_labels() -> Value {
    display_catalog()["translations"].clone()
}
pub fn currency_code(s: &str) -> String {
    if s == "GD" {
        "GLD".into()
    } else {
        crate::countries::definition(s)
            .map_or(s, |c| c.code)
            .into()
    }
}
pub fn asset_data(w: &GenesisWorld, kind: &str, ticker: &str) -> Result<Value, String> {
    if kind=="Stock" {if let Some(v)=crate::mergers::closed_asset(w,ticker){return Ok(v);}}
    let v = match kind {
        "Stock" => w
            .finance
            .market
            .companies
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| serde_json::to_value(&r.asset)),
        "Commodity" => w
            .finance
            .opening
            .commodities
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| serde_json::to_value(&r.asset)),
        "Crypto" => w
            .finance
            .market
            .cryptos
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| serde_json::to_value(&r.asset)),
        "Fund" => w
            .finance
            .funds
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| serde_json::to_value(&r.asset)),
        "Index" => w
            .finance
            .market
            .indices
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| serde_json::to_value(&r.asset)),
        "Derivative" => w
            .derivatives
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| serde_json::to_value(&r.asset)),
        "Bond" => w
            .finance
            .bonds
            .bonds
            .iter()
            .find(|r| r.symbol == ticker)
            .map(serde_json::to_value),
        _ => None,
    };
    let mut value=v.ok_or_else(||"Instrument nicht in dieser Anlageklasse vorhanden.".to_string())?.map_err(|e|e.to_string())?;
    crate::releases::overlay(w,kind,ticker,&mut value);Ok(value)
}
pub fn asset_detail_data(w: &GenesisWorld, kind: &str, ticker: &str) -> Result<Value, String> {
    if kind=="Stock" {if let Some(v)=crate::mergers::closed_asset(w,ticker){return Ok(v);}}
    let v = match kind {
        "Stock" => w
            .finance
            .market
            .companies
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| crate::detail_projection::value(&r.asset)),
        "Commodity" => w
            .finance
            .opening
            .commodities
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| crate::detail_projection::value(&r.asset)),
        "Crypto" => w
            .finance
            .market
            .cryptos
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| crate::detail_projection::value(&r.asset)),
        "Fund" => w
            .finance
            .funds
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| crate::detail_projection::value(&r.asset)),
        "Index" => w
            .finance
            .market
            .indices
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| crate::detail_projection::value(&r.asset)),
        "Derivative" => w
            .derivatives
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| crate::detail_projection::value(&r.asset)),
        "Bond" => w
            .finance
            .bonds
            .bonds
            .iter()
            .find(|r| r.symbol == ticker)
            .map(crate::detail_projection::value),
        _ => None,
    };
    let mut value=v.ok_or_else(||"Instrument nicht in dieser Anlageklasse vorhanden.".to_string())?.map_err(|e|e.to_string())?;
    crate::releases::overlay(w,kind,ticker,&mut value);Ok(value)
}
#[derive(Debug, Serialize)]
pub struct MarketRow {
    #[serde(flatten)]
    pub quote: InvestorQuote,
    pub market_cap: f64,
    pub filter_group: String,
    pub watchlist: bool,
}
#[derive(Default, Deserialize, Debug)]
#[serde(default)]
pub struct MarketRequest {
    pub kind: String,
    pub search: String,
    pub region: String,
    pub group: String,
    pub sort: String,
    pub descending: bool,
    pub offset: usize,
}
#[derive(Serialize)]
pub struct MarketPage {
    pub rows: Vec<MarketRow>,
    pub total: usize,
    pub regions: Vec<String>,
    pub groups: Vec<String>,
}
#[derive(Clone, Copy)]
struct QuoteRef<'a> {
    ticker: &'a str,
    name: &'a str,
    asset_type: &'a str,
    region: &'a str,
    sector: &'a str,
    price: f64,
    change: f64,
    spot_allowed: bool,
    future_allowed: bool,
}
#[derive(Clone, Copy)]
struct MarketRef<'a> {
    quote: QuoteRef<'a>,
    market_cap: f64,
    filter_group: &'a str,
    watchlist: bool,
}
impl MarketRef<'_> {
    fn into_owned(self) -> MarketRow {
        let q = self.quote;
        MarketRow {
            quote: InvestorQuote {
                ticker: q.ticker.into(),
                name: q.name.into(),
                asset_type: q.asset_type.into(),
                region: q.region.into(),
                sector: q.sector.into(),
                price: q.price,
                change: q.change,
                spot_allowed: q.spot_allowed,
                future_allowed: q.future_allowed,
            },
            market_cap: self.market_cap,
            filter_group: self.filter_group.into(),
            watchlist: self.watchlist,
        }
    }
}
pub fn market_rows(w: &GenesisWorld) -> Vec<MarketRow> {
    market_refs(w).into_iter().map(MarketRef::into_owned).collect()
}
fn market_refs<'a>(w: &'a GenesisWorld) -> Vec<MarketRef<'a>> {
    // Preserve quote()'s first-match precedence, index reservation and first
    // derivative collision, without searching every collection for every row.
    let mut kinds = std::collections::HashMap::new();
    for (ticker, kind) in w.finance.market.companies.iter().map(|r| (r.ticker.as_str(), "Stock"))
        .chain(w.finance.opening.commodities.iter().map(|r| (r.ticker.as_str(), "Commodity")))
        .chain(w.finance.market.cryptos.iter().map(|r| (r.ticker.as_str(), "Crypto")))
        .chain(w.finance.funds.iter().map(|r| (r.ticker.as_str(), "Fund")))
        .chain(w.finance.market.indices.iter().map(|r| (r.ticker.as_str(), "Index")))
        .chain(w.derivatives.iter().map(|r| (r.ticker.as_str(), "Derivative"))) {
        kinds.entry(ticker).or_insert(kind);
    }
    let reserved: std::collections::HashSet<_> = w.finance.market.indices.iter().map(|r| r.ticker.as_str()).collect();
    let mut derivatives = std::collections::HashMap::new();
    for r in &w.derivatives { derivatives.entry(r.ticker.as_str()).or_insert(r.asset.instrument_type.as_str()); }
    let mut rows = vec![];
    let mut add = |ticker: &'a str,
                   name: &'a str,
                   kind: &'a str,
                   region: &'a str,
                   sector: &'a str,
                   group: &'a str,
                   price: f64,
                   change: f64,
                   cap: f64| {
        let first = kinds.get(ticker).copied().unwrap_or("");
        let derivative = derivatives.get(ticker);
        let allowed = kind != "Index" && !reserved.contains(ticker);
        rows.push(MarketRef {
            quote: QuoteRef {
                ticker: ticker,
                name: name,
                asset_type: kind,
                region: region,
                sector: sector,
                price,
                change,
                spot_allowed: allowed && derivative.is_none_or(|kind| crate::investor_types::spot_derivative(kind)),
                future_allowed: allowed && (matches!(first, "Stock" | "Commodity" | "Crypto")
                    || first == "Derivative" && derivative.is_some_and(|kind| crate::investor_types::dated_future(kind))),
            },
            market_cap: cap,
            filter_group: group,
            watchlist: false,
        });
    };
    for r in &w.finance.market.companies {
        let a = &r.asset;
        add(
            &r.ticker,
            &a.name,
            "Stock",
            &a.land,
            &a.branche,
            &a.branche,
            a.kurs,
            a.aenderung,
            a.market_cap,
        );
    }
    for r in &w.finance.opening.commodities {
        let a = &r.asset;
        add(
            &r.ticker,
            &a.name,
            "Commodity",
            "GD",
            &a.kategorie,
            &a.kategorie,
            a.kurs,
            a.aenderung,
            a.market_cap,
        );
    }
    for r in &w.finance.market.cryptos {
        let a = &r.asset;
        add(
            &r.ticker,
            &a.name,
            "Crypto",
            "GD",
            &a.branche,
            &a.branche,
            a.kurs,
            a.aenderung,
            a.market_cap,
        );
    }
    for r in &w.finance.funds {
        let a = &r.asset;
        add(
            &r.ticker,
            &a.name,
            "Fund",
            &a.land,
            &a.branche,
            &a.fund_type,
            a.kurs,
            a.aenderung,
            a.market_cap,
        );
    }
    for r in &w.finance.market.indices {
        let a = &r.asset;
        add(
            &r.ticker,
            &a.name,
            "Index",
            &a.land,
            &a.branche,
            &a.branche,
            a.kurs,
            a.aenderung,
            a.market_cap,
        );
    }
    for r in &w.derivatives {
        let a = &r.asset;
        add(
            &r.ticker,
            &a.name,
            "Derivative",
            &a.land,
            &a.branche,
            &a.instrument_type,
            a.kurs,
            a.aenderung,
            a.market_cap,
        );
    }
    let preferred: Vec<&str> = ["XAU", "CL"]
        .into_iter()
        .chain(
            w.finance
                .market
                .cryptos
                .iter()
                .take(2)
                .map(|r| r.ticker.as_str()),
        )
        .chain(
            w.finance
                .market
                .companies
                .iter()
                .take(3)
                .map(|r| r.ticker.as_str()),
        )
        .collect();
    let unique: BTreeSet<String> = preferred
        .into_iter()
        .filter(|t| rows.iter().filter(|r| r.quote.ticker == *t).count() == 1)
        .map(str::to_string)
        .collect();
    for r in &mut rows {
        r.watchlist = unique.contains(r.quote.ticker);
    }
    rows
}
#[derive(Deserialize)]
pub struct BriefSelection {
    pub kind: String,
    pub ticker: String,
}

#[derive(Clone, Serialize)]
pub struct BriefQuote {
    #[serde(flatten)]
    quote: InvestorQuote,
    unit: String,
    market_cap_gd: Option<f64>,
}

#[derive(Serialize)]
pub struct MarketBrief {
    world_id: String,
    step: u64,
    benchmarks: Vec<BriefQuote>,
    gainers: Vec<BriefQuote>,
    losers: Vec<BriefQuote>,
    largest: Vec<BriefQuote>,
    watchlist: Vec<BriefQuote>,
    selected: Option<BriefQuote>,
}

pub fn market_brief(w: &GenesisWorld, selection: Option<&BriefSelection>) -> MarketBrief {
    const LEAD_COUNTRIES: usize = 3;
    const LEAD_STOCKS: usize = 2;
    const RANK_LIMIT: usize = 8;
    let opening = &w.finance.opening;
    let rows = market_refs(w);
    let strengths: std::collections::HashMap<_, _> = opening.countries.iter()
        .map(|c| (c.country.as_str(), crate::investor_market::strength(w, &c.country))).collect();
    let mut countries: Vec<_> = opening.countries.iter()
        .map(|c| (c.country.as_str(), c.values.bip_abs * strengths[c.country.as_str()]))
        .collect();
    countries.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let leaders = &countries[..countries.len().min(LEAD_COUNTRIES)];
    let to_quote = |row: MarketRef<'_>, cap: Option<f64>| {
        let mut quote = row.into_owned().quote;
        quote.name = display_text(&quote.name);
        let unit = if quote.asset_type == "Index" {
            "pts".into()
        } else if quote.region == "GD" {
            "GD".into()
        } else {
            currency_code(&quote.region)
        };
        BriefQuote { quote, unit, market_cap_gd: cap }
    };
    let mut benchmarks = Vec::with_capacity(LEAD_COUNTRIES * 2 + LEAD_STOCKS + 3);
    for &(country, _) in leaders {
        if let Some(row) = rows.iter().find(|r| {
            r.quote.asset_type == "Index" && r.quote.region == country && r.quote.sector == "All Sectors"
        }) {
            benchmarks.push(to_quote(*row, None));
        }
    }
    let forex_quote = |country: &str| {
        if !opening.waehrungen_staerke.contains_key(country) {
            return None;
        }
        let ticker = format!("{country}/GD");
        let code = currency_code(country);
        let price = strengths.get(country).copied()?;
        let history = opening.forex_history.iter().find(|h| h.pair == ticker).map(|h| h.points.as_slice()).unwrap_or(&[]);
        let (last, previous) = if w.daily.clock.is_some() {
            (price, history.last().map_or(price, |p| p.0))
        } else {
            (history.last().map_or(price, |p| p.0), history.get(history.len().saturating_sub(2)).map_or(price, |p| p.0))
        };
        let change = if previous != 0.0 { (last - previous) / previous * 100.0 } else { 0.0 };
        Some(BriefQuote {
            quote: InvestorQuote {
                ticker, name: format!("{code}/GD"), asset_type: "Forex".into(), region: country.into(),
                sector: String::new(), price: last, change, spot_allowed: false, future_allowed: false,
            },
            unit: "GD".into(), market_cap_gd: None,
        })
    };
    benchmarks.extend(leaders.iter().filter_map(|&(country, _)| forex_quote(country)));
    let stock_cap = |row: &MarketRef<'_>| {
        row.market_cap * strengths.get(row.quote.region).copied().unwrap_or(1.0)
    };
    let stocks: Vec<_> = rows.iter().copied().filter(|r| r.quote.asset_type == "Stock").collect();
    let ranked = |keep: fn(&MarketRef<'_>) -> bool, metric: &dyn Fn(&MarketRef<'_>) -> f64| {
        let mut candidates: Vec<_> = stocks.iter().copied().filter(keep).map(|r| (metric(&r), r)).collect();
        let compare = |(a, ar): &(f64, MarketRef<'_>), (b, br): &(f64, MarketRef<'_>)| {
            b.total_cmp(a).then_with(|| ar.quote.ticker.cmp(br.quote.ticker))
        };
        if candidates.len() > RANK_LIMIT {
            candidates.select_nth_unstable_by(RANK_LIMIT, compare);
            candidates.truncate(RANK_LIMIT);
        }
        candidates.sort_by(compare);
        candidates.into_iter().map(|(_, row)| to_quote(row, Some(stock_cap(&row)))).collect::<Vec<_>>()
    };
    let largest = ranked(|_| true, &stock_cap);
    benchmarks.extend(largest.iter().take(LEAD_STOCKS).cloned());
    for ticker in ["XAU", "CL"] {
        if let Some(row) = rows.iter().find(|r| r.quote.asset_type == "Commodity" && r.quote.ticker == ticker) {
            benchmarks.push(to_quote(*row, None));
        }
    }
    if let Some(row) = rows.iter().filter(|r| r.quote.asset_type == "Crypto").min_by(|a, b| {
        b.market_cap.total_cmp(&a.market_cap).then_with(|| a.quote.ticker.cmp(b.quote.ticker))
    }) {
        benchmarks.push(to_quote(*row, Some(row.market_cap)));
    }
    let selected = selection.and_then(|s| {
        if s.kind == "Forex" {
            return s.ticker.strip_suffix("/GD").and_then(forex_quote);
        }
        rows.iter().find(|r| r.quote.asset_type == s.kind && r.quote.ticker == s.ticker)
            .map(|r| to_quote(*r, match r.quote.asset_type {
                "Stock" => Some(stock_cap(r)),
                "Crypto" => Some(r.market_cap),
                _ => None,
            }))
    });
    MarketBrief {
        world_id: w.config.world_id.clone(),
        step: crate::world_clock::step_id(w),
        benchmarks,
        gainers: ranked(|r| r.quote.change > 0.0, &|r| r.quote.change),
        losers: ranked(|r| r.quote.change < 0.0, &|r| -r.quote.change),
        largest,
        watchlist: ranked(|r| r.watchlist, &stock_cap),
        selected,
    }
}

pub fn markets(w: &GenesisWorld, r: &MarketRequest) -> MarketPage {
    let mut rows = market_refs(w);
    let accepted = |a: &&MarketRef<'_>| {
        r.kind.is_empty()
            || r.kind == "All"
            || r.kind == "Watchlist"
            || a.quote.asset_type == r.kind
    };
    let values: BTreeSet<String> = rows
        .iter()
        .filter(accepted)
        .map(|r| r.quote.region.to_string())
        .collect();
    let mut regions: Vec<String> = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| c.country.clone())
        .filter(|c| values.contains(c))
        .collect();
    regions.extend(
        values
            .into_iter()
            .filter(|s| !w.finance.opening.countries.iter().any(|c| c.country == *s)),
    );
    let groups = rows
        .iter()
        .filter(|a| {
            r.kind.is_empty()
                || r.kind == "All"
                || r.kind == "Watchlist"
                || a.quote.asset_type == r.kind
        })
        .map(|r| r.filter_group.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let query = r.search.trim().to_lowercase();
    let exact = rows.iter().any(|a| a.quote.ticker.to_lowercase() == query);
    rows.retain(|a| {
        let q = &a.quote;
        (r.kind.is_empty()
            || r.kind == "All"
            || r.kind == q.asset_type
            || r.kind == "Watchlist" && a.watchlist)
            && (r.region.is_empty() || r.region == q.region)
            && (r.group.is_empty() || r.group == a.filter_group)
            && (query.is_empty()
                || if exact {
                    q.ticker.to_lowercase() == query
                } else {
                    format!(
                        "{} {} {} {} {} {} {} {} {}",
                        q.ticker,
                        q.name,
                        if q.asset_type == "Fund" {
                            "Funds and ETFs"
                        } else if q.asset_type == "Derivative" {
                            "Derivatives"
                        } else {
                            &q.asset_type
                        },
                        q.region,
                        q.sector,
                        a.filter_group,
                        display_text(&q.name),
                        label(&q.region),
                        format!("{} {}", label(&q.sector), label(&a.filter_group))
                    )
                    .to_lowercase()
                    .contains(&query)
                })
    });
    rows.sort_by(|a, b| {
        let order = match r.sort.as_str() {
            "price" => a.quote.price.total_cmp(&b.quote.price),
            "change" => a.quote.change.total_cmp(&b.quote.change),
            "market_cap" => a.market_cap.total_cmp(&b.market_cap),
            "name" => display_text(&a.quote.name)
                .to_lowercase()
                .cmp(&display_text(&b.quote.name).to_lowercase()),
            "region" => label(&a.quote.region)
                .to_lowercase()
                .cmp(&label(&b.quote.region).to_lowercase()),
            "sector" => label(&a.quote.sector)
                .to_lowercase()
                .cmp(&label(&b.quote.sector).to_lowercase()),
            "asset_type" => a.quote.asset_type.cmp(&b.quote.asset_type),
            "watchlist" => a.watchlist.cmp(&b.watchlist),
            _ => a.quote.ticker.cmp(&b.quote.ticker),
        };
        if r.descending { order.reverse() } else { order }
    });
    let total = rows.len();
    let mut rows: Vec<_> = rows.into_iter().skip(r.offset).take(100).map(MarketRef::into_owned).collect();
    for r in &mut rows {
        r.quote.name = display_text(&r.quote.name);
    }
    MarketPage {
        rows,
        total,
        regions,
        groups,
    }
}
#[derive(Serialize)]
pub struct ForexRow {
    pub pair: String,
    pub base: String,
    pub quote: String,
    pub source_pair: String,
    pub rate: f64,
    pub change_percent: f64,
}
pub fn forex(w: &GenesisWorld) -> Vec<ForexRow> {
    let book = &w.finance.opening;
    let mut histories=std::collections::BTreeMap::new();
    for h in &book.forex_history {histories.entry(h.pair.as_str()).or_insert(h.points.as_slice());}
    let mut pairs: BTreeSet<String> = book.forex_history.iter().map(|r| r.pair.clone()).collect();
    for a in book.waehrungen_staerke.keys() {
        for b in book.waehrungen_staerke.keys() {
            if a != b {
                pairs.insert(format!("{a}/{b}"));
            }
        }
    }
    let mut out = vec![];
    for pair in pairs {
        if pair.contains("BTC") {
            continue;
        }
        let Some((base, target)) = pair.split_once('/') else {
            continue;
        };
        let h = histories.get(pair.as_str()).copied().unwrap_or(&[]);
        let current = crate::investor_market::currency_rate(&book.waehrungen_staerke,base,target);
        let first = if w.daily.clock.is_some(){h.last().map_or(current,|p|p.0)}else if h.len() >= 2 {
            h[h.len() - 2].0
        } else {
            current
        };
        let last = if w.daily.clock.is_some(){crate::investor_market::strength(w,base)/crate::investor_market::strength(w,target)}else{h.last().map_or(current, |p| p.0)};
        out.push(ForexRow {
            pair: format!("{}/{}", currency_code(base), currency_code(target)),
            base: currency_code(base),
            quote: currency_code(target),
            source_pair: pair.clone(),
            rate: last,
            change_percent: if first != 0.0 {
                (last - first) / first * 100.0
            } else {
                0.0
            },
        });
    }
    out.sort_by(|a, b| a.pair.cmp(&b.pair));
    out
}
pub fn currency_strengths(w: &GenesisWorld) -> Vec<Value> {
    let reference = crate::investor_market::strength(w, "GD");
    w.finance.opening.waehrungen_staerke.keys().filter(|c|*c!="GD").map(|c|json!({"code":currency_code(c),"region":c,"relative":(crate::investor_market::strength(w,c)/reference-1.0)*100.0})).collect()
}
pub fn bond_matches_maturity(years: f64, bucket: &str) -> bool {
    match bucket {
        "0-3Y" => years <= 3.25,
        "3-7Y" => years > 3.25 && years <= 7.25,
        "7-15Y" => years > 7.25 && years <= 15.25,
        "15Y+" => years > 15.0,
        _ => false,
    }
}
pub fn bond_offers(w: &GenesisWorld) -> Vec<Value> {
    w.finance.bonds.bonds.iter().map(|b|json!({"symbol":b.symbol,"issuer":b.issuer,"issuer_type":b.issuer_type,"category":b.category,"region":b.region,"rating":b.rating,"coupon":b.coupon,"yield_to_maturity":b.yield_to_maturity,"price":b.price,"maturity_years":b.maturity_years,"duration":b.duration,"default_risk":b.default_risk,"liquidity":b.liquidity,"maturity_date":b.maturity_date})).collect()
}
pub fn owned_bonds(w: &GenesisWorld) -> Vec<Value> {
    w.finance
        .opening
        .player
        .anleihen
        .iter()
        .map(|b| {
            let mut v = b
                .symbol
                .as_deref()
                .and_then(|s| w.finance.bonds.get(s))
                .map(|b| serde_json::to_value(b).unwrap())
                .unwrap_or(json!({}));
            v.as_object_mut().unwrap().extend(
                serde_json::to_value(b)
                    .unwrap()
                    .as_object()
                    .unwrap()
                    .clone(),
            );
            let mut row = owned_bond(&v);
            let value = crate::investor_market::bond_value(w, b);
            row["market_value"] = json!(value);
            if b.nominal > 0.0 && b.resttage > 0 && b.defaulted != Some(true) {
                let (y, duration) = crate::bond_opening::market_metrics(
                    b.nominal, b.zins, value, b.resttage as f64 / 365.0,
                    row["yield_to_maturity"].as_f64().unwrap_or(b.zins));
                row["yield_to_maturity"] = json!(y);
                row["duration"] = json!(duration);
            }
            row
        })
        .collect()
}
pub fn owned_bond(v: &Value) -> Value {
    let price = v
        .get("market_price")
        .or_else(|| v.get("price"))
        .and_then(Value::as_f64)
        .unwrap_or(100.0);
    let years = v
        .get("resttage")
        .and_then(Value::as_f64)
        .map(|d| d / 365.0)
        .unwrap_or_else(|| {
            v.get("remaining_years")
                .or_else(|| v.get("maturity_years"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
        })
        .max(0.0);
    let rating = crate::ratings::normalize_rating(Some(
        v.get("rating").and_then(Value::as_str).unwrap_or("BBB"),
    ));
    json!({"bond_type":v.get("typ").or_else(||v.get("issuer_type")).and_then(Value::as_str).unwrap_or("Bond"),"issuer":v.get("ticker").or_else(||v.get("issuer")).and_then(Value::as_str).unwrap_or("Bond"),"region":v.get("land").or_else(||v.get("region")).and_then(Value::as_str).unwrap_or(""),"nominal":number(v,"nominal"),"market_value":number(v,"nominal")*price/100.0,"coupon":v.get("zins").or_else(||v.get("coupon")).and_then(Value::as_f64).unwrap_or(0.0),"remaining_years":years,"duration":v.get("duration").and_then(Value::as_f64).unwrap_or(years),"yield_to_maturity":v.get("yield_to_maturity").or_else(||v.get("yield")).and_then(Value::as_f64).unwrap_or(0.0),"rating":rating,"default_risk":1.0-(1.0-crate::ratings::default_probability(Some(rating))).powf(years),"meta":"Held"})
}

#[derive(Debug, Serialize)]
pub struct Metric {
    pub label: String,
    pub value: Value,
    pub unit: String,
    pub change: Option<f64>,
    pub color: Option<String>,
}
fn metric(label: &str, value: Value, unit: &str) -> Metric {
    Metric {
        label: label.into(),
        value,
        unit: unit.into(),
        change: None,
        color: None,
    }
}
pub fn drivers(v: &Value, kind: &str) -> String {
    let n = |k| number(v, k);
    let growth = |k| format!("{:+.2}%", n(k) * 100.0);
    let mut d: Vec<(f64, &str, String)> = match kind {
        "Stock" => vec![
            (
                n("revenue_growth") + n("fcf_margin") * 0.25,
                "Fundamentals",
                growth("revenue_growth"),
            ),
            (
                if n("eps")>0.{(20.0-n("kurs").max(0.01)/n("eps"))/100.0}else{0.},
                "Valuation",
                if n("eps")>0.{format!("P/E {:.1}",n("kurs").max(0.01)/n("eps"))}else{"P/E nicht aussagekräftig · kein positiver Gewinn".into()},
            ),
            (
                n("fund_flow_pressure"),
                "Fund/ETF Flows",
                format!("{} pressure", growth("fund_flow_pressure")),
            ),
        ],
        "Commodity" => vec![
            (
                n("demand_change") - n("production_change"),
                "Supply/Demand",
                format!(
                    "demand {} / supply {}",
                    growth("demand_change"),
                    growth("production_change")
                ),
            ),
            (
                -n("inventories_change"),
                "Inventories",
                growth("inventories_change"),
            ),
            (
                n("extraction_cost_change"),
                "Costs",
                growth("extraction_cost_change"),
            ),
        ],
        "Crypto" => vec![
            (
                n("demand_change") + n("transaction_change"),
                "Network Demand",
                growth("demand_change"),
            ),
            (n("fee_change"), "Fees", growth("fee_change")),
            (-n("inflation_rate"), "Supply", growth("inflation_rate")),
        ],
        "Derivative" => vec![
            (0.0, "Contract", text(v, "instrument_type").into()),
            (0.0, "Underlying", text(v, "underlying").into()),
            (
                v.get("yield_rate")
                    .and_then(Value::as_f64)
                    .unwrap_or(n("spread")),
                "Rate/Spread",
                if v.get("spread").is_some() {
                    format!("spread {:.2}%", n("spread") * 100.0)
                } else if v.get("yield_rate").is_some() {
                    format!("yield {:.2}%", n("yield_rate") * 100.0)
                } else {
                    text(v, "instrument_type").into()
                },
            ),
        ],
        _ => vec![],
    };
    d.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    d.into_iter()
        .map(|(_, name, detail)| format!("{name}: {detail}"))
        .collect::<Vec<_>>()
        .join(" | ")
}
pub fn metrics(v: &Value, kind: &str, holding_count: usize) -> Vec<Metric> {
    if matches!(kind, "Index" | "Forex" | "Bond") {
        return vec![];
    }
    // Units are presentation hints. All ratios and defaults are computed here.
    let common: &[(&str, &str, &str, f64)] = &[
        ("Price", "kurs", "money", 1.0),
        ("Change", "aenderung", "%", 1.0),
        ("Market Cap", "market_cap", "money", 1.0),
        ("Open Interest", "open_interest", "money", 1.0),
    ];
    let stock = &[
        ("Shares", "aktien_anzahl", "", 1.0),
        ("Revenue", "revenue", "money", 1.0),
        ("Revenue Growth", "revenue_growth", "%", 100.0),
        ("Free Cash Flow", "free_cash_flow", "money", 1.0),
        ("FCF Margin", "fcf_margin", "%", 100.0),
        ("Dividend Yield", "dividend_yield", "%", 100.0),
        ("EPS", "eps", "money", 1.0),
    ];
    let commodity = &[
        ("Production", "production", "", 1.0),
        ("Production Growth", "production_change", "%", 100.0),
        ("Demand", "demand", "", 1.0),
        ("Demand Growth", "demand_change", "%", 100.0),
        ("Extraction Cost", "extraction_cost", "money", 1.0),
        ("Cost Growth", "extraction_cost_change", "%", 100.0),
        ("Inventories", "inventories", "", 1.0),
        ("Inventory Growth", "inventories_change", "%", 100.0),
    ];
    let crypto = &[
        ("Demand", "demand", "", 1.0),
        ("Market Share", "market_share", "%", 100.0),
        ("Utilization", "network_utilization", "%", 100.0),
        ("Transactions", "transactions", "", 1.0),
        ("Network Revenue", "chain_fees", "money", 1.0),
        ("Average Fee", "average_fee", "money", 1.0),
        ("Circulating Supply", "circulating_supply", "", 1.0),
        ("Active Wallets", "active_wallets", "", 1.0),
    ];
    let fund = &[
        ("Price", "kurs", "money", 1.0),
        ("Change", "aenderung", "%", 1.0),
        ("AUM", "aum", "money", 1.0),
        ("Performance 1M", "performance_1m", "%", 1.0),
        ("Performance 6M", "performance_6m", "%", 1.0),
        ("Performance 1Y", "performance_1y", "%", 1.0),
        ("Performance ALL", "performance_all", "%", 1.0),
        ("Cash Allocation", "cash_allocation", "%", 100.0),
        ("Equity Allocation", "equity_allocation", "%", 100.0),
        ("Bond Allocation", "bond_allocation", "%", 100.0),
        ("Commodity Allocation", "commodity_allocation", "%", 100.0),
        ("Crypto Allocation", "crypto_allocation", "%", 100.0),
        ("Ertragsrendite (thesaurierend)", "distribution_yield", "%", 100.0),
        ("Leverage", "leverage", "x", 1.0),
    ];
    let mut specs = if kind == "Fund" {
        fund.to_vec()
    } else {
        common.to_vec()
    };
    match kind {
        "Stock" | "Derivative" => specs.extend_from_slice(stock),
        "Commodity" => specs.extend_from_slice(commodity),
        "Crypto" => specs.extend_from_slice(crypto),
        _ => {}
    }
    if kind=="Stock"&&v.get("quarter_profit").is_some(){specs.extend_from_slice(&[("Quartalsumsatz","quarter_revenue","money",1.),("Quartalsgewinn","quarter_profit","money",1.),("Quartals-Cashflow","quarter_cash_flow","money",1.),("Quartals-EPS","quarter_eps","money",1.)]);}
    if kind=="Stock"&&v.get("quarter_investment").is_some(){specs.extend_from_slice(&[
        ("Investitionen · Quartal","quarter_investment","money",1.),("Forschung · Quartal","quarter_research","money",1.),
        ("Kapazität · Quartalsstichtag","quarter_capacity","",1.),("Innovationsstand · Quartalsstichtag","quarter_innovation","%",100.)]);}
    if kind=="Stock"&&v.get("bank_loans").is_some(){specs.extend_from_slice(&[
        ("Bankkredite · Modellbuch","bank_loans","money",1.),("Bankeinlagen · Statistik","bank_deposits","money",1.),("Bank-Eigenkapital","bank_equity","money",1.),("Bankgewinn · letzte Periode","bank_profit","money",1.),("Erwartete Kreditverluste","bank_losses","money",1.)]);}
    if kind == "Crypto" {
        specs.extend_from_slice(match text(v, "task_type") {
            "STORE" => &[("Hashrate", "hashrate", "", 1.0)][..],
            "PAY" => &[
                ("Transactions per Second", "tps", "", 1.0),
                ("Confirmation Time", "confirmation_time", "s", 1.0),
                ("Merchant Adoption", "merchant_adoption", "%", 100.0),
            ],
            "DATA" => &[
                ("Storage Capacity", "storage_capacity", "", 1.0),
                ("Used Storage", "used_storage", "", 1.0),
                ("Price per TB", "price_per_tb", "money", 1.0),
            ],
            "GRID" => &[
                ("Energy Volume", "energy_volume", "", 1.0),
                ("Smart Meter Nodes", "smart_meter_nodes", "", 1.0),
                ("Grid Capacity", "grid_capacity", "", 1.0),
                ("Energy Transactions", "energy_transactions", "", 1.0),
                ("Settlement Speed", "settlement_speed", "s", 1.0),
            ],
            _ => &[],
        });
    }
    let mut out: Vec<_> = specs
        .into_iter()
        .map(|(name, key, unit, mult)| {
            let mut m = metric(name, json!(number(v, key) * mult), unit);
            let ck = match key {
                "kurs" => "aenderung".into(),
                "transactions" => "transaction_change".into(),
                "chain_fees" => "fee_change".into(),
                "active_wallets" => "wallet_change".into(),
                _ => format!("{key}_change"),
            };
            if kind == "Crypto" && key != "aenderung" {
                let invert = matches!(
                    key,
                    "average_fee" | "circulating_supply" | "confirmation_time"
                );
                let change = number(v, &ck) * if key == "kurs" { 1.0 } else { 100.0 };
                m.change = Some(if invert { -change } else { change });
                m.color = Some(
                    if key == "network_utilization" {
                        if number(v, key) >= 0.70 {
                            "#14b8a6"
                        } else if number(v, key) >= 0.40 {
                            "#f59e0b"
                        } else {
                            "#f43f5e"
                        }
                    } else if m.change.unwrap_or(0.0) >= 0.0 {
                        "#14b8a6"
                    } else {
                        "#f43f5e"
                    }
                    .into(),
                );
            }
            if kind == "Fund" {
                if key == "kurs" || key == "aum" {
                    m.change = Some(number(
                        v,
                        if key == "kurs" {
                            "aenderung"
                        } else {
                            "aum_change"
                        },
                    ));
                } else if matches!(
                    key,
                    "performance_1m"
                        | "performance_6m"
                        | "performance_1y"
                        | "performance_all"
                        | "cash_allocation"
                        | "distribution_yield"
                ) {
                    m.color = Some(
                        if number(v, key) >= 0.0 {
                            "#14b8a6"
                        } else {
                            "#f43f5e"
                        }
                        .into(),
                    );
                }
            }
            m
        })
        .collect();
    if matches!(kind, "Stock" | "Derivative") {
        let rating = crate::ratings::normalize_rating(Some(text(v, "rating")));
        out.push(metric("Rating", json!(rating), ""));
        out.push(metric(
            "Default Probability",
            json!(crate::ratings::default_probability(Some(rating)) * 100.0),
            "%",
        ));
        for (name, key, unit) in [
            (
                "Debt",
                if v.get("total_debt").is_some() {
                    "total_debt"
                } else {
                    "debt"
                },
                "money",
            ),
            ("Interest Coverage", "interest_coverage", "x"),
            ("Debt / Equity", "debt_to_equity", "x"),
        ] {
            if v.get(key).is_some() {
                out.push(metric(name, json!(number(v, key)), unit));
            }
        }
    }
    if kind == "Fund" {
        let months = (number(v, "fund_age_months") as i64).max(0);
        out.push(metric(
            "Fund Age",
            json!(format!("{}Y {}M", months / 12, months % 12)),
            "",
        ));
        out.push(metric("Holdings", json!(holding_count), ""));
        out.push(metric(
            "Tracked Index",
            json!(
                v.get("tracked_index")
                    .and_then(Value::as_str)
                    .unwrap_or("-")
            ),
            "",
        ));
    }
    if matches!(kind, "Stock" | "Commodity" | "Crypto" | "Derivative") {
        out.push(metric("Drivers", json!(drivers(v, kind)), ""));
    }
    if kind == "Derivative" {
        out.push(metric(
            "Use Case",
            json!(
                display_catalog()["use_cases"][text(v, "instrument_type")]
                    .as_str()
                    .unwrap_or("Derivative exposure driven by its referenced market.")
            ),
            "",
        ));
        out.push(metric("Pricing Note", json!(text(v, "pricing_note")), ""));
    }
    out
}
#[derive(Debug, Serialize)]
pub struct SupplyRow {
    pub role: String,
    pub code: String,
    pub name: String,
    pub share: f64,
    pub company_qty: f64,
    pub supply: f64,
    pub demand: f64,
    pub inventories: f64,
    pub shortage: f64,
    pub pressure: f64,
    pub history: Vec<f64>,
}
fn supply_row(
    w: &GenesisWorld,
    role: &str,
    code: &str,
    share: f64,
    qty: f64,
    history: Vec<f64>,
) -> SupplyRow {
    let q = crate::real_economy::quantity(&w.finance, code);
    let name = crate::opening_catalog::catalog()
        .commodities
        .iter()
        .find(|d| d.code == code)
        .map(|d| d.name.as_str())
        .or_else(|| {
            crate::opening_catalog::catalog()
                .products
                .iter()
                .find(|d| d.code == code)
                .map(|d| d.name.as_str())
        })
        .unwrap_or(code);
    SupplyRow {
        role: role.into(),
        code: code.into(),
        name: label(name),
        share,
        company_qty: qty,
        supply: q.map_or(0.0, |q| q.supply),
        demand: q.map_or(0.0, |q| q.demand),
        inventories: q.map_or(0.0, |q| q.inventories),
        shortage: q.map_or(0.0, |q| q.shortage),
        pressure: q.map_or(0.0, |q| q.price_pressure),
        history,
    }
}
pub fn supply(w: &GenesisWorld, kind: &str, v: &Value) -> Vec<SupplyRow> {
    let mut rows = vec![];
    if kind == "Stock" {
        if let Some(realised)=v.get("realised").and_then(|r|r.as_object()) {
            let total=realised["outputs"].as_object().map_or(0.,|m|m.values().filter_map(Value::as_f64).sum::<f64>());
            for (role,key,hkey) in [("Produces","outputs","company_output_history"),("Needs","inputs","company_input_history")] {
                if let Some(map)=realised[key].as_object() { for (code,vqty) in map {
                    let qty=vqty.as_f64().unwrap_or(0.);
                    let history=v[hkey][code]["history"].as_array().into_iter().flatten().filter_map(|p|p.get(0).and_then(Value::as_f64)).collect();
                    rows.push(supply_row(w,role,code,if role=="Produces"&&total>0.{qty/total}else{0.},qty,history));
                } }
            }
            return rows;
        }
        let fallback = json!({text(v,"specialization"):1.0});
        let mix = v
            .get("output_mix")
            .filter(|m| m.as_object().is_some_and(|m| !m.is_empty()))
            .unwrap_or(&fallback);
        let Some(mix) = mix.as_object() else {
            return rows;
        };
        let total = crate::python_numeric::sum(
            mix.iter()
                .filter(|(k, _)| !k.is_empty())
                .map(|(_, v)| v.as_f64().unwrap_or(0.0).max(0.0)),
        );
        let total = if total == 0.0 { 1.0 } else { total };
        let capacity = number(v, "production_capacity").max(1.0);
        let mut inputs: Vec<(String, f64)> = vec![];
        let history = |role: &str, code: &str, qty: f64| {
            let values: Vec<_> = v[role][code]["history"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p.get(0).unwrap_or(p).as_f64())
                .collect();
            if values.len() >= 2 {
                values
            } else {
                vec![qty, qty]
            }
        };
        for (code, s) in mix {
            let share = s.as_f64().unwrap_or(0.0).max(0.0) / total;
            if code.is_empty() || share <= 0.0 {
                continue;
            }
            let qty = capacity * share;
            rows.push(supply_row(
                w,
                "Produces",
                code,
                share,
                qty,
                history("company_output_history", code, qty),
            ));
            if let Some((_, coefficients)) = crate::world_catalog::catalog()
                .recipe_coefficients
                .iter()
                .find(|(c, _)| c == code)
            {
                for (c, coefficient) in coefficients {
                    crate::real_economy::add(&mut inputs, c, qty * coefficient);
                }
            }
        }
        inputs.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (code, qty) in inputs {
            rows.push(supply_row(
                w,
                "Needs",
                &code,
                0.0,
                qty,
                history("company_input_history", &code, qty),
            ));
        }
    } else if kind == "Crypto" {
        let code = v
            .get("service_code")
            .and_then(Value::as_str)
            .unwrap_or("CRPAY");
        let qty = v
            .get("demand")
            .or_else(|| v.get("network_capacity"))
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .max(1.0);
        let h = |code: &str, key: &str| {
            let q = crate::real_economy::quantity(&w.finance, code);
            q.and_then(|q| q.histories.get(key))
                .map(|p| p.iter().map(|p| p.0).collect::<Vec<_>>())
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| {
                    vec![q.map_or(0.0, |q| {
                        if key == "supply_history" {
                            q.supply
                        } else {
                            q.demand
                        }
                    })]
                })
        };
        rows.push(supply_row(
            w,
            "Provides",
            code,
            number(v, "market_share"),
            qty,
            h(code, "supply_history"),
        ));
        for (c, s) in [
            ("ELC", 0.36),
            ("ECOMP", 0.22),
            ("SDIG", 0.24),
            ("CHW", 0.18),
        ] {
            rows.push(supply_row(
                w,
                "Needs",
                c,
                0.0,
                qty * s,
                h(c, "demand_history"),
            ));
        }
    }
    rows
}
pub fn allocations(w: &GenesisWorld, v: &Value) -> Vec<Value> {
    let mut out = vec![];
    for h in v["underlyings"].as_array().into_iter().flatten() {
        let ticker = text(h, "ticker");
        let kind = text(h, "asset_type");
        let weight = number(h, "weight");
        if kind == "Index" {
            if let Some(i) = w.finance.market.indices.iter().find(|r| r.ticker == ticker) {
                for (t, iw) in &i.asset.constituents.0 {
                    let name = w
                        .finance
                        .market
                        .companies
                        .iter()
                        .find(|r| r.ticker == *t)
                        .map_or(t.as_str(), |r| r.asset.name.as_str());
                    out.push(json!({"ticker":t,"name":display_text(name),"asset_type":"Stock","weight":weight*iw}));
                }
            }
        } else {
            let name = match kind {
                "Stock" => w
                    .finance
                    .market
                    .companies
                    .iter()
                    .find(|r| r.ticker == ticker)
                    .map(|r| r.asset.name.as_str()),
                "Commodity" => w
                    .finance
                    .opening
                    .commodities
                    .iter()
                    .find(|r| r.ticker == ticker)
                    .map(|r| r.asset.name.as_str()),
                "Crypto" => w
                    .finance
                    .market
                    .cryptos
                    .iter()
                    .find(|r| r.ticker == ticker)
                    .map(|r| r.asset.name.as_str()),
                "Bond" => w.finance.bonds.get(ticker).map(|r| r.issuer.as_str()),
                _ => None,
            }
            .unwrap_or(ticker)
            .to_string();
            out.push(json!({"ticker":ticker,"name":display_text(&name),"asset_type":kind,"weight":weight}));
        }
    }
    out.sort_by(|a, b| number(b, "weight").total_cmp(&number(a, "weight")));
    out
}
#[derive(Serialize)]
pub struct AssetDetail {
    pub financial_distress:Value,
    pub resource_reserves:Option<crate::resources::View>,
    pub quarterly_report:Value,
    pub corporate_action:Value,
    pub report_status:String,
    pub market_status:Value,
    pub ticker: String,
    pub kind: String,
    pub name: String,
    pub region: String,
    pub price: f64,
    pub change: f64,
    pub metrics: Vec<Metric>,
    pub supply: Vec<SupplyRow>,
    pub allocations: Vec<Value>,
    pub long_interest: f64,
    pub short_interest: f64,
    pub long_share: f64,
    pub short_share: f64,
    pub squeeze_pressure: f64,
}
pub fn detail(w: &GenesisWorld, kind: &str, ticker: &str) -> Result<AssetDetail, String> {
    detail_from_data(w, kind, ticker, asset_detail_data(w, kind, ticker)?)
}
/// Render an already projected object. Also permits exact checks against the full source.
pub fn detail_from_data(w: &GenesisWorld, kind: &str, ticker: &str, mut v: Value) -> Result<AssetDetail, String> {
    if kind=="Stock" {for c in &w.finance.opening.countries{if let Some(s)=c.values.activity.as_ref().and_then(|a|a.banking.as_ref()){if let Some(b)=s.banks.iter().find(|b|b.ticker==ticker){
        let o=v.as_object_mut().unwrap();for (k,n) in [("bank_loans",b.loans()),("bank_deposits",b.deposits),("bank_equity",b.equity),("bank_profit",b.profit),("bank_losses",b.losses)]{o.insert(k.into(),json!(n));}break;
    }}}}
    crate::releases::overlay(w,kind,ticker,&mut v);
    let allocations = if kind == "Fund" {
        allocations(w, &v)
    } else {
        vec![]
    };
    let long = number(&v, "long_interest").max(0.0);
    let short = number(&v, "short_interest").max(0.0);
    let total = (long + short).max(1.0);
    Ok(AssetDetail {
        financial_distress:if kind=="Stock"{w.finance.market.companies.iter().find(|c|c.ticker==ticker).map_or(Value::Null,|c|crate::financial_distress::view(&c.asset))}else{Value::Null},
        resource_reserves:if kind=="Commodity"{crate::resources::view(w,ticker)}else{None},
        corporate_action:crate::mergers::detail(w,ticker),
        quarterly_report:v.get("quarterly_report").cloned().unwrap_or(Value::Null),
        report_status:v.get("report_status").and_then(Value::as_str).unwrap_or("").into(),
        market_status:crate::world_clock::market_status(w,kind,ticker),
        ticker: ticker.into(),
        kind: kind.into(),
        name: display_text(
            v.get("name")
                .or_else(|| v.get("issuer"))
                .and_then(Value::as_str)
                .unwrap_or(ticker),
        ),
        region: v
            .get("land")
            .or_else(|| v.get("ziel"))
            .or_else(|| v.get("region"))
            .and_then(Value::as_str)
            .unwrap_or("GD")
            .into(),
        price: if kind == "Bond" {
            number(&v, "price")
        } else {
            number(&v, "kurs")
        },
        change: number(&v, "aenderung"),
        metrics: metrics(&v, kind, allocations.len()),
        supply: supply(w, kind, &v),
        allocations,
        long_interest: long,
        short_interest: short,
        long_share: long / total * 100.0,
        short_share: short / total * 100.0,
        squeeze_pressure: number(&v, "squeeze_pressure"),
    })
}
pub fn recent_history(
    w: &GenesisWorld,
    kind: &str,
    ticker: &str,
) -> Result<Vec<crate::finance_chart::ChartPoint>, String> {
    if kind == "Forex" {
        let h = w
            .finance
            .opening
            .forex_history
            .iter()
            .find(|r| r.pair == ticker)
            .ok_or("Devisenpaar fehlt.")?;
        let mut points = crate::finance_chart::points(
            &serde_json::to_value(&h.points).map_err(|e| e.to_string())?,
        );
        if let Some(live) = crate::prehistory::fast_live_date(w) {
            if let Some((base, quote)) = ticker.split_once('/').filter(|(_, quote)| *quote != "GD") {
                let closes = |currency: &str| {
                    let key = format!("{currency}/GD");
                    w.finance.opening.forex_history.iter().find(|h| h.pair == key)
                        .into_iter().flat_map(|h| &h.points)
                        .filter_map(|p| crate::history::parse_date(&p.1).ok().filter(|d| *d < live).map(|d| (d, p.0)))
                        .collect::<std::collections::BTreeMap<_, _>>()
                };
                let numerator = closes(base);
                let historical = closes(quote).into_iter().filter_map(|(date, b)| {
                    let a = if base == "GD" { 1. } else { *numerator.get(&date)? };
                    let value = a / b;
                    Some(crate::finance_chart::ChartPoint { date:date.to_string(),value,open:value,high:value,low:value,close:value,ohlc:false })
                }).collect();
                points = crate::finance_chart::merge(historical, points);
            }
        }
        return Ok(points);
    }
    if kind=="Stock" && crate::mergers::is_merged(w,ticker){return Ok(vec![]);}
    // The chart needs only the original tuples, not fundamentals, production
    // histories or fund holdings serialized with the rest of the instrument.
    let history=match kind {
        "Stock"=>w.finance.market.companies.iter().find(|r|r.ticker==ticker).map(|r|serde_json::to_value(&r.asset.historie)),
        "Commodity"=>w.finance.opening.commodities.iter().find(|r|r.ticker==ticker).map(|r|serde_json::to_value(&r.asset.historie)),
        "Crypto"=>w.finance.market.cryptos.iter().find(|r|r.ticker==ticker).map(|r|serde_json::to_value(&r.asset.historie)),
        "Fund"=>w.finance.funds.iter().find(|r|r.ticker==ticker).map(|r|serde_json::to_value(&r.asset.historie)),
        "Index"=>w.finance.market.indices.iter().find(|r|r.ticker==ticker).map(|r|serde_json::to_value(&r.asset.historie)),
        "Derivative"=>w.derivatives.iter().find(|r|r.ticker==ticker).map(|r|serde_json::to_value(&r.asset.historie)),
        "Bond"=>w.finance.bonds.bonds.iter().find(|r|r.symbol==ticker).map(|r|serde_json::to_value(&r.historie)),
        _=>None,
    }.ok_or_else(||"Instrument nicht in dieser Anlageklasse vorhanden.".to_string())?.map_err(|e|e.to_string())?;
    Ok(crate::finance_chart::points(&history))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct BondRequest {
    pub category: String,
    pub region: String,
    pub rating: String,
    pub maturity: String,
    pub sort: String,
    pub descending: bool,
    pub offset: usize,
}
pub fn bonds(w: &GenesisWorld, r: &BondRequest) -> Value {
    let all = bond_offers(w);
    let categories: Vec<_> = std::iter::once("Government".to_string())
        .chain(
            all.iter()
                .map(|b| text(b, "category").to_string())
                .filter(|s| !s.is_empty() && s != "Government")
                .collect::<BTreeSet<_>>(),
        )
        .collect();
    let preferred = |s: &str, values: &Vec<String>| {
        if values.iter().any(|v| v == s) {
            s.into()
        } else {
            values.first().cloned().unwrap_or_default()
        }
    };
    let category = preferred(&r.category, &categories);
    let mut rows: Vec<_> = all
        .into_iter()
        .filter(|b| text(b, "category") == category)
        .collect();
    let regions: Vec<String> = rows
        .iter()
        .map(|b| text(b, "region").into())
        .filter(|s: &String| !s.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let region = preferred(&r.region, &regions);
    rows.retain(|b| text(b, "region") == region);
    let ratings: Vec<String> = crate::opening_catalog::catalog()
        .ratings
        .iter()
        .filter(|rating| rows.iter().any(|b| text(b, "rating") == rating.name))
        .map(|r| r.name.clone())
        .collect();
    let rating = preferred(&r.rating, &ratings);
    rows.retain(|b| text(b, "rating") == rating);
    let bucket = |b: &Value| {
        ["0-3Y", "3-7Y", "7-15Y", "15Y+"]
            .into_iter()
            .find(|k| bond_matches_maturity(number(b, "maturity_years"), k))
            .unwrap_or("15Y+")
    };
    let maturities: Vec<String> = ["0-3Y", "3-7Y", "7-15Y", "15Y+"]
        .into_iter()
        .filter(|k| rows.iter().any(|b| bucket(b) == *k))
        .map(str::to_string)
        .collect();
    let maturity = preferred(&r.maturity, &maturities);
    rows.retain(|b| bond_matches_maturity(number(b, "maturity_years"), &maturity));
    rows.sort_by(|a, b| {
        let order = if a.get(&r.sort).is_some_and(Value::is_number) {
            number(a, &r.sort).total_cmp(&number(b, &r.sort))
        } else {
            text(a, if r.sort.is_empty() { "symbol" } else { &r.sort })
                .to_lowercase()
                .cmp(&text(b, if r.sort.is_empty() { "symbol" } else { &r.sort }).to_lowercase())
        };
        if r.descending { order.reverse() } else { order }
    });
    let n = rows.len();
    let average = |key: &str| {
        if n == 0 {
            0.0
        } else {
            crate::python_numeric::sum(rows.iter().map(|b| number(b, key))) / n as f64
        }
    };
    json!({"category":category,"region":region,"rating":rating,"maturity":maturity,"categories":categories,"regions":regions,"ratings":ratings,"maturities":maturities,"total":n,"average_yield":average("yield_to_maturity")*100.0,"average_price":average("price"),"government":rows.iter().filter(|b|text(b,"category")=="Government").count(),"corporate":rows.iter().filter(|b|text(b,"category")!="Government").count(),"rows":rows.into_iter().skip(r.offset).take(100).collect::<Vec<_>>()})
}

pub fn portfolio_extra(w: &GenesisWorld) -> Value {
    let p = crate::investor_view::snapshot(w);
    let mut exposures = vec![];
    let mut region_chart = vec![];
    for (bucket, book, limit) in [
        ("Region", &p.region_exposure, usize::MAX),
        ("Sector", &p.sector_exposure, 5),
        ("Type", &p.asset_type_exposure, usize::MAX),
    ] {
        let mut values: Vec<_> = book.iter().collect();
        values.sort_by(|a, b| b.1.total_cmp(a.1));
        values.truncate(limit);
        let total = crate::python_numeric::sum(values.iter().map(|(_, v)| **v));
        if bucket == "Region" {
            region_chart = values
                .iter()
                .take(6)
                .map(|(k, v)| json!({"name":label(k),"value":v}))
                .collect();
        }
        for (key, value) in values.into_iter().take(8) {
            exposures.push(json!({"bucket":bucket,"name":label(key),"value":value,"share":if total!=0.0 {value/total*100.0}else{0.0}}));
        }
    }
    let loans = crate::python_numeric::sum(
        p.cash
            .iter()
            .map(|c| crate::investor_market::convert(w, c.debt, &c.currency, "GD")),
    );
    let mut positions = serde_json::Map::new();
    for (ticker, position) in w.finance.opening.player.depot.iter() {
        let last_kind = [
            "Stock",
            "Commodity",
            "Crypto",
            "Fund",
            "Index",
            "Derivative",
        ]
        .into_iter()
        .rev()
        .find(|kind| asset_data(w, kind, ticker).is_ok());
        let v = last_kind
            .and_then(|kind| asset_data(w, kind, ticker).ok())
            .unwrap_or(json!({}));
        positions.insert(ticker.into(),json!({"mode":if text(&v,"instrument_type")=="Credit Default Swap"{"CDS"}else if !text(&v,"instrument_type").is_empty(){text(&v,"instrument_type")}else{"Spot"},"expiry":position.contract.expires_at.as_deref().unwrap_or(text(&v,"expires_at"))}));
    }
    let futures:serde_json::Map<String,Value>=w.finance.opening.player.perpetuals.iter().map(|(id,f)| {let q=crate::investor_view::analytics_quote(w,&f.ticker);let price=q.as_ref().map_or(0.0,|q|q.price);let pnl=if f.typ=="LONG" {(price-f.einstiegskurs)*f.groesse}else{(f.einstiegskurs-price)*f.groesse};(id.into(),json!({"name":q.as_ref().map_or(f.ticker.clone(),|q|display_text(&q.name)),"asset_type":q.as_ref().map_or("Other",|q|q.asset_type.as_str()),"sector":q.as_ref().map_or("".into(),|q|label(&q.sector)),"size":f.groesse,"price":price,"pnl":pnl,"value":(f.margin+pnl).max(0.0)}))}).collect();
    json!({"exposures":exposures,"region_chart":region_chart,"loans_gd":loans,"owned_bonds":owned_bonds(w),"positions":positions,"futures":futures})
}
