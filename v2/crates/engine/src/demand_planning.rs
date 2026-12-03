//! W23: demand-backed aggregate operation, no purchases or new money flows.
use crate::{finance_opening::FinanceOpening, world_start::GenesisWorld};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const CAPITAL: &[&str] = &[
    "MACH", "MINER", "AGM", "CONM", "FACT", "PWRP", "SOLP", "WIND", "GRID", "BESS", "BHW", "CHW",
    "TRAIN", "AIRPL", "SHIPB", "LOGE", "VEH", "MEDT", "BLD", "CEM", "STL", "GLS", "WOOD",
];
pub const CARRIAGE: &[&str] = &["FREIGHT", "SHIP", "AIRF", "RAIL", "PORT", "WARE"];
pub fn capital(code: &str) -> bool {
    CAPITAL.contains(&code)
}
pub fn carriage(code: &str) -> bool {
    CARRIAGE.contains(&code)
}
/// Shared scope for actual cargo demand and cargo-limited trade.
pub fn requires_freight(code: &str) -> bool {
    ![
        "ELC", "HEAT", "REAL", "HLTH", "SDIG", "SOFT", "CLOUD", "PLAT", "MOB", "FIX", "DATA", "LOAN", "INS",
        "ASSETM", "PAY", "EXCH", "CUST", "RISK", "RATING", "WATR", "WASTE", "RND", "EDU", "IP",
        "CYBR", "CRSTORE", "CRPAY", "CRDATA", "CRGRID",
    ]
    .contains(&code)
        && !carriage(code)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Investment {
    pub until: String,
    pub daily: BTreeMap<String, f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub day: Option<String>,
    pub loads: BTreeMap<String, f64>,
    pub capacity: BTreeMap<String, f64>,
    pub initial_capacity: BTreeMap<String, f64>,
    pub operating_reference: BTreeMap<String, f64>,
    pub normal_capital: BTreeMap<String, f64>,
    pub investment_units: BTreeMap<String, f64>,
    pub prices: BTreeMap<String, f64>,
    pub carriage_units: BTreeMap<String, f64>,
    pub moved: BTreeMap<String, f64>,
    pub investment_date: Option<String>,
    pub investments: BTreeMap<String, Investment>,
    /// Unfulfilled desired operating inputs; planning signal, never a purchase.
    pub input_gap: BTreeMap<String, f64>,
    /// Last completed production plan's national total need for the four fuels.
    pub fuel_need: BTreeMap<String, [f64; 4]>,
}
pub fn enabled(f: &FinanceOpening) -> bool {
    f.opening.demand_planning.is_some()
}
pub fn recipe(outputs: &BTreeMap<String, f64>, sector: &str) -> BTreeMap<String, f64> {
    let mut needs = crate::regional_supply::needs(outputs, sector);
    if let Some(q)=outputs.get("REAL") {
        let old=crate::regional_supply::needs(&BTreeMap::from([("REAL".into(),*q)]),sector);
        for (g,v) in old {if let Some(n)=needs.get_mut(&g){*n=(*n-v).max(0.);}}
        for (g,k) in [("ELC",0.05),("WATR",0.02),("WASTE",0.01),("CLEAN",0.01)] {*needs.entry(g.into()).or_default()+=q*k;}
        needs.retain(|_,v|*v>0.);
    }
    // Existing crypto networks have no W12 corporate investment account.
    // Their existing physical requirements must not silently disappear.
    if sector.is_empty() {
        return needs;
    }
    // Equipment is represented by financed W12 spending; carriage by actual
    // goods movement. Do not also demand either once per unit of output.
    needs.retain(|g, _| (!capital(g) || ["BLD","CEM","STL","GLS","WOOD"].contains(&g.as_str())) && !carriage(g));
    // Hardware incorporated into a finished product remains an intermediate;
    // it is distinct from the producer buying equipment for its own operation.
    for (output, input) in [
        ("CELEC", "CHW"),
        ("LOGE", "VEH"),
        ("MINER", "MACH"),
        ("AGM", "MACH"),
        ("CONM", "MACH"),
        ("FACT", "MACH"),
        ("AIRPL", "MACH"),
        ("SHIPB", "MACH"),
        ("TRAIN", "GRID"),
    ] {
        if let Some(q) = outputs.get(output) {
            let old = crate::regional_supply::needs(&BTreeMap::from([(output.into(), *q)]), sector);
            if let Some(v) = old.get(input) {
                *needs.entry(input.into()).or_default() += v;
            }
        }
    }
    let mut add = |output: &str, input: &str, k: f64| {
        if let Some(q) = outputs.get(output) {
            let original =
                crate::regional_supply::needs(&BTreeMap::from([(output.into(), 1.)]), sector);
            if !original.contains_key(input) {
                *needs.entry(input.into()).or_default() += q * k;
            }
        }
    };
    add("VEH", "PARTS", 0.20);
    for o in ["STL", "CHEM", "GLS", "CEM", "ALLOY", "PLAS", "FUEL"] {
        add(o, "HEAT", 0.05);
    }
    for o in ["STL", "ALU", "SEMI", "CHEM", "ALLOY"] {
        add(o, "IGAS", 0.04);
    }
    for o in ["SOFT", "CHW", "SEMI", "SDIG", "API"] {
        add(o, "IP", 0.02);
    }
    add("CARE", "CLEAN", 0.08);
    add("FOOD", "CLEAN", 0.01);
    for o in ["LOAN", "ASSETM", "PAY", "INS"] {
        for input in ["CUST", "EXCH", "RATING"] {
            add(o, input, 0.01);
        }
    }
    needs
}
pub(crate) fn quotes(f: &FinanceOpening) -> BTreeMap<String, f64> {
    f.opening
        .commodities
        .iter()
        .map(|r| (r.ticker.clone(), r.asset.kurs))
        .chain(
            f.opening
                .products
                .iter()
                .map(|r| (r.code.clone(), r.asset.quantities.price_index)),
        )
        .collect()
}
pub(crate) fn fx(f: &FinanceOpening, land: &str) -> f64 {
    crate::investor_market::currency_rate(&f.opening.waehrungen_staerke,"GD",land)
}
pub fn basket(sector: &str) -> Vec<(&'static str, f64)> {
    match sector {
        "Stromerzeuger" => vec![
            ("PWRP", 0.25),
            ("SOLP", 0.20),
            ("WIND", 0.20),
            ("GRID", 0.20),
            ("BESS", 0.15),
        ],
        "Transport und Logistik" => vec![
            ("VEH", 0.20),
            ("TRAIN", 0.15),
            ("AIRPL", 0.15),
            ("SHIPB", 0.15),
            ("LOGE", 0.20),
            ("CHW", 0.15),
        ],
        "Immobilien" => vec![("BLD",0.30),("CEM",0.25),("STL",0.20),("GLS",0.15),("WOOD",0.10)],
        "Landwirtschaft" => vec![("AGM", 0.55), ("CONM", 0.15), ("CHW", 0.15), ("MACH", 0.15)],
        "Edelmetallförderer" | "Öl und Gas" => vec![
            ("MINER", 0.45),
            ("CONM", 0.20),
            ("MACH", 0.20),
            ("CHW", 0.15),
        ],
        "Gesundheit" => vec![("MEDT", 0.60), ("CHW", 0.25), ("BHW", 0.15)],
        _ => vec![("MACH", 0.30), ("FACT", 0.20), ("BHW", 0.25), ("CHW", 0.25)],
    }
}
pub(crate) fn moved(f: &FinanceOpening) -> BTreeMap<String, f64> {
    f.opening
        .countries
        .iter()
        .map(|c| {
            let a = c.values.activity.as_ref().unwrap();
            let v = a
                .regional_supply
                .iter()
                .filter(|(g, _)| requires_freight(g))
                .map(|(g, s)| {
                    s.min(a.regional_demand.get(g).copied().unwrap_or(0.))
                        + a.exports.get(g).copied().unwrap_or(0.)
                })
                .sum();
            (c.country.clone(), v)
        })
        .collect()
}
fn reachable(f: &FinanceOpening) -> BTreeSet<String> {
    let d = crate::world_catalog::catalog();
    let mut active: BTreeSet<String> = d
        .consumer_basket
        .iter()
        .filter(|(_, v)| *v > 0.)
        .map(|(c, _)| c.clone())
        .chain(
            d.commodity_consumer_weights
                .iter()
                .filter(|(_, v)| **v > 0.)
                .map(|(c, _)| c.clone()),
        )
        .chain(CARRIAGE.iter().map(|c| c.to_string()))
        .chain(CAPITAL.iter().map(|c| c.to_string()))
        .collect();
    for network in &f.market.cryptos {
        active.insert(network.asset.service_code.clone());
        for (g, v) in crate::regional_supply::needs(
            &BTreeMap::from([(network.asset.service_code.clone(), 1.)]),
            "",
        ) {
            if v > 0. {
                active.insert(g);
            }
        }
    }
    loop {
        let n = active.len();
        for row in &f.market.companies {
            if let Some(allowed) = crate::companies::catalog()
                .sector_outputs
                .get(&row.asset.branche)
            {
                for code in allowed
                    .iter()
                    .filter(|c| active.contains(*c))
                    .cloned()
                    .collect::<Vec<_>>()
                {
                    let input = recipe(&BTreeMap::from([(code.clone(), 1.)]), &row.asset.branche);
                    for (g, q) in input {
                        if q > 0. && g != code {
                            active.insert(g);
                        }
                    }
                }
            }
        }
        if n == active.len() {
            break;
        }
    }
    active
}
pub fn initialize(f: &mut FinanceOpening, date: NaiveDate) {
    crate::start_calibration::initialize(f, date);
}
pub fn capture_investments(f: &mut FinanceOpening, date: NaiveDate) {
    let Some(s) = f.opening.demand_planning.as_ref() else {
        return;
    };
    let day = date.to_string();
    if s.investment_date.as_ref() == Some(&day) {
        return;
    }
    let current: Vec<_> = f
        .market
        .companies
        .iter()
        .filter_map(|r| {
            let m = r.asset.funded.as_ref()?.last.as_ref()?;
            (m.date == day).then_some((
                r.asset.land.clone(),
                r.asset.branche.clone(),
                m.investment(),
            ))
        })
        .collect();
    if current.is_empty() {
        return;
    }
    let next = if date.month() == 12 {
        NaiveDate::from_ymd_opt(date.year() + 1, 1, 15).unwrap()
    } else {
        NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 15).unwrap()
    };
    let days = (next - date).num_days() as f64;
    let prices = quotes(f);
    let mut orders = BTreeMap::<String, Investment>::new();
    for (land, sector, cash) in current {
        let money = cash / fx(f, &land);
        let o = orders.entry(land.clone()).or_insert_with(|| Investment {
            until: next.to_string(),
            daily: BTreeMap::new(),
        });
        for (g, w) in crate::energy::basket(f,&land,&sector) {
            *o.daily.entry(g.into()).or_default() +=
                money * w / days * s.investment_units[g] * s.prices[g] / prices[g].max(1e-12);
        }
    }
    // Compare with the preceding daily order rate, including a period ending
    // today. Recurring equal orders are already represented in the old plan.
    // An order that expired before today is no longer a current baseline.
    let mut old_daily = BTreeMap::<String, f64>::new();
    for o in s
        .investments
        .values()
        .filter(|o| o.until.as_str() >= day.as_str())
    {
        for (g, q) in &o.daily {
            *old_daily.entry(g.clone()).or_default() += q;
        }
    }
    let mut new_daily = BTreeMap::<String, f64>::new();
    for o in orders.values() {
        for (g, q) in &o.daily {
            *new_daily.entry(g.clone()).or_default() += q;
        }
    }
    let increments: BTreeMap<_, _> = new_daily
        .into_iter()
        .filter_map(|(g, q)| {
            let delta = (q - old_daily.get(&g).copied().unwrap_or(0.)).max(0.);
            (delta > 0.).then_some((g, delta))
        })
        .collect();
    // Use today's installed capacity after monthly settlement/IPO, rather than
    // yesterday's potential. This is only needed once per funded-order date.
    let mut potential = BTreeMap::<String, f64>::new();
    if !increments.is_empty() {
        let units = &f.opening.regional_trade.as_ref().unwrap().supply_units;
        for i in 0..f.market.companies.len() {
            for (g, q) in crate::regional_supply::company_potential(f, i, units) {
                if increments.contains_key(&g) {
                    *potential.entry(g).or_default() += q;
                }
            }
        }
    }
    let s = f.opening.demand_planning.as_mut().unwrap();
    for (g, delta) in increments {
        if let Some(p) = potential.get(&g).filter(|p| **p > 0.) {
            let load = s.loads.entry(g).or_default();
            *load = (*load + delta / p).clamp(0., 1.);
        }
    }
    s.investments = orders;
    s.investment_date = Some(day);
}
pub fn extra(f: &FinanceOpening, date: NaiveDate, land: &str) -> BTreeMap<String, f64> {
    let Some(s) = &f.opening.demand_planning else {
        return BTreeMap::new();
    };
    let mut d = BTreeMap::new();
    if let Some(o) = s
        .investments
        .get(land)
        .filter(|o| o.until.as_str() > date.to_string().as_str())
    {
        d.extend(o.daily.clone());
    }
    let moved = s.moved.get(land).copied().unwrap_or(0.);
    for (g, k) in &s.carriage_units {
        *d.entry(g.clone()).or_default() += moved * k;
    }
    d
}
pub fn factor(f: &FinanceOpening, code: &str) -> f64 {
    f.opening.demand_planning.as_ref().map_or(1., |s| {
        (1.05
            * s.loads
                .get(code)
                .copied()
                .unwrap_or(if capital(code) { 0. } else { 1. }))
        .clamp(0., 1.)
    })
}
pub(crate) fn refocus(a: &mut crate::companies::Company) {
    if let Some((g, _)) = a
        .production
        .output_mix
        .0
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
    {
        a.production.specialization = g.clone();
        a.production.specialization_name = crate::companies::catalog()
            .output_names
            .get(g)
            .cloned()
            .unwrap_or_else(|| g.clone());
        a.production.production_role = if crate::companies::catalog().commodity_codes.contains(g) {
            "extractor"
        } else {
            "processor"
        }
        .into();
    }
}
pub fn new_company(f: &mut FinanceOpening, i: usize) {
    if !enabled(f) || f.market.companies[i].asset.branche == "Finanzen" {
        return;
    }
    let active = reachable(f);
    let a = &mut f.market.companies[i].asset;
    a.production
        .output_mix
        .0
        .retain(|(g, _)| active.contains(g));
    if a.production.output_mix.0.is_empty() {
        if let Some(g) = crate::companies::catalog().sector_outputs[&a.branche]
            .iter()
            .find(|g| active.contains(*g))
        {
            a.production.output_mix.0.push((g.clone(), 1.));
        }
    }
    let total = a
        .production
        .output_mix
        .0
        .iter()
        .map(|(_, v)| v)
        .sum::<f64>();
    if total > 0. {
        for (_, v) in &mut a.production.output_mix.0 {
            *v /= total;
        }
    }
    crate::worldstart::restrict_coastal_output(&a.land, &a.branche, &mut a.production);
    refocus(a);
}
/// Actual final demand plus the missing part of desired operational inputs.
pub fn planned_demand(f:&FinanceOpening,code:&str)->f64 {
    crate::real_economy::quantity(f,code).map_or(0.,|q|q.demand)
        + f.opening.demand_planning.as_ref().and_then(|s|s.input_gap.get(code)).copied().unwrap_or(0.)
}
pub fn finish(f: &mut FinanceOpening, date: NaiveDate) {
    let Some(s) = f.opening.demand_planning.as_ref() else {
        return;
    };
    if s.day.as_deref() == Some(&date.to_string()) {
        return;
    }
    let movement = moved(f);
    let desired: BTreeMap<_, _> = s
        .capacity
        .iter()
        .map(|(g, p)| {
            let d = planned_demand(f, g);
            (g.clone(), if *p > 0. { (d / p).clamp(0., 1.) } else { 0. })
        })
        .collect();
    let s = f.opening.demand_planning.as_mut().unwrap();
    let capacity = &s.capacity;
    s.loads.retain(|g, _| capacity.contains_key(g));
    for (g, value) in desired {
        let old = s.loads.entry(g).or_insert(value);
        *old += (value - *old) / 30.;
    }
    s.moved = movement;
    s.day = Some(date.to_string());
}
pub fn validate(w: &GenesisWorld) -> Result<(), String> {
    let required = w.config.country_catalog_version == 1
        && matches!(w.config.economic_model_version.as_str(),"matched-trade-v1"|"aggregate-property-v1"|"cash-mergers-v1"|"resource-reserves-v1"|"aggregate-energy-v1"|"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1");
    let Some(s) = &w.finance.opening.demand_planning else {
        return if required {
            Err("Nachfrageplanung fehlt".into())
        } else {
            Ok(())
        };
    };
    let finite = |x: &f64| x.is_finite() && *x >= 0.;
    let goods = quotes(&w.finance);
    if s.version != 5
        || s.input_gap.len()!=goods.len()
        || s.input_gap.iter().any(|(g,v)|!goods.contains_key(g)||!finite(v))
        || s.fuel_need.len()!=w.finance.opening.countries.len()
        || w.finance.opening.countries.iter().any(|c|s.fuel_need.get(&c.country).is_none_or(|v|!v.iter().all(finite)))
        || s.loads.keys().ne(s.capacity.keys())
        || s.investment_units.len() != CAPITAL.len()
        || s.investment_units.keys().any(|g| !capital(g))
        || s.carriage_units.len() != CARRIAGE.len()
        || s.carriage_units.keys().any(|g| !carriage(g))
        || s.prices.len() != goods.len()
        || s.initial_capacity.len() != goods.len()
        || s.operating_reference.len() != goods.len()
        || s.normal_capital.len() != goods.len()
        || s.moved.len() != w.finance.opening.countries.len()
        || s.moved.keys().any(|land| {
            !w.finance
                .opening
                .countries
                .iter()
                .any(|c| c.country == *land)
        })
        || s.investment_date.as_ref().is_some_and(|d| {
            NaiveDate::parse_from_str(d, "%Y-%m-%d").map_or(true, |d| d > crate::daily::today(w))
        })
        || s.day.as_ref().is_some_and(|d| {
            NaiveDate::parse_from_str(d, "%Y-%m-%d").map_or(true, |d| d > crate::daily::today(w))
        })
        || [
            &s.loads,
            &s.capacity,
            &s.initial_capacity,
            &s.operating_reference,
            &s.normal_capital,
            &s.investment_units,
            &s.prices,
            &s.carriage_units,
        ]
        .iter()
        .any(|m| m.iter().any(|(g, v)| !goods.contains_key(g) || !finite(v)))
        || s.loads.values().any(|v| *v > 1.)
        || s.prices.values().any(|v| *v <= 0.)
        || s.moved.values().any(|v| !finite(v))
        || s.investments.values().any(|o| {
            NaiveDate::parse_from_str(&o.until, "%Y-%m-%d").is_err()
                || o.daily.iter().any(|(g, v)| !capital(g) || !finite(v))
        })
    {
        return Err("Ungültige Nachfrageplanung".into());
    }
    Ok(())
}
