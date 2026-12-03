//! W31: national generation mix on the existing output/input/price/capex paths.
use crate::{finance_opening::FinanceOpening, world_start::GenesisWorld};
use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const FUELS: [&str; 4] = ["NEWC", "TTF", "CL", "UX"];
pub const SOURCES: [&str; 6] = ["Kohle", "Gas", "Öl", "Kernenergie", "Wind", "Solar"];
fn normalize(mut a: [f64; 6]) -> [f64; 6] {
    let s: f64 = a.iter().sum();
    if s > 0. {
        for x in &mut a {
            *x /= s;
        }
    }
    a
}
fn fx(f: &FinanceOpening, c: &str) -> f64 {
    crate::investor_market::currency_rate(&f.opening.waehrungen_staerke,"GD",c)
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Flow {
    pub days: u32,
    pub production: f64,
    pub demand: f64,
    pub imports: f64,
    pub exports: f64,
    pub served: f64,
    pub price: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Country {
    pub mix: [f64; 6],
    pub opening_mix: [f64; 6],
    pub desired: [f64; 6],
    pub weather: [f64; 2],
    pub available: [f64; 4],
    pub generated: [f64; 6],
    pub fx_opening: f64,
    pub price: f64,
    pub invested: Option<String>,
    pub flow: Flow,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Publication {
    pub date: String,
    pub period: String,
    pub country: String,
    pub mix: [f64; 6],
    pub flow: Flow,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub seed: i64,
    pub start: String,
    pub day: Option<String>,
    pub closed: Option<String>,
    pub fuel_opening: [f64; 4],
    pub elc_opening: f64,
    pub reference_mix: [f64; 6],
    pub countries: BTreeMap<String, Country>,
    pub publications: Vec<Publication>,
}
pub fn initialize(w: &mut GenesisWorld) {
    if !matches!(w.config.economic_model_version.as_str(),"aggregate-energy-v1"|"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1") || w.daily.clock.is_none() {
        return;
    }
    let f = &w.finance;
    let mut countries = BTreeMap::new();
    for c in &f.opening.countries {
        let mut r =
            crate::heterogeneous::stream(&format!("w31:{}:{}:mix", w.config.seed, c.country));
        let mut a = [0.; 6];
        for i in 0..6 {
            a[i] = r.uniform(0.5, 1.5);
            if i < 4
                && f.market.companies.iter().any(|v| {
                    v.asset.land == c.country
                        && v.asset
                            .production
                            .output_mix
                            .0
                            .iter()
                            .any(|(g, q)| g == FUELS[i] && *q > 0.)
                })
            {
                a[i] *= 1.25;
            }
        }
        let mix = normalize(a);
        countries.insert(
            c.country.clone(),
            Country {
                mix,
                opening_mix: mix,
                desired: mix,
                weather: [1.; 2],
                available: [1.; 4],
                generated: [0.; 6],
                fx_opening: fx(f, &c.country),
                price: 1.,
                invested: None,
                flow: Flow::default(),
            },
        );
    }
    let fuel_opening = std::array::from_fn(|i| {
        f.opening
            .commodities
            .iter()
            .find(|r| r.ticker == FUELS[i])
            .unwrap()
            .asset
            .kurs
    });
    let elc_opening = crate::real_economy::quantity(f, "ELC").map_or(100., |q| q.price_index);
    let s = State {
        version: 1,
        seed: w.config.seed,
        start: crate::world_clock::now(w)
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string(),
        day: None,
        closed: None,
        fuel_opening,
        elc_opening,
        reference_mix: [1. / 6.; 6],
        countries,
        publications: vec![],
    };
    w.finance.opening.energy = Some(s.into());
    set_reference_mix(&mut w.finance);
}
pub fn set_reference_mix(f: &mut FinanceOpening) {
    if f.opening.energy.is_none() {
        return;
    }
    let mut mix = [0.; 6];
    let mut total = 0.;
    for c in &f.market.companies {
        let q = c.asset.production.production_capacity
            * c.asset
                .production
                .output_mix
                .0
                .iter()
                .filter(|(g, _)| g == "ELC")
                .map(|(_, v)| v)
                .sum::<f64>();
        if let Some(s) = f
            .opening
            .energy
            .as_ref()
            .unwrap()
            .countries
            .get(&c.asset.land)
        {
            for i in 0..6 {
                mix[i] += s.mix[i] * q;
            }
            total += q;
        }
    }
    if total == 0. {
        for s in f.opening.energy.as_ref().unwrap().countries.values() {
            for i in 0..6 {
                mix[i] += s.mix[i];
            }
        }
    }
    f.opening.energy.as_mut().unwrap().reference_mix = normalize(mix);
}
pub fn begin_day(f: &mut FinanceOpening, date: NaiveDate) {
    let Some(s) = &f.opening.energy else { return };
    let d = date.to_string();
    if s.day.as_ref() == Some(&d) {
        return;
    }
    let first = s.day.is_none();
    let s = f.opening.energy.as_mut().unwrap().make_mut();
    for c in &f.opening.countries {
        let e = s.countries.get_mut(&c.country).unwrap();
        let a = c.values.activity.as_ref().unwrap();
        for i in 0..4 {
            e.available[i] = (1.-a.regional_shortage.get(FUELS[i]).copied().unwrap_or(0.)).clamp(0.,1.);
        }
        if !first {
            let mut rng =
                crate::heterogeneous::stream(&format!("w31:{}:{}:{d}:weather", s.seed, c.country));
            for v in &mut e.weather {
                *v += 0.2 * (rng.uniform(0.9, 1.1) - *v);
            }
        }
    }
    s.day = Some(d);
}
/// Run at the existing production boundary, after known trade events have
/// been processed. This cannot read today's not-yet-produced fuel offers.
pub fn prepare_fuel_coverage(f:&mut FinanceOpening,date:NaiveDate,shocks:&[crate::daily_types::Shock]) {
    if f.opening.energy.is_none(){return;}
    let Some(plan)=f.opening.demand_planning.as_ref().filter(|s|!s.fuel_need.is_empty()) else{return};
    let coverage=crate::country_trade::planned_fuel_coverage(f,&plan.fuel_need,date,shocks);
    let state=f.opening.energy.as_mut().unwrap().make_mut();
    for (c,value) in f.opening.countries.iter().zip(coverage){state.countries.get_mut(&c.country).unwrap().available=value;}
}
pub fn yields(c: &Country) -> [f64; 6] {
    std::array::from_fn(|i| {
        c.mix[i]
            * if i < 4 {
                c.available[i]
            } else {
                c.weather[i - 4]
            }
    })
}
pub fn generation(c: &Country, planned: f64, capacity: f64) -> f64 {
    (planned * yields(c).iter().sum::<f64>())
        .min(capacity)
        .max(0.)
}
fn replace(
    mut needs: BTreeMap<String, f64>,
    outputs: &BTreeMap<String, f64>,
    weights: [f64; 6],
) -> BTreeMap<String, f64> {
    if let Some(q) = outputs.get("ELC") {
        for (i, g) in FUELS.iter().enumerate() {
            let old = match i {
                0 => 0.22,
                1 => 0.34,
                2 => 0.26,
                _ => 0.18,
            };
            let n = needs.entry((*g).into()).or_default();
            *n = (*n - q * old).max(0.) + q * weights[i];
        }
        needs.retain(|_, v| *v > 0.);
    }
    needs
}
pub fn reference_recipe(
    f: &FinanceOpening,
    outputs: &BTreeMap<String, f64>,
    sector: &str,
) -> BTreeMap<String, f64> {
    let needs = crate::demand_planning::recipe(outputs, sector);
    f.opening.energy.as_ref().map_or_else(
        || needs.clone(),
        |s| replace(needs.clone(), outputs, s.reference_mix),
    )
}
pub fn recipe(
    f: &FinanceOpening,
    land: &str,
    outputs: &BTreeMap<String, f64>,
    sector: &str,
) -> BTreeMap<String, f64> {
    let needs = crate::demand_planning::recipe(outputs, sector);
    let Some(c) = f
        .opening
        .energy
        .as_ref()
        .and_then(|s| s.countries.get(land))
    else {
        return needs;
    };
    replace(needs, outputs, normalize(yields(c)))
}
/// Fuel need of the demand-backed dispatch before fuel curtailment. Weather
/// and actual fuel use remain on the existing realised-generation path.
pub(crate) fn planned_recipe(f:&FinanceOpening,land:&str,outputs:&BTreeMap<String,f64>,sector:&str)->BTreeMap<String,f64> {
    let needs=crate::demand_planning::recipe(outputs,sector);
    f.opening.energy.as_ref().and_then(|s|s.countries.get(land)).map_or_else(
        ||needs.clone(),|c|replace(needs.clone(),outputs,c.mix))
}
pub fn finish_production(
    s: &mut State,
    companies: &[crate::companies::ListedCompany],
    results: &[crate::regional_supply::RealisedProduction],
) {
    for c in s.countries.values_mut() {
        c.generated = [0.; 6];
    }
    for (c, r) in companies.iter().zip(results) {
        let e = s.countries.get_mut(&c.asset.land).unwrap();
        let weights = normalize(yields(e));
        let q = r.outputs.get("ELC").copied().unwrap_or(0.);
        for i in 0..6 {
            e.generated[i] += q * weights[i];
        }
    }
}
pub fn input_index(f: &FinanceOpening, land: &str) -> f64 {
    let Some(s) = &f.opening.energy else {
        return 1.;
    };
    let c = &s.countries[land];
    let a = normalize(yields(c));
    let exchange = fx(f, land) / c.fx_opening;
    (0..6)
        .map(|i| {
            a[i] * if i < 4 {
                f.opening
                    .commodities
                    .iter()
                    .find(|r| r.ticker == FUELS[i])
                    .unwrap()
                    .asset
                    .kurs
                    / s.fuel_opening[i]
                    * exchange
            } else {
                1.
            }
        })
        .sum::<f64>()
        .max(1e-12)
}
/// A GD proxy whose ordinary company FX conversion yields exactly the shared
/// national electricity factor; no second currency or price model is applied.
pub fn quote(f: &FinanceOpening, land: &str) -> Option<f64> {
    let s = f.opening.energy.as_ref()?;
    let c = s.countries.get(land)?;
    Some(s.elc_opening * c.price / (fx(f, land) / c.fx_opening))
}
pub fn equipment(mix: [f64; 6]) -> Vec<(&'static str, f64)> {
    vec![
        ("PWRP", 0.65 * mix[..4].iter().sum::<f64>()),
        ("SOLP", 0.65 * mix[5]),
        ("WIND", 0.65 * mix[4]),
        ("GRID", 0.20),
        ("BESS", 0.15),
    ]
}
pub fn basket(f: &FinanceOpening, land: &str, sector: &str) -> Vec<(&'static str, f64)> {
    if sector == "Stromerzeuger" {
        if let Some(c) = f
            .opening
            .energy
            .as_ref()
            .and_then(|s| s.countries.get(land))
        {
            return equipment(c.desired);
        }
    }
    crate::demand_planning::basket(sector)
}
pub fn reference_basket(f: &FinanceOpening, sector: &str) -> Vec<(&'static str, f64)> {
    if sector == "Stromerzeuger" {
        if let Some(s) = &f.opening.energy {
            return equipment(s.reference_mix);
        }
    }
    crate::demand_planning::basket(sector)
}
pub fn invest(f: &mut FinanceOpening, date: NaiveDate) {
    let Some(s) = &f.opening.energy else { return };
    let d = date.to_string();
    let month = date.format("%Y-%m").to_string();
    let mut paid = BTreeMap::<String, (f64, f64)>::new();
    let mut desired = BTreeMap::new();
    for (land, c) in &s.countries {
        let ex = fx(f, land) / c.fx_opening;
        let a = std::array::from_fn(|i| {
            let cost = if i < 4 {
                0.6 + 0.4
                    * f.opening
                        .commodities
                        .iter()
                        .find(|r| r.ticker == FUELS[i])
                        .unwrap()
                        .asset
                        .kurs
                    / s.fuel_opening[i]
                    * ex
            } else {
                1.
            };
            c.opening_mix[i]
                * if i < 4 {
                    0.1 + 0.9 * c.available[i]
                } else {
                    c.weather[i - 4]
                }
                / cost
        });
        desired.insert(land.clone(), normalize(a));
    }
    for r in &f.market.companies {
        let a = &r.asset;
        let share = a
            .production
            .output_mix
            .0
            .iter()
            .filter(|(g, _)| g == "ELC")
            .map(|(_, v)| v)
            .sum::<f64>();
        let v = paid.entry(a.land.clone()).or_default();
        v.0 += a.production.production_capacity * share;
        if let Some(m) = a
            .funded
            .as_ref()
            .and_then(|s| s.last.as_ref())
            .filter(|m| m.date == d)
        {
            v.1 += m.investment() / m.unit_cost * share;
        }
    }
    let s = f.opening.energy.as_mut().unwrap().make_mut();
    for (land, c) in &mut s.countries {
        if c.invested.as_ref() == Some(&month) {
            continue;
        }
        let (total, new) = paid.get(land).copied().unwrap_or_default();
        let new = new.min(total);
        c.desired = desired[land];
        if total > 0. && new > 0. {
            c.mix = normalize(std::array::from_fn(|i| {
                (c.mix[i] * (total - new) + c.desired[i] * new) / total
            }));
        }
        c.invested = Some(month.clone());
    }
}
/// Known completed fuel observations and lagged exporter electricity factors.
/// The W10 price_step supplies the one existing shortage/smoothing component.
pub fn price_bases(w: &GenesisWorld) -> BTreeMap<String, f64> {
    let Some(e) = &w.finance.opening.energy else {
        return BTreeMap::new();
    };
    let Some(p) = &w.daily.prices else {
        return BTreeMap::new();
    };
    let Some(j) = p.goods.iter().position(|g| g.code == "ELC") else {
        return BTreeMap::new();
    };
    let mut cost = BTreeMap::new();
    let mut ex = BTreeMap::new();
    let mut old = BTreeMap::new();
    for (i, c) in p.countries.iter().enumerate() {
        let ratio = p.fx_sum[i] / 1440. / c.fx_opening;
        ex.insert(c.country.clone(), ratio);
        old.insert(c.country.clone(), c.factors[j]);
        let mix = e.countries[&c.country].mix;
        let input = (0..6)
            .map(|i| {
                mix[i]
                    * if i < 4 {
                        let k = p.goods.iter().position(|g| g.code == FUELS[i]).unwrap();
                        p.raw_sum[k] / 1440. / e.fuel_opening[i] * ratio
                    } else {
                        1.
                    }
            })
            .sum::<f64>();
        cost.insert(c.country.clone(), 0.6 + 0.4 * input);
    }
    let mut out = BTreeMap::new();
    for c in &w.finance.opening.countries {
        let a = c.values.activity.as_ref().unwrap();
        let imported = a.imports.get("ELC").copied().unwrap_or(0.);
        let domestic = (a.regional_supply.get("ELC").copied().unwrap_or(0.)
            - a.exports.get("ELC").copied().unwrap_or(0.))
        .max(0.);
        let share = if domestic + imported > 0. {
            imported / (domestic + imported)
        } else {
            0.
        };
        let mut external = 0.;
        let mut weight = 0.;
        if imported > 0. {
            if let Some(partners) = a.trade_partner_details.get("ELC") {
                for (land, q) in &partners.0 {
                    if let (Some(price), Some(exchange)) = (old.get(land), ex.get(land)) {
                        external += q * price * ex[&c.country] / exchange;
                        weight += q;
                    }
                }
            }
        }
        let ext = if weight > 0. {
            external / weight
        } else {
            cost[&c.country]
        };
        out.insert(
            c.country.clone(),
            cost[&c.country] * (1. - share) + share * ext,
        );
    }
    out
}
pub fn after_prices(w: &mut GenesisWorld, date: NaiveDate) {
    let Some(p) = &w.daily.prices else { return };
    let Some(j) = p.goods.iter().position(|g| g.code == "ELC") else {
        return;
    };
    let Some(s) = &mut w.finance.opening.energy else {
        return;
    };
    for c in &p.countries {
        s.countries.get_mut(&c.country).unwrap().price = c.factors[j];
    }
    mark_global(&mut w.finance, date);
}
pub fn mark_global(f: &mut FinanceOpening, date: NaiveDate) {
    let Some(s) = &f.opening.energy else { return };
    let mut total = 0.;
    let mut weighted = 0.;
    for c in &f.opening.countries {
        let q = c
            .values
            .activity
            .as_ref()
            .and_then(|a| a.regional_supply.get("ELC"))
            .copied()
            .unwrap_or(0.);
        total += q;
        weighted += q * s.countries[&c.country].price;
    }
    let factor = if total > 0. {
        weighted / total
    } else {
        s.countries.values().map(|c| c.price).sum::<f64>() / s.countries.len().max(1) as f64
    };
    let opening = s.elc_opening;
    if let Some(r) = f.opening.products.iter_mut().find(|r| r.code == "ELC") {
        r.asset.quantities.price_index = opening * factor;
        let label = crate::daily::date_label(date).into();
        crate::regional_supply::record(
            r.asset
                .quantities
                .histories
                .entry("price_index_history".into())
                .or_default(),
            opening * factor,
            &label,
        );
    }
}

pub fn close_day(w: &mut GenesisWorld, date: NaiveDate) {
    let Some(s) = &w.finance.opening.energy else {
        return;
    };
    let d = date.to_string();
    if s.closed.as_ref() == Some(&d) {
        return;
    }
    let next = date + Duration::days(1);
    let end = next.month() != date.month();
    let s = w.finance.opening.energy.as_mut().unwrap().make_mut();
    for c in &w.finance.opening.countries {
        let e = s.countries.get_mut(&c.country).unwrap();
        let a = c.values.activity.as_ref().unwrap();
        let q = a.regional_supply.get("ELC").copied().unwrap_or(0.);
        let demand = a.regional_demand.get("ELC").copied().unwrap_or(0.);
        let imports = a.imports.get("ELC").copied().unwrap_or(0.);
        let exports = a.exports.get("ELC").copied().unwrap_or(0.);
        let flow = &mut e.flow;
        flow.days += 1;
        flow.production += q;
        flow.demand += demand;
        flow.imports += imports;
        flow.exports += exports;
        flow.served += (q + imports - exports).max(0.).min(demand);
        flow.price += e.price;
        if end {
            s.publications.push(Publication {
                date: d.clone(),
                period: date.format("%Y-%m").to_string(),
                country: c.country.clone(),
                mix: e.mix,
                flow: flow.clone(),
            });
            *flow = Flow::default();
        }
    }
    s.closed = Some(d);
}
#[derive(Debug, Serialize)]
pub struct View {
    pub day: Option<String>,
    pub mix: [f64; 6],
    pub generation: [f64; 6],
    pub sources: [&'static str; 6],
    pub production: f64,
    pub demand: f64,
    pub imports: f64,
    pub exports: f64,
    pub coverage: f64,
    pub import_dependency: f64,
    pub price_index: f64,
}
pub fn view(w: &GenesisWorld, land: &str) -> Option<View> {
    let s = w.finance.opening.energy.as_ref()?;
    let c = s.countries.get(land)?;
    let a = w
        .finance
        .opening
        .countries
        .iter()
        .find(|c| c.country == land)?
        .values
        .activity
        .as_ref()?;
    let get = |m: &BTreeMap<String, f64>| m.get("ELC").copied().unwrap_or(0.);
    let production = get(&a.regional_supply);
    let demand = get(&a.regional_demand);
    let imports = get(&a.imports);
    let exports = get(&a.exports);
    Some(View {
        day: s.day.clone(),
        mix: c.mix,
        generation: c.generated,
        sources: SOURCES,
        production,
        demand,
        imports,
        exports,
        coverage: if demand > 0. {
            ((production + imports - exports) / demand).clamp(0., 1.)
        } else {
            1.
        },
        import_dependency: if demand > 0. {
            (imports / demand).clamp(0., 1.)
        } else {
            0.
        },
        price_index: c.price * 100.,
    })
}
pub fn validate(w: &GenesisWorld) -> Result<(), String> {
    let bad = || "Ungültiges aggregiertes Energiemodell".to_string();
    let Some(s) = &w.finance.opening.energy else {
        return if matches!(w.config.economic_model_version.as_str(),"aggregate-energy-v1"|"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")
            && w.daily.clock.is_some()
        {
            Err(bad())
        } else {
            Ok(())
        };
    };
    let now = crate::world_clock::now(w);
    let pos = |x: f64| x.is_finite() && x > 0.;
    let nonneg = |x: f64| x.is_finite() && x >= 0.;
    let mix =
        |a: &[f64; 6]| a.iter().all(|x| nonneg(*x)) && (a.iter().sum::<f64>() - 1.).abs() < 1e-9;
    if s.version != 1
        || s.seed != w.config.seed
        || s.countries.len() != w.finance.opening.countries.len()
        || !s.fuel_opening.iter().all(|v| pos(*v))
        || !pos(s.elc_opening)
        || !mix(&s.reference_mix)
        || crate::releases::parse(&s.start)? > now
    {
        return Err(bad());
    }
    if let Some(clock) = &w.daily.clock {
        let expected = if clock.step == 0 {
            None
        } else {
            Some((now.date() - Duration::days(i64::from(!clock.begun))).to_string())
        };
        if s.day != expected {
            return Err(bad());
        }
    }
    for c in &w.finance.opening.countries {
        let e = s.countries.get(&c.country).ok_or_else(bad)?;
        if !mix(&e.mix)
            || !mix(&e.opening_mix)
            || !mix(&e.desired)
            || !e
                .weather
                .iter()
                .all(|v| v.is_finite() && (0.9..=1.1).contains(v))
            || !e
                .available
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.).contains(v))
            || !e.generated.iter().all(|v| nonneg(*v))
            || !pos(e.price)
            || !pos(e.fx_opening)
            || e.flow.days > 31
            || ![
                e.flow.production,
                e.flow.demand,
                e.flow.imports,
                e.flow.exports,
                e.flow.served,
                e.flow.price,
            ]
            .iter()
            .all(|v| nonneg(*v))
        {
            return Err(bad());
        }
        if let Some(p) = &w.daily.prices {
            let j = p
                .goods
                .iter()
                .position(|g| g.code == "ELC")
                .ok_or_else(bad)?;
            let v = p
                .countries
                .iter()
                .find(|p| p.country == c.country)
                .ok_or_else(bad)?
                .factors[j];
            if (e.price - v).abs() > 1e-9 * v {
                return Err(bad());
            }
        }
    }
    for p in &s.publications {
        if !s.countries.contains_key(&p.country)
            || !mix(&p.mix)
            || p.flow.days == 0
            || p.flow.days > 31
            || NaiveDate::parse_from_str(&p.date, "%Y-%m-%d").map_err(|_| bad())? > now.date()
        {
            return Err(bad());
        }
    }
    if s.closed
        .as_ref()
        .is_some_and(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").map_or(true, |d| d > now.date()))
    {
        return Err(bad());
    }
    Ok(())
}
