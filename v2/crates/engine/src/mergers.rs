//! W29: funded domestic cash acquisitions; no shareholder or group simulation.
use crate::{
    companies::{Company, ListedCompany, OutputMix},
    world_start::GenesisWorld,
};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Offer {
    pub id: String,
    pub country: String,
    pub buyer: String,
    pub target: String,
    pub buyer_name: String,
    pub target_name: String,
    pub announced: String,
    pub closes: String,
    pub reference_price: f64,
    pub shares: f64,
    pub price: f64,
    pub total: f64,
    pub status: String,
    pub at: String,
    pub acquired_cash: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bridge {
    pub at: String,
    pub capacity: f64,
    pub innovation: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub checked: BTreeMap<String, String>,
    pub cooldown: BTreeMap<String, String>,
    pub active: Vec<Offer>,
    pub recent: BTreeMap<String, Offer>,
    pub merged: BTreeSet<String>,
    pub events: Vec<Offer>,
    // Only two issuer snapshots for the completed day, moved/cheaply cloned
    // until history acknowledgement. Never a second complete world archive.
    pub past_rows: Vec<(String, ListedCompany)>,
}
pub fn initialize(w: &mut GenesisWorld) {
    if matches!(w.config.economic_model_version.as_str(),"cash-mergers-v1"|"resource-reserves-v1"|"aggregate-energy-v1"|"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")
        && w.daily.clock.is_some()
        && w.finance.opening.funded_companies.is_some()
    {
        w.finance.opening.mergers = Some(State {
            version: 1,
            checked: BTreeMap::new(),
            cooldown: BTreeMap::new(),
            active: vec![],
            recent: BTreeMap::new(),
            merged: BTreeSet::new(),
            events: vec![],
            past_rows: vec![],
        });
    }
}
fn iso(t: NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M:%S").to_string()
}
fn parse(t: &str) -> NaiveDateTime {
    crate::releases::parse(t).expect("validated merger time")
}
fn weekday(d: NaiveDate) -> bool {
    d.weekday().number_from_monday() <= 5
}
pub fn announcement(year: i32, month: u32, country: &str) -> NaiveDateTime {
    let mut d = NaiveDate::from_ymd_opt(year, month, 16).unwrap();
    while !weekday(d) {
        d += Duration::days(1);
    }
    d.and_hms_opt(13, 0, 0).unwrap() - Duration::minutes(crate::world_clock::offset(country) as i64)
}
pub fn closing(at: NaiveDateTime, country: &str) -> NaiveDateTime {
    let mut d = (at + Duration::minutes(crate::world_clock::offset(country) as i64)).date();
    for _ in 0..5 {
        d += Duration::days(1);
        while !weekday(d) {
            d += Duration::days(1);
        }
    }
    let close = d.and_hms_opt(17, 0, 0).unwrap()
        - Duration::minutes(crate::world_clock::offset(country) as i64);
    (close.date() + Duration::days(1))
        .and_hms_opt(0, 0, 0)
        .unwrap()
}
pub fn cuts(w: &GenesisWorld, start: NaiveDateTime, end: NaiveDateTime) -> Vec<NaiveDateTime> {
    let Some(s) = &w.finance.opening.mergers else {
        return vec![];
    };
    let mut out = vec![];
    for c in &w.finance.opening.countries {
        for t in [start, end] {
            let local = t + Duration::minutes(crate::world_clock::offset(&c.country) as i64);
            let month = local.format("%Y-%m").to_string();
            if s.checked.get(&c.country) == Some(&month) {
                continue;
            }
            let d = announcement(local.year(), local.month(), &c.country);
            if d > start && d < end {
                out.push(d);
            }
        }
    }
    out
}
pub fn locked_price(w: &GenesisWorld, ticker: &str, shares: f64) -> Option<f64> {
    w.finance
        .opening
        .mergers
        .as_ref()?
        .active
        .iter()
        .find(|o| o.target == ticker)
        .map(|o| o.total / shares.max(1e-12))
}
pub fn stopped(w: &GenesisWorld, ticker: &str) -> bool {
    let now = crate::world_clock::now(w);
    w.finance.opening.mergers.as_ref().is_some_and(|s| {
        s.active.iter().any(|o| {
            o.target == ticker && now >= parse(&o.closes) - Duration::days(1) && {
                let local = now + Duration::minutes(crate::world_clock::offset(&o.country) as i64);
                // The final local session closes strictly before the next UTC midnight.
                let mut d = (parse(&o.announced)
                    + Duration::minutes(crate::world_clock::offset(&o.country) as i64))
                .date();
                for _ in 0..5 {
                    d += Duration::days(1);
                    while !weekday(d) {
                        d += Duration::days(1);
                    }
                }
                local >= d.and_hms_opt(17, 0, 0).unwrap()
            }
        })
    })
}
pub fn free_cash(a: &Company) -> f64 {
    let reserve = a.funded.as_ref().map_or(0., |s| s.reserved_acquisition);
    (a.cash_reserves
        - a.revenue.max(0.) * 0.08
        - (a.market_cap.max(0.) * a.dividend_yield.max(0.) / 12.).min(a.cash_reserves.max(0.))
        - reserve)
        .max(0.)
}
fn earnings(w: &GenesisWorld, ticker: &str) -> Option<f64> {
    Some(
        w.daily
            .releases
            .as_ref()?
            .companies
            .get(ticker)?
            .latest
            .as_ref()?
            .profit
            * 4.,
    )
}
fn recent(s: &State, ticker: &str, at: NaiveDateTime) -> bool {
    s.cooldown.get(ticker).is_some_and(|t| {
        let t = parse(t);
        (at.year() - t.year()) * 12 + at.month() as i32 - (t.month() as i32) < 12
    })
}
fn eligible_buyer(w: &GenesisWorld, r: &ListedCompany, at: NaiveDateTime) -> bool {
    let a = &r.asset;
    let s = w.finance.opening.mergers.as_ref().unwrap();
    a.branche != "Finanzen"
        && a.funded.is_some()
        && !crate::financial_distress::restricted(a)
        && a.sales.is_some()
        && earnings(w, &r.ticker).is_some()
        && crate::ratings::rating_index(Some(&a.rating))
            <= crate::ratings::rating_index(Some("BBB-"))
        && a.funded
            .as_ref()
            .and_then(|s| s.last.as_ref())
            .is_some_and(|m| m.profit > 0.)
        && !recent(s, &r.ticker, at)
        && !s
            .active
            .iter()
            .any(|o| o.buyer == r.ticker || o.target == r.ticker)
}
pub fn quote(
    w: &GenesisWorld,
    buyer: &str,
    target: &str,
    at: NaiveDateTime,
    prices: &BTreeMap<String, f64>,
) -> Option<Offer> {
    let b = w
        .finance
        .market
        .companies
        .iter()
        .find(|r| r.ticker == buyer)?;
    let t = w
        .finance
        .market
        .companies
        .iter()
        .find(|r| r.ticker == target)?;
    quote_pair(w, b, t, at, prices)
}
fn quote_pair(
    w: &GenesisWorld,
    b: &ListedCompany,
    t: &ListedCompany,
    at: NaiveDateTime,
    prices: &BTreeMap<String, f64>,
) -> Option<Offer> {
    let buyer = b.ticker.as_str();
    let target = t.ticker.as_str();
    if buyer == target
        || !eligible_buyer(w, b, at)
        || b.asset.land != t.asset.land
        || b.asset.branche != t.asset.branche
        || t.asset.rating == "D"
    {
        return None;
    }
    let state = w.finance.opening.mergers.as_ref()?;
    if recent(state, target, at)
        || state
            .active
            .iter()
            .any(|o| o.country == t.asset.land || o.target == target || o.buyer == target)
    {
        return None;
    }
    let p = prices
        .get(&format!("Stock:{target}"))
        .copied()
        .unwrap_or(t.asset.kurs);
    let bp = prices
        .get(&format!("Stock:{buyer}"))
        .copied()
        .unwrap_or(b.asset.kurs);
    let total = p * 1.10 * t.asset.aktien_anzahl;
    let m = &w
        .finance
        .opening
        .countries
        .iter()
        .find(|c| c.country == b.asset.land)?
        .values;
    if !p.is_finite()
        || p <= 0.
        || !total.is_finite()
        || total <= 0.
        || p * t.asset.aktien_anzahl > 0.5 * bp * b.asset.aktien_anzahl
        || total > free_cash(&b.asset)
        || earnings(w, target)? / total < m.zins.max(0.03)
        || w.finance
            .opening
            .player
            .depot
            .get(target)
            .is_some_and(|p| p.stueck > t.asset.aktien_anzahl)
    {
        return None;
    }
    Some(Offer {
        id: format!(
            "mna:{}:{}:{buyer}:{target}",
            at.format("%Y-%m"),
            b.asset.land
        ),
        country: b.asset.land.clone(),
        buyer: buyer.into(),
        target: target.into(),
        buyer_name: b.asset.name.clone(),
        target_name: t.asset.name.clone(),
        announced: iso(at),
        closes: iso(closing(at, &b.asset.land)),
        reference_price: p,
        shares: t.asset.aktien_anzahl,
        price: p * 1.10,
        total,
        status: "announced".into(),
        at: iso(at),
        acquired_cash: 0.,
    })
}
fn news(w: &mut GenesisWorld, o: &Offer) {
    let text = match o.status.as_str() {
        "announced" => format!(
            "ÜBERNAHME · {} bietet {:.4} je Aktie für {}. Abschluss {}.",
            o.buyer_name, o.price, o.target_name, o.closes
        ),
        "completed" => format!(
            "FUSION · {} übernimmt {} für {:.2}; Zielaktionäre werden abgefunden.",
            o.buyer_name, o.target_name, o.total
        ),
        _ => format!(
            "ÜBERNAHME ABGEBROCHEN · {} / {}.",
            o.buyer_name, o.target_name
        ),
    };
    crate::daily::add_news(w, text, "Unternehmen");
    let s = w.finance.opening.mergers.as_mut().unwrap();
    s.recent.insert(o.country.clone(), o.clone());
    s.events.push(o.clone());
}
/// Corporate quote changes update existing index weights/NAV once. An offer
/// contains no separate fund cash entitlement or issuer market-cap addition.
fn mark_price(w: &mut GenesisWorld, ticker: &str, price: f64, day_base: bool) {
    let before = crate::world_clock::prices(w);
    let Some(i) = w
        .finance
        .market
        .companies
        .iter()
        .position(|r| r.ticker == ticker)
    else {
        return;
    };
    let old = w.finance.market.companies[i].asset.kurs;
    let country = w.finance.market.companies[i].asset.land.clone();
    let branch = w.finance.market.companies[i].asset.branche.clone();
    let shares = w.finance.market.companies[i].asset.aktien_anzahl;
    let a = &mut w.finance.market.companies[i].asset;
    a.kurs = price;
    a.market_cap = price * shares;
    a.aenderung = if old > 0. {
        (price / old - 1.) * 100.
    } else {
        0.
    };
    for index in &mut w.finance.market.indices {
        let a = &mut index.asset;
        if a.land != country || !(a.branche == "All Sectors" || a.branche == branch) {
            continue;
        }
        let members: Vec<_> = w
            .finance
            .market
            .companies
            .iter()
            .filter(|r| {
                r.asset.land == a.land
                    && (a.branche == "All Sectors" || r.asset.branche == a.branche)
            })
            .collect();
        let current = members
            .iter()
            .map(|r| r.asset.kurs * r.asset.aktien_anzahl)
            .sum::<f64>();
        let previous = current - price * shares + old * shares;
        if previous > 0. {
            a.kurs *= current / previous;
        }
        a.market_cap = current;
        a.constituent_count = members.len();
        a.constituents.0 = members
            .iter()
            .map(|r| {
                (
                    r.ticker.clone(),
                    if current > 0. {
                        r.asset.market_cap / current
                    } else {
                        0.
                    },
                )
            })
            .collect();
    }
    if day_base {
        crate::world_clock::mark_funds(w);
    } else {
        let after = crate::world_clock::prices(w);
        let now = crate::daily::today(w).and_hms_opt(0, 0, 0).unwrap();
        for r in &mut w.finance.funds {
            let f = &mut r.asset;
            let ret = f
                .holdings
                .entries
                .iter()
                .map(|h| {
                    let key = format!("{}:{}", h.asset_type, h.ticker);
                    let p = before.get(&key).copied().unwrap_or(0.);
                    if p > 0. {
                        h.weight * (after.get(&key).copied().unwrap_or(p) / p - 1.)
                    } else {
                        0.
                    }
                })
                .sum::<f64>()
                * (1. - f.cash_allocation)
                * if matches!(
                    f.fund_type.as_str(),
                    "Short ETF" | "Leveraged ETF" | "Short Leveraged ETF"
                ) {
                    f.leverage
                } else {
                    1.
                };
            let c = w.daily.clock.as_mut().unwrap();
            let old = c.nav.get(&r.ticker).copied().unwrap_or(f.kurs);
            let new = (old * (1. + ret)).max(1.);
            c.nav.insert(r.ticker.clone(), new);
            if old > 0. {
                f.aum *= new / old;
            }
            if crate::world_clock::national_open(now, &f.ziel) {
                f.kurs = new;
            }
        }
    }
}
pub fn announce(w: &mut GenesisWorld, o: Offer) -> Result<(), String> {
    let at = crate::releases::parse(&o.announced)?;
    let prices = BTreeMap::from([(format!("Stock:{}", o.target), o.reference_price)]);
    let expected =
        quote(w, &o.buyer, &o.target, at, &prices).ok_or("Ungültiges Übernahmeangebot")?;
    if serde_json::to_value(&o).unwrap() != serde_json::to_value(expected).unwrap() {
        return Err("Übernahmebedingungen stimmen nicht überein".into());
    }
    let i = w
        .finance
        .market
        .companies
        .iter()
        .position(|r| r.ticker == o.buyer)
        .ok_or("Käufer fehlt")?;
    if free_cash(&w.finance.market.companies[i].asset) < o.total {
        return Err("Übernahme nicht finanzierbar".into());
    }
    let s = w
        .finance
        .opening
        .mergers
        .as_mut()
        .ok_or("Übernahmemodell fehlt")?;
    if s.active.iter().any(|a| {
        a.country == o.country
            || a.target == o.target
            || a.buyer == o.buyer
            || a.target == o.buyer
            || a.buyer == o.target
    }) {
        return Err("Übernahme überschneidet sich".into());
    }
    s.cooldown.insert(o.buyer.clone(), o.announced.clone());
    s.cooldown.insert(o.target.clone(), o.announced.clone());
    s.active.push(o.clone());
    w.finance.market.companies[i]
        .asset
        .funded
        .as_mut()
        .unwrap()
        .reserved_acquisition = o.total;
    mark_price(w, &o.target, o.price, true);
    news(w, &o);
    Ok(())
}
pub fn process(w: &mut GenesisWorld, at: NaiveDateTime, prices: &BTreeMap<String, f64>) {
    let Some(state) = &w.finance.opening.mergers else {
        return;
    };
    let due: Vec<_> = w
        .finance
        .opening
        .countries
        .iter()
        .filter_map(|c| {
            let local = at + Duration::minutes(crate::world_clock::offset(&c.country) as i64);
            let month = local.format("%Y-%m").to_string();
            let d = announcement(local.year(), local.month(), &c.country);
            (d == at && state.checked.get(&c.country) != Some(&month))
                .then_some((c.country.clone(), month))
        })
        .collect();
    for (country, month) in due {
        w.finance
            .opening
            .mergers
            .as_mut()
            .unwrap()
            .checked
            .insert(country.clone(), month);
        // Resolve the local pool once. Candidate pairs never rescan the global
        // issuer collection; references expire before RNG or world mutation.
        let local: Vec<_> = w
            .finance
            .market
            .companies
            .iter()
            .filter(|r| r.asset.land == country)
            .collect();
        let mut buyers = BTreeMap::<String, &ListedCompany>::new();
        for &r in local.iter().filter(|r| eligible_buyer(w, r, at)) {
            let key = r.asset.branche.clone();
            let replace = buyers
                .get(&key)
                .is_none_or(|a| free_cash(&r.asset) > free_cash(&a.asset));
            if replace {
                buyers.insert(key, r);
            }
        }
        let mut best: Option<Offer> = None;
        let mut yield_best = 0.;
        for buyer in buyers.values() {
            for target in &local {
                if let Some(o) = quote_pair(w, buyer, target, at, prices) {
                    let y = earnings(w, &o.target).unwrap() / o.total;
                    if y > yield_best {
                        yield_best = y;
                        best = Some(o);
                    }
                }
            }
        }
        if let Some(o) = best {
            if w.rng.random() < 0.01 {
                let _ = announce(w, o);
            }
        }
    }
}
fn combine_sales(a: &mut Company, b: &Company) {
    let Some(t) = &b.sales else { return };
    let Some(s) = &mut a.sales else { return };
    let ra = s.reference_revenue;
    let rb = t.reference_revenue;
    let total = ra + rb;
    let cost_a = ra * (1. - s.reference_margin);
    let cost_b = rb * (1. - t.reference_margin);
    let cost = cost_a + cost_b;
    if let (Some(x),Some(y))=(s.energy_input_opening,t.energy_input_opening){s.energy_input_opening=Some(cost/(cost_a/x+cost_b/y).max(1e-12));}
    let wage = if cost > 0. {
        cost / (cost_a / s.wage + cost_b / t.wage)
    } else {
        s.wage
    };
    let outputs: BTreeSet<_> = s.outputs.keys().chain(t.outputs.keys()).cloned().collect();
    for g in outputs {
        let x = s.outputs.get(&g);
        let y = t.outputs.get(&g);
        let value = x.map_or(0., |v| ra * v.weight) + y.map_or(0., |v| rb * v.weight);
        let quantity = x.map_or(0., |v| v.quantity) + y.map_or(0., |v| v.quantity);
        let weighted = |f: fn(&crate::company_sales::Anchor) -> f64| {
            let qx = x.map_or(0., |v| ra * v.weight);
            let qy = y.map_or(0., |v| rb * v.weight);
            if qx + qy > 0. {
                (qx * x.map_or(0., f) + qy * y.map_or(0., f)) / (qx + qy)
            } else {
                1.
            }
        };
        let p = weighted(|v| v.price);
        let absorption = weighted(|v| v.absorption);
        // Preserve full-plant output anchors and W28's monetary rental share;
        // these weights are not normalized again across all possible products.
        s.outputs.insert(
            g,
            crate::company_sales::Anchor {
                quantity: quantity.max(1e-12),
                weight: value / total,
                price: p,
                absorption,
            },
        );
    }
    let inputs: BTreeSet<_> = s.inputs.keys().chain(t.inputs.keys()).cloned().collect();
    for g in inputs {
        let x = s.inputs.get(&g);
        let y = t.inputs.get(&g);
        let va = x.map_or(0., |v| v.weight * cost_a);
        let vb = y.map_or(0., |v| v.weight * cost_b);
        let sum = va + vb;
        let inv = x.map_or(0., |v| va / v.price) + y.map_or(0., |v| vb / v.price);
        let quantity = x.map_or(0., |v| v.quantity) + y.map_or(0., |v| v.quantity);
        s.inputs.insert(
            g,
            crate::company_sales::Anchor {
                quantity,
                weight: sum / cost.max(1e-12),
                price: if inv > 0. { sum / inv } else { 1. },
                absorption: 1.,
            },
        );
    }
    s.reference_revenue = total;
    s.reference_margin = 1. - cost / total;
    s.wage = wage;
    s.fx = (s.fx * ra + t.fx * rb) / total;
}
fn merge_assets(a: &mut Company, b: &Company, at: NaiveDateTime) {
    let ka = a.production.production_capacity;
    let kb = b.production.production_capacity;
    let k = ka + kb;
    let mut outputs = BTreeMap::<String, f64>::new();
    for (g, v) in &a.production.output_mix.0 {
        *outputs.entry(g.clone()).or_default() += ka * v;
    }
    for (g, v) in &b.production.output_mix.0 {
        *outputs.entry(g.clone()).or_default() += kb * v;
    }
    a.production.output_mix = OutputMix(
        outputs
            .into_iter()
            .map(|(g, v)| (g, v / k.max(1e-12)))
            .collect(),
    );
    a.production.production_capacity = k;
    if let (Some(s), Some(t)) = (&mut a.funded, &b.funded) {
        s.real_unit_cost = (s.real_unit_cost * ka + t.real_unit_cost * kb) / k;
        s.innovation = (s.innovation * ka + t.innovation * kb) / k;
        s.resource_access=(s.resource_access*ka+t.resource_access*kb)/k;
        s.demand_average = (s.demand_average * ka + t.demand_average * kb) / k;
        s.supply_average = (s.supply_average * ka + t.supply_average * kb) / k;
        if let Some(t) = &t.property {
            if let Some(p) = &mut s.property {
                for i in 0..6 {
                    p.pipeline[i] += t.pipeline[i];
                }
                p.supply = (p.supply * ka + t.supply * kb) / k;
            } else {
                s.property = Some(t.clone());
            }
        }
        s.merger = Some(Bridge {
            at: iso(at),
            capacity: k,
            innovation: s.innovation,
        });
        s.reserved_acquisition = 0.;
    }
    combine_sales(a, b);
    a.revenue += b.revenue;
    a.debt += b.debt;
    a.debt_to_market_cap = a.debt / a.market_cap.max(1.);
    // Historical earnings and reports remain historical. New combined earnings
    // enter through actual subsequent production, never by adding old EPS.
    crate::demand_planning::refocus(a);
}
fn redirect(w: &mut GenesisWorld, target: &str, buyer: &str) {
    for b in &mut w.finance.bonds.bonds {
        if b.ticker.as_deref() == Some(target) {
            b.ticker = Some(buyer.into());
        }
    }
    for b in &mut w.finance.opening.player.anleihen {
        if b.ticker.as_deref() == Some(target) {
            b.ticker = Some(buyer.into());
        }
    }
    for d in &mut w.derivatives {
        if d.asset.terms.underlying.as_deref() == Some(target) {
            d.asset.terms.underlying = Some(buyer.into());
        }
    }
    for (_, p) in &mut w.finance.opening.player.depot.0 {
        if p.contract.underlying.as_deref() == Some(target) {
            p.contract.underlying = Some(buyer.into());
        }
    }
}
fn reallocate_funds(w: &mut GenesisWorld, target: &str) {
    let total_return=crate::fund_returns::enabled(w);
    for r in &mut w.finance.funds {
        if !r
            .asset
            .holdings
            .entries
            .iter()
            .any(|h| h.asset_type == "Stock" && h.ticker == target)
        {
            continue;
        }
        let f = &mut r.asset;
        let choice = crate::fund_opening::FundSelection {
            fund_type: f.fund_type.clone(),
            strategy: f.strategy.clone(),
            ziel: f.ziel.clone(),
            branche: f.branche.clone(),
            tracked_index: f.tracked_index.clone(),
        };
        f.holdings.entries = crate::fund_opening::select_underlyings_in_currency(
            &w.finance.market,
            &w.finance.bonds,
            &w.finance.opening.commodities,
            &choice, if total_return{Some(&w.finance.opening.waehrungen_staerke)}else{None},
        );
        f.allocations_dirty = true;
        f.distribution_yield_dirty = true;
    }
    w.finance.fund_runtime_cache_dirty = true;
    crate::fund_daily::invalidate(w);
}
fn finish_quarters(
    w: &mut GenesisWorld,
    o: &Offer,
    target: &ListedCompany,
    target_cash: f64,
    at: NaiveDateTime,
) {
    let Some(s) = &mut w.daily.releases else {
        return;
    };
    if let Some(p) = s.companies.remove(&o.target) {
        if let Some(b) = s.companies.get_mut(&o.buyer) {
            let local = at + Duration::minutes(crate::world_clock::offset(&o.country) as i64);
            let q_end_month = local.month0() / 3 * 3 + 4;
            let end = if q_end_month > 12 {
                NaiveDate::from_ymd_opt(local.year() + 1, 1, 1).unwrap()
            } else {
                NaiveDate::from_ymd_opt(local.year(), q_end_month, 1).unwrap()
            };
            let remaining = (end - local.date()).num_days().max(0) as f64;
            let expected = p.latest.as_ref().map_or(0., |q| q.profit) * remaining / 90.;
            b.flow.expected += expected;
            b.flow.acquisition_cash_flow += target_cash - o.total;
            b.flow.cash_flow += target_cash - o.total;
        }
        let f = p.flow;
        s.quarters.push((
            o.target.clone(),
            o.country.clone(),
            crate::releases::Quarter {
                final_report: true,
                acquisition_cash_flow: f.acquisition_cash_flow,
                funded: f.funded.clone().map(|mut v| {
                    v.capacity = target.asset.production.production_capacity;
                    v.innovation = target.asset.funded.as_ref().unwrap().innovation;
                    v
                }),
                period: f.period,
                at: iso(at),
                revenue: f.revenue,
                profit: f.profit,
                cash_flow: f.cash_flow,
                eps: f.profit / target.asset.aktien_anzahl.max(1.),
                cash: target_cash,
                debt: target.asset.debt,
                equity: None,
                expected: f.expected,
                repricing: 0.,
            },
        ));
    }
}
pub fn close_due(w: &mut GenesisWorld, at: NaiveDateTime) -> Result<(), String> {
    let Some(s) = &w.finance.opening.mergers else {
        return Ok(());
    };
    let due: Vec<_> = s
        .active
        .iter()
        .filter(|o| parse(&o.closes) <= at)
        .cloned()
        .collect();
    for mut o in due {
        let bi = w
            .finance
            .market
            .companies
            .iter()
            .position(|r| r.ticker == o.buyer);
        let ti = w
            .finance
            .market
            .companies
            .iter()
            .position(|r| r.ticker == o.target);
        let valid = bi.zip(ti).is_some_and(|(bi, ti)| {
            let a = &w.finance.market.companies[bi].asset;
            let t = &w.finance.market.companies[ti].asset;
            a.rating != "D"
                && t.rating != "D"
                && a.cash_reserves >= o.total
                && t.cash_reserves + t.sales.as_ref().map_or(0., |s| s.pending.profit()) >= 0.
        });
        if !valid {
            if let Some(i) = bi {
                w.finance.market.companies[i]
                    .asset
                    .funded
                    .as_mut()
                    .unwrap()
                    .reserved_acquisition = 0.;
            }
            w.finance
                .opening
                .mergers
                .as_mut()
                .unwrap()
                .active
                .retain(|a| a.id != o.id);
            mark_price(w, &o.target, o.reference_price, false);
            o.status = "cancelled".into();
            o.at = iso(at);
            news(w, &o);
            continue;
        }
        let target = w.finance.market.companies[ti.unwrap()].clone();
        let buyer_before = w.finance.market.companies[bi.unwrap()].clone();
        let target_cash = target.asset.cash_reserves
            + target
                .asset
                .sales
                .as_ref()
                .map_or(0., |s| s.pending.profit());
        let price = o.total / target.asset.aktien_anzahl;
        if let Some(p) = w.finance.opening.player.depot.remove(&o.target) {
            let amount = p.stueck * price;
            if amount > o.total * (1. + 1e-9) {
                return Err("Abfindung übersteigt ausgegebene Aktien".into());
            }
            crate::investor_trading::credit(w, &o.country, amount);
            crate::investor_trading::realized(w, p.stueck * (price - p.kaufkurs), &o.country);
        }
        let ids: Vec<_> = w
            .finance
            .opening
            .player
            .perpetuals
            .0
            .iter()
            .filter(|(_, p)| p.ticker == o.target)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            crate::investor_trading::close_at(w, &id, Some(price))?;
        }
        finish_quarters(w, &o, &target, target_cash, at);
        redirect(w, &o.target, &o.buyer);
        {
            let a = &mut w.finance.market.companies[bi.unwrap()].asset;
            let cash = a.cash_reserves + target_cash - o.total;
            merge_assets(a, &target.asset, at);
            a.cash_reserves = cash;
        }
        w.finance.market.companies.retain(|r| r.ticker != o.target);
        let s = w.finance.opening.mergers.as_mut().unwrap();
        s.active.retain(|a| a.id != o.id);
        s.merged.insert(o.target.clone());
        let day = (at.date() - Duration::days(1)).to_string();
        s.past_rows.push((day.clone(), buyer_before));
        s.past_rows.push((day, target));
        reallocate_funds(w, &o.target);
        // Refresh membership weights without an index-price movement on deletion.
        for index in &mut w.finance.market.indices {
            let a = &mut index.asset;
            if a.land != o.country {
                continue;
            }
            let rows: Vec<_> = w
                .finance
                .market
                .companies
                .iter()
                .filter(|r| {
                    r.asset.land == a.land
                        && (a.branche == "All Sectors" || r.asset.branche == a.branche)
                })
                .collect();
            let sum = rows.iter().map(|r| r.asset.market_cap).sum::<f64>();
            a.market_cap = sum;
            a.constituent_count = rows.len();
            a.constituents.0 = rows
                .iter()
                .map(|r| {
                    (
                        r.ticker.clone(),
                        if sum > 0. {
                            r.asset.market_cap / sum
                        } else {
                            0.
                        },
                    )
                })
                .collect();
        }
        o.status = "completed".into();
        o.at = iso(at);
        o.acquired_cash = target_cash;
        news(w, &o);
    }
    let live: BTreeSet<_> = w
        .finance
        .market
        .companies
        .iter()
        .map(|r| r.ticker.clone())
        .collect();
    if let Some(s) = &mut w.finance.opening.mergers {
        s.cooldown.retain(|id, d| {
            let d = parse(d);
            live.contains(id)
                && ((at.year() - d.year()) * 12 + at.month() as i32 - d.month() as i32) < 12
        });
    }
    Ok(())
}
pub fn detail(w: &GenesisWorld, ticker: &str) -> serde_json::Value {
    w.finance
        .opening
        .mergers
        .as_ref()
        .and_then(|s| {
            s.active
                .iter()
                .find(|o| o.buyer == ticker || o.target == ticker)
                .or_else(|| {
                    s.recent
                        .values()
                        .find(|o| o.buyer == ticker || o.target == ticker)
                })
        })
        .map_or(serde_json::Value::Null, |o| {
            serde_json::to_value(o).unwrap()
        })
}
pub fn is_merged(w: &GenesisWorld, ticker: &str) -> bool {
    w.finance
        .opening
        .mergers
        .as_ref()
        .is_some_and(|s| s.merged.contains(ticker))
}
pub fn closed_asset(w: &GenesisWorld, ticker: &str) -> Option<serde_json::Value> {
    let s = w.finance.opening.mergers.as_ref()?;
    let o = s
        .recent
        .values()
        .find(|o| o.target == ticker && o.status == "completed")?;
    Some(
        serde_json::json!({"name":o.target_name,"land":o.country,"kurs":o.total/o.shares,"aenderung":0.,"report_status":format!("Fusion mit {} abgeschlossen; Aktie abgefunden.",o.buyer)}),
    )
}
pub fn calendar(w: &GenesisWorld) -> Vec<crate::calendar::EconomicCalendarItem> {
    w.finance
        .opening
        .mergers
        .as_ref()
        .into_iter()
        .flat_map(|s| s.recent.values())
        .map(|o| crate::calendar::EconomicCalendarItem {
            basis: format!("Barangebot · {}", o.status),
            price_index: None,
            monthly_change: None,
            date: crate::daily::date_label(parse(&o.closes).date()),
            time: "00:00 UTC".into(),
            country: o.country.clone(),
            indicator: format!("Übernahmeabschluss · {} / {}", o.buyer_name, o.target_name),
            period: o.announced[..7].into(),
            actual: if o.status == "completed" {
                Some(o.total)
            } else if o.status == "cancelled" {
                Some(0.)
            } else {
                None
            },
            previous: None,
            expected: o.total,
            unit: "Landeswährung".into(),
            history_key: o.id.clone(),
            history: vec![],
            surprise: None,
        })
        .collect()
}
pub fn validate(w: &GenesisWorld) -> Result<(), String> {
    let required = w.config.country_catalog_version == 1
        && matches!(w.config.economic_model_version.as_str(),"cash-mergers-v1"|"resource-reserves-v1"|"aggregate-energy-v1"|"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1");
    let Some(s) = &w.finance.opening.mergers else {
        return if required {
            Err("Übernahmemodell fehlt".into())
        } else {
            Ok(())
        };
    };
    let bad = || "Ungültiges Übernahmemodell".to_string();
    let now = crate::world_clock::now(w);
    let known: BTreeSet<_> = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| c.country.as_str())
        .collect();
    let mut parties = BTreeSet::new();
    let mut countries = BTreeSet::new();
    if s.version != 1
        || s.active.len() > w.finance.opening.countries.len()
        || s.recent.len() > w.finance.opening.countries.len()
        || s.checked.len() > w.finance.opening.countries.len()
    {
        return Err(bad());
    }
    for o in s
        .active
        .iter()
        .chain(s.recent.values())
        .chain(s.events.iter())
    {
        let announced = crate::releases::parse(&o.announced)?;
        let closes = crate::releases::parse(&o.closes)?;
        let at = crate::releases::parse(&o.at)?;
        if !known.contains(o.country.as_str())
            || announced > now
            || at > now
            || at < announced
            || closes != closing(announced, &o.country)
            || o.buyer == o.target
            || o.id
                != format!(
                    "mna:{}:{}:{}:{}",
                    announced.format("%Y-%m"),
                    o.country,
                    o.buyer,
                    o.target
                )
            || ![o.reference_price, o.price, o.shares, o.total]
                .iter()
                .all(|v| v.is_finite() && *v > 0.)
            || !o.acquired_cash.is_finite()
            || o.acquired_cash < 0.
            || (o.price - o.reference_price * 1.10).abs() > 1e-9 * o.price
            || (o.total - o.price * o.shares).abs() > 1e-9 * o.total
            || !matches!(o.status.as_str(), "announced" | "completed" | "cancelled")
        {
            return Err(bad());
        }
    }
    for (country, o) in &s.recent {
        if country != &o.country
            || (o.status == "announced" && !s.active.iter().any(|a| a.id == o.id))
        {
            return Err(bad());
        }
    }
    for o in &s.active {
        if !parties.insert(&o.buyer)
            || !parties.insert(&o.target)
            || !countries.insert(&o.country)
            || o.status != "announced"
            || parse(&o.closes) <= now
        {
            return Err(bad());
        }
        let b = w
            .finance
            .market
            .companies
            .iter()
            .find(|r| r.ticker == o.buyer)
            .ok_or_else(bad)?;
        let t = w
            .finance
            .market
            .companies
            .iter()
            .find(|r| r.ticker == o.target)
            .ok_or_else(bad)?;
        if b.asset.land != o.country
            || t.asset.land != o.country
            || b.asset.branche != t.asset.branche
            || b.asset.branche == "Finanzen"
            || b.asset
                .funded
                .as_ref()
                .is_none_or(|p| (p.reserved_acquisition - o.total).abs() > 1e-9 * o.total)
            || s.cooldown.get(&o.buyer) != Some(&o.announced)
            || s.cooldown.get(&o.target) != Some(&o.announced)
        {
            return Err(bad());
        }
    }
    for r in &w.finance.market.companies {
        if s.merged.contains(&r.ticker) {
            return Err(bad());
        }
        if let Some(p) = &r.asset.funded {
            if !p.reserved_acquisition.is_finite()
                || p.reserved_acquisition < 0.
                || (!s.active.iter().any(|o| o.buyer == r.ticker) && p.reserved_acquisition != 0.)
            {
                return Err(bad());
            }
            if let Some(b) = &p.merger {
                if crate::releases::parse(&b.at)? > now
                    || !b.capacity.is_finite()
                    || b.capacity <= 0.
                    || !b.innovation.is_finite()
                    || !(0.0..=1.).contains(&b.innovation)
                    || b.capacity != r.asset.production.production_capacity
                    || b.innovation != p.innovation
                {
                    return Err(bad());
                }
            }
        }
    }
    for (id, p) in &w.finance.opening.player.depot.0 {
        if let Some(r) = w.finance.market.companies.iter().find(|r| &r.ticker == id) {
            if p.stueck > r.asset.aktien_anzahl * (1. + 1e-9) {
                return Err(bad());
            }
        }
    }
    for d in s.cooldown.values() {
        if crate::releases::parse(d)? > now {
            return Err(bad());
        }
    }
    for (country, month) in &s.checked {
        let d = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").map_err(|_| bad())?;
        if !known.contains(country.as_str()) || d > now.date() {
            return Err(bad());
        }
    }
    Ok(())
}
