//! W30: finite national pools; no mines, exploration projects or second price model.
use crate::{finance_opening::FinanceOpening, world_start::GenesisWorld};
use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const CODES: [&str; 24] = [
    "CL", "TTF", "NEWC", "UX", "IRO", "HG", "BAU", "NIK", "LIT", "COB", "SIL", "PHO", "SAL", "LST",
    "STN", "XAU", "XAG", "XPT", "XPD", "RHD", "NDM", "CER", "EUP", "SCD",
];
pub fn finite(g: &str) -> bool {
    CODES.contains(&g)
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub known: f64,
    pub production: f64,
    pub finds: f64,
    pub annual_production: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pool {
    pub reference: f64,
    pub initial_total: f64,
    pub known: f64,
    pub hidden: f64,
    pub extracted: f64,
    pub day_open: f64,
    pub taken: f64,
    pub found_today: f64,
    pub period_production: f64,
    pub public: Snapshot,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Publication {
    pub at: String,
    pub period: String,
    pub country: String,
    pub code: String,
    pub days: u32,
    pub values: Snapshot,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub start: String,
    pub day: Option<String>,
    pub days: u32,
    pub last_release: Option<String>,
    pub public_at: String,
    pub countries: BTreeMap<String, BTreeMap<String, Pool>>,
    pub publications: Vec<Publication>,
}
pub fn initialize(w: &mut GenesisWorld) {
    if !matches!(w.config.economic_model_version.as_str(),"resource-reserves-v1"|"aggregate-energy-v1"|"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")
        || w.finance.opening.regional_trade.is_none()
    {
        return;
    }
    w.finance.opening.resources = None;
    let f = &w.finance;
    let units = &f.opening.regional_trade.as_ref().unwrap().supply_units;
    let mut national = BTreeMap::<String, BTreeMap<String, f64>>::new();
    let mut global = BTreeMap::<String, f64>::new();
    for i in 0..f.market.companies.len() {
        for (g, q) in crate::regional_supply::company_potential(f, i, units) {
            if finite(&g) {
                *global.entry(g.clone()).or_default() += q * 365.;
                *national
                    .entry(f.market.companies[i].asset.land.clone())
                    .or_default()
                    .entry(g)
                    .or_default() += q * 365.;
            }
        }
    }
    let area = |c: &str| crate::countries::reference(c).map_or(1., |c| c.land_area.max(1.).sqrt());
    let total_area: f64 = f.opening.countries.iter().map(|c| area(&c.country)).sum();
    let mut countries = BTreeMap::new();
    for c in &f.opening.countries {
        let mut pools = BTreeMap::new();
        for g in CODES {
            let normal = national
                .get(&c.country)
                .and_then(|m| m.get(g))
                .copied()
                .unwrap_or(0.);
            let reference = normal
                .max(0.1 * global.get(g).copied().unwrap_or(0.) * area(&c.country) / total_area);
            let mut rng = crate::heterogeneous::stream(&format!(
                "w30:{}:{}:{g}:opening",
                w.config.seed, c.country
            ));
            let base = reference * rng.uniform(40., 120.);
            let exists = normal > 0. || rng.random() < 0.35;
            let known = if normal > 0. { base } else { 0. };
            let hidden = if exists { 4. * base - known } else { 0. };
            pools.insert(
                g.into(),
                Pool {
                    reference,
                    initial_total: known + hidden,
                    known,
                    hidden,
                    extracted: 0.,
                    day_open: known,
                    taken: 0.,
                    found_today: 0.,
                    period_production: 0.,
                    public: Snapshot {
                        known,
                        ..Default::default()
                    },
                },
            );
        }
        countries.insert(c.country.clone(), pools);
    }
    let at = crate::world_clock::now(w)
        .format("%Y-%m-%dT%H:%M:%S")
        .to_string();
    w.finance.opening.resources = Some(
        State {
            version: 1,
            start: at.clone(),
            day: None,
            days: 0,
            last_release: None,
            public_at: at,
            countries,
            publications: vec![],
        }
        .into(),
    );
}
/// A repeated production pass uses the same day's original stock, not its
/// already reduced closing balance. Intraday discoveries wait for the next day.
pub fn available(f: &FinanceOpening, country: &str, g: &str) -> bool {
    if !finite(g) {
        return true;
    }
    let Some(s) = &f.opening.resources else {
        return true;
    };
    s.countries
        .get(country)
        .and_then(|m| m.get(g))
        .is_some_and(|p| {
            if s.day.as_deref() == f.opening.datum.get(..10) {
                p.day_open > 0.
            } else {
                p.known > 0.
            }
        })
}
pub fn begin_day(f: &mut FinanceOpening, date: NaiveDate) {
    let Some(s) = &mut f.opening.resources else {
        return;
    };
    let day = date.to_string();
    if s.day.as_ref() == Some(&day) {
        return;
    }
    let s = s.make_mut();
    for pools in s.countries.values_mut() {
        for p in pools.values_mut() {
            p.day_open = p.known;
            p.taken = 0.;
            p.found_today = 0.;
        }
    }
    s.day = Some(day);
    s.days += 1;
    for c in &mut f.market.companies {
        let a = &mut c.asset;
        if let Some(funded) = &mut a.funded {
            let total: f64 = a.production.output_mix.0.iter().map(|(_, v)| v).sum();
            let usable: f64 = a
                .production
                .output_mix
                .0
                .iter()
                .filter(|(g, _)| {
                    !finite(g)
                        || s.countries
                            .get(&a.land)
                            .and_then(|p| p.get(g))
                            .is_some_and(|p| p.known > 0.)
                })
                .map(|(_, v)| v)
                .sum();
            funded.resource_access = if total > 0. {
                (usable / total).clamp(0., 1.)
            } else {
                0.
            };
        }
    }
}
/// Constrain the existing production pass in two linear passes. No company-pair
/// matching and no new input/price/cash calculation. Caller rebuilds its inputs.
pub fn limit(
    s: &mut State,
    companies: &[crate::companies::ListedCompany],
    results: &mut [crate::regional_supply::RealisedProduction],
) {
    let mut totals = BTreeMap::<(&str, &str), f64>::new();
    for (c, r) in companies.iter().zip(results.iter()) {
        for (g, q) in &r.outputs {
            if finite(g) {
                *totals.entry((&c.asset.land, g)).or_default() += q;
            }
        }
    }
    let mut remaining = BTreeMap::<(String, String), (f64, f64, f64)>::new();
    for ((land, g), q) in totals {
        let p = &s.countries[land][g];
        remaining.insert(
            (land.into(), g.into()),
            (
                if q > 0. { (p.day_open / q).min(1.) } else { 0. },
                p.day_open,
                0.,
            ),
        );
    }
    for (c, r) in companies.iter().zip(results) {
        for (g, q) in &mut r.outputs {
            if finite(g) {
                let (factor, rest, sum) = remaining
                    .get_mut(&(c.asset.land.clone(), g.clone()))
                    .unwrap();
                *q = (*q * *factor).min(*rest).max(0.);
                *rest = (*rest - *q).max(0.);
                *sum += *q;
            }
        }
    }
    for (land, pools) in &mut s.countries {
        for (g, p) in pools {
            let taken = remaining
                .get(&(land.clone(), g.clone()))
                .map_or(0., |v| v.2)
                .min(p.day_open);
            let delta = taken - p.taken;
            p.extracted += delta;
            p.period_production += delta;
            p.taken = taken;
            p.known = (p.day_open + p.found_today - taken).max(0.);
        }
    }
}
pub fn chance(p: &Pool) -> f64 {
    if p.reference > 0. {
        0.02 + 0.03 * (1. - (p.known / (10. * p.reference)).clamp(0., 1.))
    } else {
        0.
    }
}
pub fn discover(p: &mut Pool, years: f64) -> f64 {
    let amount = p.hidden.min(p.reference * years.clamp(2., 5.));
    p.hidden = (p.hidden - amount).max(0.);
    p.known += amount;
    p.found_today += amount;
    amount
}
/// Invoked only inside the existing, once-only public commodity release.
pub fn publish(w: &mut GenesisWorld, at: NaiveDateTime) {
    let Some(state) = &w.finance.opening.resources else {
        return;
    };
    let month = at.format("%Y-%m").to_string();
    if state.last_release.as_ref() == Some(&month) {
        return;
    }
    let mut news = vec![];
    let seed = w.config.seed;
    let s = w.finance.opening.resources.as_mut().unwrap().make_mut();
    let days = s.days;
    let at = at.format("%Y-%m-%dT%H:%M:%S").to_string();
    for (country, pools) in &mut s.countries {
        for (g, p) in pools {
            let mut rng =
                crate::heterogeneous::stream(&format!("w30:{seed}:{month}:{country}:{g}:find"));
            let found = if p.hidden > 0. && rng.random() < chance(p) {
                discover(p, rng.uniform(2., 5.))
            } else {
                0.
            };
            p.public = Snapshot {
                known: p.known,
                production: p.period_production.max(0.),
                finds: found,
                annual_production: if days > 0 {
                    p.period_production.max(0.) * 365. / days as f64
                } else {
                    0.
                },
            };
            if found > 0. {
                news.push(format!("{country}: {g} +{found:.2}"));
            }
            s.publications.push(Publication {
                at: at.clone(),
                period: month.clone(),
                country: country.clone(),
                code: g.clone(),
                days,
                values: p.public.clone(),
            });
            p.period_production = 0.;
        }
    }
    s.public_at = at;
    s.last_release = Some(month);
    s.days = 0;
    if !news.is_empty() {
        let count = news.len();
        crate::daily::add_news(
            w,
            format!(
                "ROHSTOFFFUNDE · {count} neue Funde. {}",
                news.into_iter().take(6).collect::<Vec<_>>().join(" · ")
            ),
            "WEISS",
        );
    }
}
#[derive(Serialize)]
pub struct CountryView {
    pub country: String,
    pub known: f64,
    pub production: f64,
    pub finds: f64,
    pub years: Option<f64>,
    pub reserve_share: f64,
    pub production_share: f64,
}
#[derive(Serialize)]
pub struct View {
    pub at: String,
    pub known: f64,
    pub production: f64,
    pub finds: f64,
    pub years: Option<f64>,
    pub countries: Vec<CountryView>,
}
pub fn view(w: &GenesisWorld, g: &str) -> Option<View> {
    if !finite(g) {
        return None;
    }
    let s = w.finance.opening.resources.as_ref()?;
    let known: f64 = s.countries.values().map(|m| m[g].public.known).sum();
    let production: f64 = s.countries.values().map(|m| m[g].public.production).sum();
    let finds: f64 = s.countries.values().map(|m| m[g].public.finds).sum();
    let annual: f64 = s
        .countries
        .values()
        .map(|m| m[g].public.annual_production)
        .sum();
    let countries = s
        .countries
        .iter()
        .filter_map(|(country, pools)| {
            let p = &pools[g].public;
            (p.known > 0. || p.production > 0. || p.finds > 0.).then(|| CountryView {
                country: country.clone(),
                known: p.known,
                production: p.production,
                finds: p.finds,
                years: (p.annual_production > 0.).then(|| p.known / p.annual_production),
                reserve_share: if known > 0. { p.known / known } else { 0. },
                production_share: if production > 0. {
                    p.production / production
                } else {
                    0.
                },
            })
        })
        .collect();
    Some(View {
        at: s.public_at.clone(),
        known,
        production,
        finds,
        years: (annual > 0.).then(|| known / annual),
        countries,
    })
}
pub fn validate(w: &GenesisWorld) -> Result<(), String> {
    let bad = || "Ungültige Rohstoffreserven".to_string();
    let required = matches!(w.config.economic_model_version.as_str(),"resource-reserves-v1"|"aggregate-energy-v1"|"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")
        && w.finance.opening.regional_trade.is_some();
    let Some(s) = &w.finance.opening.resources else {
        return if required { Err(bad()) } else { Ok(()) };
    };
    let now = crate::world_clock::now(w);
    let start = crate::releases::parse(&s.start)?;
    let public_at = crate::releases::parse(&s.public_at)?;
    if public_at < start {
        return Err(bad());
    }
    if let Some(c) = &w.daily.clock {
        let expected = if c.step == 0 {
            None
        } else {
            Some((now.date() - chrono::Duration::days(i64::from(!c.begun))).to_string())
        };
        if s.day != expected {
            return Err(bad());
        }
    }
    let nonneg = |x: f64| x.is_finite() && x >= 0.;
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-8 * a.abs().max(b.abs()).max(1.);
    let snapshot = |p: &Snapshot| {
        [p.known, p.production, p.finds, p.annual_production]
            .into_iter()
            .all(nonneg)
    };
    if s.version != 1
        || s.countries.len() != w.finance.opening.countries.len()
        || s.days > 40
        || crate::releases::parse(&s.start)? > now
        || crate::releases::parse(&s.public_at)? > now
        || s.day.as_ref().is_some_and(|d| {
            NaiveDate::parse_from_str(d, "%Y-%m-%d").map_or(true, |d| d > now.date())
        })
    {
        return Err(bad());
    }
    for c in &w.finance.opening.countries {
        let pools = s.countries.get(&c.country).ok_or_else(bad)?;
        if pools.len() != CODES.len() {
            return Err(bad());
        }
        for g in CODES {
            let p = pools.get(g).ok_or_else(bad)?;
            if ![
                p.reference,
                p.initial_total,
                p.known,
                p.hidden,
                p.extracted,
                p.day_open,
                p.taken,
                p.found_today,
            ]
            .into_iter()
            .all(nonneg)
                || !p.period_production.is_finite()
                || !snapshot(&p.public)
                || p.taken > p.day_open * (1. + 1e-12)
                || !close(p.initial_total, p.known + p.hidden + p.extracted)
                || !close(p.known, p.day_open + p.found_today - p.taken)
            {
                return Err(bad());
            }
        }
    }
    for p in &s.publications {
        if !s.countries.contains_key(&p.country)
            || !finite(&p.code)
            || !snapshot(&p.values)
            || p.days > 40
            || crate::releases::parse(&p.at)? > now
        {
            return Err(bad());
        }
    }
    if let Some(m) = &s.last_release {
        let nominal =
            NaiveDate::parse_from_str(&format!("{m}-15"), "%Y-%m-%d").map_err(|_| bad())?;
        if m.as_str() != s.public_at.get(..7).unwrap_or("")
            || public_at != crate::releases::due(nominal, "GD")
        {
            return Err(bad());
        }
    }
    Ok(())
}
