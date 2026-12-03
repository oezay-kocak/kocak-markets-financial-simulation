//! V1 fast_history.py v3. Correlated coarse steps precede genuine daily burn-in.
use crate::{
    daily::{date_label, date_time},
    daily_types::PricePoint,
    history::SemanticType,
    python_numeric::sum,
    world_start::GenesisWorld,
};
use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoarseCompany {
    pub free_cash_flow_margin: f64,
    #[serde(
        rename = "_workforce_coarse_base_margin",
        skip_serializing_if = "Option::is_none"
    )]
    pub base_margin: Option<f64>,
    #[serde(
        rename = "_workforce_coarse_health",
        skip_serializing_if = "Option::is_none"
    )]
    pub health: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GenerationMetadata {
    /// At most one coarse block; consumed by the history writer. Never a save field.
    #[serde(skip)]
    pub household_months: Vec<(String,crate::households::Month)>,
    #[serde(skip)]
    pub bank_months:Vec<crate::banking::BankMonth>,
    pub extreme_tail_seen: std::collections::BTreeSet<String>,
    pub extreme_tail_events: Vec<serde_json::Value>,
    pub strategy: String,
}
pub fn record_extreme_tails(w: &mut GenesisWorld) {
    let meta = w.generation.get_or_insert_with(Default::default);
    for r in &w.finance.market.companies {
        let a = &r.asset;
        for (metric, value, threshold) in [
            ("cash_reserves", a.cash_reserves, 1e11),
            ("debt", a.debt, 1e11),
            ("market_cap", a.market_cap, 1e12),
            ("kurs", a.kurs, 1e5),
            ("revenue", a.revenue, 1e11),
            ("free_cash_flow", a.free_cash_flow, 25e9),
        ] {
            let number = if threshold == 1e11 {
                "1e+11"
            } else if threshold == 1e12 {
                "1e+12"
            } else if threshold == 1e5 {
                "100000"
            } else {
                "2.5e+10"
            };
            let key = format!("{}:{metric}:{number}", r.ticker);
            if value < threshold || meta.extreme_tail_seen.contains(&key) {
                continue;
            }
            meta.extreme_tail_seen.insert(key);
            let h = &a.historie;
            let begin = h.len().saturating_sub(31);
            let ret = if h.len() - begin >= 2 && h[begin].close() != 0.0 {
                h.last().unwrap().close() / h[begin].close() - 1.0
            } else {
                0.0
            };
            let funding = a.report.as_ref().map_or(0.0, |r| r.funding_rate);
            let coverage = a.report.as_ref().map_or(0.0, |r| r.interest_coverage);
            let score = a.report.as_ref().map_or(0.0, |r| r.credit_score);
            meta.extreme_tail_events.push(serde_json::json!({"date":w.finance.opening.datum,"ticker":r.ticker,"sector":a.branche,"metric":metric,"threshold":threshold,"value":value,"price":a.kurs,"shares_outstanding":a.aktien_anzahl,"market_cap":a.market_cap,"revenue":a.revenue,"free_cash_flow":a.free_cash_flow,"cash":a.cash_reserves,"debt":a.debt,"funding_rate":funding,"interest_coverage":coverage,"rating":a.rating,"credit_score":score,"operating_health":a.operating_health,"capacity":a.production.production_capacity,"capacity_utilization":a.production.capacity_utilization,"recent_30d_return":ret,"valuation_residual":a.fundamental_repricing_remaining,"source":"first_threshold_crossing"}));
        }
    }
}
pub fn reset_player(w: &mut GenesisWorld) {
    let date = date_label(crate::daily::today(w));
    let p = &mut w.finance.opening.player;
    p.bargeld = 0.0;
    p.depot = Default::default();
    p.perpetuals = Default::default();
    p.anleihen.clear();
    for v in p.kredite.values_mut() {
        *v = 0.0;
    }
    for v in p.forex_depot.values_mut() {
        *v = 0.0;
    }
    p.forex_depot.insert("GD".into(), 25000.0);
    p.realisierte_guv_historie.clear();
    p.wealth_history = vec![(25000.0, date)];
    w.finance.opening.status.spiel_pausiert = true;
    w.finance.opening.status.active = true;
    w.daily.running = false;
}
pub fn sanity_gate(w: &GenesisWorld) -> serde_json::Value {
    use serde_json::json;
    let mut errors = vec![];
    let f = &w.finance;
    for (name, empty) in [
        ("countries", f.opening.countries.is_empty()),
        ("stocks", f.market.companies.is_empty()),
        ("commodities", f.opening.commodities.is_empty()),
        ("products", f.opening.products.is_empty()),
        ("currencies", f.opening.currencies.is_empty()),
    ] {
        if empty {
            errors.push(format!("missing {name}"));
        }
    }
    if f.market.cryptos.len() != 32 {
        errors.push("invalid crypto universe size".into());
    }
    if crate::companies::catalog()
        .sectors
        .iter()
        .any(|s| !f.market.companies.iter().any(|r| &r.asset.branche == s))
    {
        errors.push("missing intended company sectors".into());
    }
    if f.market
        .companies
        .iter()
        .map(|r| &r.asset.rating)
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        < 2
    {
        errors.push("corporate ratings collapsed".into());
    }
    let marks = prices(w);
    for ((_, ticker), price) in marks {
        if !price.is_finite() || price <= 0.0 {
            errors.push(format!("invalid price: {ticker}"));
            break;
        }
    }
    for r in &w.derivatives {
        if !r.asset.kurs.is_finite() || r.asset.kurs <= 0.0 {
            errors.push(format!("invalid price: {}", r.ticker));
            break;
        }
    }
    for r in &f.funds {
        if !r.asset.kurs.is_finite() || r.asset.kurs <= 0.0 {
            errors.push(format!("invalid price: {}", r.ticker));
            break;
        }
    }
    for c in &f.opening.countries {
        for (field, value) in [
            ("bip_abs", c.values.bip_abs),
            ("bevoelkerung", c.values.bevoelkerung),
        ] {
            if !value.is_finite() || value <= 0.0 {
                errors.push(format!("invalid {field}: {}", c.country));
                break;
            }
        }
    }
    for r in &f.opening.products {
        for (field, value) in [
            ("supply", r.asset.supply),
            ("demand", r.asset.demand),
            ("inventories", r.asset.inventories),
        ] {
            if !value.is_finite() || value < 0.0 {
                errors.push(format!("invalid product quantity: {}.{field}", r.code));
                break;
            }
        }
    }
    if f.bonds.bonds.is_empty() {
        errors.push("empty bond universe".into());
    }
    json!({"passed":errors.is_empty(),"errors":errors,"warnings":if f.opening.forex_history.is_empty(){vec!["forex history not yet populated"]}else{vec![]}})
}
#[derive(Debug, Clone)]
pub struct Plan {
    pub start: NaiveDate,
    pub target: NaiveDate,
    pub yearly_end: NaiveDate,
    pub monthly_end: NaiveDate,
    pub burn_in_start: NaiveDate,
    pub daily_days: i64,
}
impl Serialize for Plan {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        serde_json::json!({"start":self.start.to_string(),"target":self.target.to_string(),"yearly_end":self.yearly_end.to_string(),"monthly_end":self.monthly_end.to_string(),"burn_in_start":self.burn_in_start.to_string(),"daily_days":self.daily_days}).serialize(s)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeedMarks {
    pub prognose_target: f64,
    pub long_interest: f64,
    pub short_interest: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeedPositioning {
    #[serde(flatten)]
    pub marks: SeedMarks,
    pub open_interest: f64,
}
fn seed_marks(price: f64, cap: f64) -> SeedMarks {
    SeedMarks {
        prognose_target: price.max(0.000001),
        long_interest: cap.max(1.0) * 0.020,
        short_interest: cap.max(1.0) * 0.016,
    }
}
pub fn build_plan(start: NaiveDate, years: i32, burn_in_days: i64) -> Result<Plan, String> {
    let target = start
        .with_year(start.year() + years)
        .ok_or("Ungültiges Zieljahr.")?;
    if target <= start {
        return Err("Ungültige Vorgeschichte.".into());
    }
    let fast = crate::world_config::FAST_PREHISTORY_YEARS.contains(&years);
    let daily_days = if fast {0} else {burn_in_days.max(1).min((target - start).num_days())};
    let burn_in_start = target - Duration::days(daily_days);
    let monthly_start_year = start.year().max(burn_in_start.year() - if fast {1} else {19});
    Ok(Plan {
        start,
        target,
        yearly_end: NaiveDate::from_ymd_opt(monthly_start_year - 1, 12, 31)
            .ok_or("Ungültiger Jahresbereich.")?,
        monthly_end: burn_in_start - Duration::days(1),
        burn_in_start,
        daily_days,
    })
}
pub fn unit(seed: i64, when: NaiveDate, key: &str, salt: &str) -> f64 {
    let digest = Sha256::digest(
        format!(
            "{seed}|{}|3|{when}|{key}|{salt}",
            crate::world_config::ECONOMIC_MODEL_VERSION
        )
        .as_bytes(),
    );
    u64::from_be_bytes(digest[..8].try_into().unwrap()) as f64 / u64::MAX as f64
}
fn uniform(seed: i64, when: NaiveDate, key: &str, lo: f64, hi: f64) -> f64 {
    lo + (hi - lo) * unit(seed, when, key, "u")
}
pub fn normal(seed: i64, when: NaiveDate, key: &str, mean: f64, sigma: f64) -> f64 {
    let u1 = unit(seed, when, key, "n1").max(1e-12);
    let u2 = unit(seed, when, key, "n2");
    mean + sigma * (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}
type Prices = BTreeMap<(String, String), f64>;
fn prices(w: &GenesisWorld) -> Prices {
    let mut p = Prices::new();
    macro_rules! add {
        ($kind:expr,$rows:expr,$key:ident) => {
            for r in $rows {
                p.insert(($kind.into(), r.$key.clone()), r.asset.kurs.max(0.0));
            }
        };
    }
    add!("Stock", &w.finance.market.companies, ticker);
    add!("Commodity", &w.finance.opening.commodities, ticker);
    add!("Crypto", &w.finance.market.cryptos, ticker);
    add!("Index", &w.finance.market.indices, ticker);
    p
}
pub fn advance_correlated(w: &mut GenesisWorld, when: NaiveDate, dt: f64) {
    advance_bucket(w, when, dt, None, None);
}

#[path = "prehistory_macro.rs"]
mod macro_history;
#[path = "prehistory_bond_funds.rs"]
mod bond_funds;

fn advance_bucket(w: &mut GenesisWorld, when: NaiveDate, dt: f64, mut history: Option<&mut macro_history::History>,
    bonds: Option<(&mut bond_funds::HeldBonds, i64)>) {
    if let Some(state) = history.as_deref_mut() { state.begin_bucket(w, dt); }
    let seed = w.config.seed;
    let before_population: Vec<_> = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| c.values.bevoelkerung)
        .collect();
    let before_macro:Vec<_>=w.finance.opening.countries.iter().map(|c|(c.values.bip_abs,c.values.arbeitslosigkeit,c.values.inflation)).collect();
    let before_companies: Vec<_> = w
        .finance
        .market
        .companies
        .iter()
        .map(|c| {
            (
                c.asset.revenue,
                c.asset.production.production_capacity,
                c.asset.cash_reserves,
            )
        })
        .collect();
    let previous_prices = prices(w);
    let previous_caps: BTreeMap<_, _> = w
        .finance
        .market
        .companies
        .iter()
        .map(|r| (r.ticker.clone(), r.asset.market_cap.max(0.0)))
        .collect();
    let global_cycle = normal(seed, when, "global", 0.0, 0.012) * dt.sqrt();
    let mut country_growth = BTreeMap::new();
    for (i, c) in w.finance.opening.countries.iter_mut().enumerate() {
        let region = &c.country;
        let m = &mut c.values;
        let base = 0.012
            + uniform(
                seed,
                when,
                &format!("country:{region}:trend"),
                -0.004,
                0.018,
            );
        let growth = (base * dt
            + global_cycle
            + normal(seed, when, &format!("country:{region}"), 0.0, 0.008) * dt.sqrt())
        .clamp(-0.12, 0.16);
        m.bip_abs = (m.bip_abs * (1.0 + growth)).max(if crate::countries::reference(region).is_some(){1e-9}else{100.0});
        let annual_growth = (growth / dt.max(1.0 / 12.0)).clamp(-0.08, 0.12);
        let (inflation, rate) = if let Some(state) = history.as_deref_mut() {
            state.countries[i].advance(region, m, when, global_cycle, annual_growth,
                w.finance.opening.waehrungen_staerke[region], state.import_price_change, state.signal_duration)
        } else {
            let inflation = (m.inflation * 0.82 + (0.018 + global_cycle * 0.25) * 0.18).clamp(-0.01, 0.12);
            (inflation, (m.zins * 0.80 + (inflation + 0.012) * 0.20).clamp(0.0, 0.18))
        };
        m.inflation = inflation;
        m.zins = rate;
        m.bip_prozent = annual_growth;
        let unemployment_target = (0.052 + (0.015 - annual_growth) * 0.45).clamp(0.02, 0.22);
        let adjustment = 1.0 - (-0.18 * (dt * 12.0).max(1.0)).exp();
        let unemployment = (m.arbeitslosigkeit
            + (unemployment_target - m.arbeitslosigkeit) * adjustment
            + normal(seed, when, &format!("unemployment:{region}"), 0.0, 0.0015) * dt.sqrt())
        .clamp(0.02, 0.22);
        m.arbeitslosigkeit = unemployment;
        let before = m.bevoelkerung;
        let a=m.activity.as_mut().map(|a|a.make_mut()).unwrap();
        let natural=(a.birth_rate.unwrap()-a.death_rate.unwrap())/12.0;
        let h=a.households.as_ref().unwrap();
        let first=NaiveDate::parse_from_str(&format!("{}-01",h.month),"%Y-%m-%d").unwrap();
        let months=(when.year()-first.year())*12+when.month() as i32-first.month() as i32;
        m.bevoelkerung=before*(1.0+natural).powi(months.max(0));
        m.population_growth=m.bevoelkerung/before-1.0;
        let wf=a.workforce.as_mut().unwrap();
        wf.population_interval_years=dt;wf.population_interval_end=Some(when.to_string());
        wf.natural_growth=m.population_growth;wf.economic_population_adjustment=0.0;
        wf.population_growth_annualized=(m.bevoelkerung/before).powf(1.0/dt)-1.0;
        m.expected_growth = annual_growth;
        m.expected_inflation = inflation;
        m.expected_rate = rate;
        m.expected_unemployment = unemployment;
        m.coarse_macro_surprise = Some(0.0);
        m.macro_surprise_momentum = 0.0;
        let debt_ratio = (m.debt_to_gdp
            + normal(seed, when, &format!("debt:{region}"), 0.0, 0.012) * dt.sqrt())
        .clamp(0.15, 1.65);
        m.debt_to_gdp = debt_ratio;
        m.government_debt = m.bip_abs * debt_ratio;
        m.interest_burden = debt_ratio * rate;
        let deficit_ratio = (0.018
            + (unemployment - 0.052).max(0.0) * 0.42
            + (-annual_growth).max(0.0) * 0.24
            + m.interest_burden * 0.18)
            .clamp(-0.045, 0.14);
        let credit_target = (0.024 + annual_growth * 0.42
            - (rate - 0.035).max(0.0) * 0.85
            - (inflation - 0.04).max(0.0) * 0.30)
            .clamp(-0.10, 0.12);
        let credit_growth = m.credit_growth + (credit_target - m.credit_growth) * adjustment;
        m.fiscal_deficit = m.bip_abs * deficit_ratio;
        m.fiscal_impulse = (deficit_ratio - 0.025).clamp(-0.04, 0.08);
        if m.activity.as_ref().and_then(|a|a.banking.as_ref()).is_none(){
            m.credit_growth = credit_growth;
            m.private_credit = (m.private_credit * (1.0 + credit_growth * dt)).max(m.bip_abs * 0.18);
        }
        m.balance_sheet = (m.balance_sheet * (1.0 + (growth + inflation * dt).max(-0.05))).max(if crate::countries::reference(region).is_some(){1e-9}else{1.0});
        country_growth.insert(region.clone(), growth);
    }
    let sector_growth: BTreeMap<_, _> = w
        .finance
        .market
        .companies
        .iter()
        .map(|r| r.asset.branche.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|s| {
            let g = global_cycle
                + normal(
                    seed,
                    when,
                    &format!("sector:{s}"),
                    0.008 * dt,
                    0.018 * dt.sqrt(),
                );
            (s, g)
        })
        .collect();
    for r in &mut w.finance.market.companies {
        let a = &mut r.asset;
        let fundamental = country_growth.get(&a.land).copied().unwrap_or(global_cycle)
            + sector_growth.get(&a.branche).copied().unwrap_or(0.0);
        let company = normal(
            seed,
            when,
            &format!("company:{}", r.ticker),
            0.0,
            0.025 * dt.sqrt(),
        );
        let revenue_factor = (1.0 + fundamental * 0.65 + company * 0.35).max(0.72);
        let price_factor = (1.0 + fundamental + company).max(0.55);
        a.revenue = (a.revenue * revenue_factor).max(1.0);
        let margin = (a
            .coarse
            .as_ref()
            .map_or(0.08, |c| c.base_margin.unwrap_or(c.free_cash_flow_margin))
            + company * 0.08)
            .clamp(-0.08, 0.30);
        let health = a.coarse.as_ref().and_then(|c| c.health);
        a.coarse = Some(CoarseCompany {
            free_cash_flow_margin: margin,
            base_margin: None,
            health,
        });
        a.fcf_margin = margin;
        a.free_cash_flow = a.revenue * margin;
        a.kurs = (a.kurs * price_factor).max(0.05);
        let shares = a.aktien_anzahl.max(1.0);
        a.market_cap = (a.kurs * shares).clamp(a.revenue * 0.45, a.revenue * 16.0);
        a.kurs = a.market_cap / shares;
        a.cash_reserves = (a.cash_reserves * revenue_factor
            + a.free_cash_flow.max(0.0) * dt * 0.25)
            .clamp(0.0, a.revenue * 2.5);
        a.debt = (a.debt * (1.0 + (fundamental * 0.25).max(-0.08))).clamp(0.0, a.market_cap * 1.5);
        a.debt_to_market_cap = a.debt / a.market_cap.max(1.0);
        a.production.production_capacity =
            (a.production.production_capacity * revenue_factor).max(1.0);
    }
    integrate_workforce(w, &before_population, &before_companies, when, dt);
    integrate_households(w,&before_population,&before_macro,when,history.is_none());
    for r in &mut w.finance.opening.commodities {
        let shock = global_cycle * 0.7
            + normal(
                seed,
                when,
                &format!("commodity:{}", r.ticker),
                0.006 * dt,
                0.04 * dt.sqrt(),
            );
        r.asset.kurs = (r.asset.kurs * (1.0 + shock).max(0.55)).max(0.05);
        r.asset.market_cap = (r.asset.market_cap * (1.0 + shock * 0.6).max(0.65)).max(1.0);
    }
    for r in &mut w.finance.market.cryptos {
        let shock = global_cycle
            + normal(
                seed,
                when,
                &format!("crypto:{}", r.ticker),
                0.01 * dt,
                0.10 * dt.sqrt(),
            );
        r.asset.kurs = (r.asset.kurs * (1.0 + shock).max(0.30)).max(0.000001);
        r.asset.market_cap = r.asset.kurs * r.asset.circulating_supply.max(1.0);
    }
    let average_growth = sum(w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| country_growth[&c.country]))
        / w.finance.opening.countries.len().max(1) as f64;
    let inflation = sum(w.finance.opening.countries.iter().map(|c| c.values.inflation))
        / w.finance.opening.countries.len().max(1) as f64;
    let raw_moves: BTreeMap<_, _> = w.finance.opening.commodities.iter().filter(|_| history.is_some()).map(|r| {
        let open = previous_prices[&("Commodity".into(), r.ticker.clone())];
        (r.ticker.as_str(), (r.asset.kurs / open).ln())
    }).collect();
    let recipes = &crate::world_catalog::catalog().recipe_coefficients;
    for r in &mut w.finance.opening.products {
        let imbalance = |supply: f64, demand: f64| (demand - supply) / demand.max(supply).max(1e-12);
        let before = imbalance(r.asset.supply, r.asset.demand);
        let factor = (1.0
            + average_growth * 0.6
            + normal(
                seed,
                when,
                &format!("product:{}", r.code),
                0.0,
                0.015 * dt.sqrt(),
            ))
        .max(0.75);
        r.asset.supply = (r.asset.supply * factor).max(0.0);
        r.asset.demand = (r.asset.demand * (1.0 + average_growth * 0.7).max(0.75)).max(0.0);
        r.asset.inventories =
            (r.asset.inventories * (1.0 + (factor - 1.0) * 0.35).max(0.70)).max(0.0);
        if history.is_some() {
            let (raw, weight) = recipes.iter().find(|(code, _)| code == &r.code)
                .into_iter().flat_map(|(_, recipe)| recipe).filter_map(|(input, weight)|
                    raw_moves.get(crate::world_catalog::normalized_input(input)).map(|value| (value * weight, *weight)))
                .fold((0.0, 0.0), |(sum, total), (value, weight)| (sum + value, total + weight));
            let shortage = imbalance(r.asset.supply, r.asset.demand) - before;
            let change = inflation.ln_1p() * dt + 0.35 * raw / weight.max(1.0) + 0.12 * shortage;
            r.asset.quantities.price_index *= change.clamp(-0.20, 0.25).exp();
        }
    }
    for (currency, strength) in &mut w.finance.opening.waehrungen_staerke {
        if currency == "GD" {
            *strength = 1.0;
            continue;
        }
        let inflation = w
            .finance
            .opening
            .countries
            .iter()
            .find(|c| c.country == *currency)
            .map_or(0.02, |c| c.values.inflation);
        let relative = country_growth.get(currency).copied().unwrap_or(0.0)
            - average_growth
            - inflation * dt * 0.08;
        *strength = (*strength * relative.exp()).clamp(0.05, 20.0);
    }
    let cs = &w.finance.opening.countries;
    let cpi = sum(cs.iter().map(|c| c.values.inflation)) / cs.len().max(1) as f64;
    let rate = sum(cs.iter().map(|c| c.values.zins)) / cs.len().max(1) as f64;
    let m = &mut w.finance.opening.global_macro;
    let growth = (average_growth / dt.max(1.0 / 12.0)).clamp(-0.06, 0.10);
    for (k, v) in [
        ("global_gdp_growth", growth),
        ("global_cpi", cpi),
        ("expected_global_growth", growth),
        ("expected_global_cpi", cpi),
        ("expected_avg_policy_rate", rate),
        ("macro_surprise_index", 0.0),
    ] {
        m.insert(k.into(), v);
    }
    crate::macro_daily::update_sovereign_ratings(w);
    for c in &mut w.finance.opening.countries {
        let m = &mut c.values;
        m.sovereign_funding_rate = (m.zins
            + crate::ratings::rating_spread(Some(&m.rating))
            + (m.debt_to_gdp - 0.75).max(0.0) * 0.012)
            .clamp(0.002, 0.25);
        m.interest_burden = m.debt_to_gdp * m.sovereign_funding_rate;
    }
    let bonds = bonds.map(|(marks, days)| { marks.advance(w, days); &*marks });
    refresh_composites(w, &previous_prices, &previous_caps, bonds);
}
// Retain the generator's coarse macro path, but settle households in calendar
// months. No daily world steps, per-person records or synthetic daily archives.
fn integrate_households(w:&mut GenesisWorld,before_population:&[f64],before_macro:&[(f64,f64,f64)],when:NaiveDate, archive_months:bool){
    let end_macro:Vec<_>=w.finance.opening.countries.iter().map(|c|(c.values.bip_abs,c.values.arbeitslosigkeit,c.values.inflation)).collect();
    let h=w.finance.opening.countries[0].values.activity.as_ref().unwrap().households.as_ref().unwrap();
    let mut cursor=h.last_day.as_ref().map(|d|NaiveDate::parse_from_str(d,"%Y-%m-%d").unwrap()+Duration::days(1))
        .unwrap_or_else(||NaiveDate::parse_from_str(&format!("{}-01",h.month),"%Y-%m-%d").unwrap());
    let first=cursor;let length=(when-first).num_days()+1;
    for (c,p) in w.finance.opening.countries.iter_mut().zip(before_population){c.values.bevoelkerung=*p;}
    while cursor<=when {
        let next=if cursor.month()==12{NaiveDate::from_ymd_opt(cursor.year()+1,1,1).unwrap()}else{NaiveDate::from_ymd_opt(cursor.year(),cursor.month()+1,1).unwrap()};
        let end=when.min(next-Duration::days(1));let fraction=((end-first).num_days()+1) as f64/length as f64;
        for (i,c) in w.finance.opening.countries.iter_mut().enumerate(){let (g,u,p)=before_macro[i];let (eg,eu,ep)=end_macro[i];
            c.values.bip_abs=if end==when{eg}else{g*(eg/g).powf(fraction)};
            c.values.arbeitslosigkeit=u+(eu-u)*fraction;c.values.inflation=p+(ep-p)*fraction;}
        crate::households::begin_day(&mut w.finance,cursor).expect("valid coarse household inputs");
        let month_days=(next-cursor.with_day(1).unwrap()).num_days() as f64;
        let duration=((end-cursor).num_days()+1) as f64/month_days;
        for c in &mut w.finance.opening.countries {
            let closed=crate::households::coarse_month(&mut c.values,end,duration);
            if archive_months && end==next-Duration::days(1){if let Some(meta)=&mut w.generation{meta.household_months.push((c.country.clone(),closed));}}
        }
        crate::banking::advance(&mut w.finance,end,duration).expect("valid coarse banking inputs");
        if archive_months && end==next-Duration::days(1){if let Some(meta)=&mut w.generation{
            for c in &w.finance.opening.countries{let s=c.values.activity.as_ref().unwrap().banking.as_ref().unwrap();
                meta.bank_months.push(crate::banking::BankMonth{date:end.to_string(),region:c.country.clone(),banks:s.banks.clone()});}
        }}
        cursor=end+Duration::days(1);
    }
    crate::society_start::workforce_on(&mut w.finance,when,false);
}
fn integrate_workforce(
    w: &mut GenesisWorld,
    before_population: &[f64],
    before: &[(f64, f64, f64)],
    when: NaiveDate,
    years: f64,
) {
    let end_population: Vec<_> = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| c.values.bevoelkerung)
        .collect();
    let months = years * 12.0;
    struct Path {
        country: Option<usize>,
        intensity: f64,
        start_capacity: f64,
        capacity_log_ratio: f64,
        monthly_revenue_factor: f64,
        revenue: f64,
        margin: f64,
        start_revenue: f64,
        start_cash: f64,
    }
    let countries = &mut w.finance.opening.countries;
    let companies = &mut w.finance.market.companies;
    let paths: Vec<_> = {
        let positions: std::collections::HashMap<_, _> = countries.iter().enumerate().rev()
            .map(|(i, country)| (country.country.as_str(), i)).collect();
        let intensities = &crate::world_catalog::catalog().workforce_intensities;
        companies.iter().zip(before).map(|(r, (rev, cap, cash))| {
            let a = &r.asset;
            Path {
                country: positions.get(a.land.as_str()).copied(),
                intensity: intensities[&crate::world_catalog::sector_code(&a.branche)],
                start_capacity: *cap,
                capacity_log_ratio: (a.production.production_capacity / cap).ln(),
                monthly_revenue_factor: ((a.revenue / rev).ln() / months).exp(),
                revenue: a.revenue,
                margin: a.fcf_margin,
                start_revenue: *rev,
                start_cash: *cash,
            }
        }).collect()
    };
    let mut demands = vec![0.0; countries.len()];
    let mut factors = vec![1.0; paths.len()];
    let mut elapsed = 0.0;
    while elapsed < months {
        let step = 1.0_f64.min(months - elapsed);
        elapsed = (elapsed + step).min(months);
        let decay = 0.78_f64.powf(step);
        demands.fill(0.0);
        for (i, (r, path)) in companies.iter_mut().zip(&paths).enumerate() {
            let a = &mut r.asset;
            let delta = path.country.map(|i| &countries[i])
                .and_then(|c| c.values.activity.as_ref())
                .and_then(|c| c.workforce.as_ref())
                .and_then(|wf| wf.contributions.get(a.sector_code.as_deref().unwrap_or("")))
                .copied()
                .unwrap_or(0.0);
            let coarse = a.coarse.as_mut().unwrap();
            let old_health = coarse.health.unwrap_or(0.0);
            let health = delta + (old_health - delta) * decay;
            let avg = delta + (old_health - delta) * 0.78 * (1.0 - decay) / (0.22 * step);
            let growth = 0.18 * (0.35 * delta + 0.65 * avg);
            factors[i] *= ((growth / path.monthly_revenue_factor).ln_1p() * step).exp();
            coarse.health = Some(health);
            a.production.production_capacity =
                path.start_capacity * (path.capacity_log_ratio * elapsed / months).exp() * factors[i];
            // Sum in company order, using the newly updated capacity.
            if let Some(country) = path.country {
                demands[country] += a.production.production_capacity.max(0.0) * 575.0 * path.intensity;
            }
            if elapsed == months {
                a.revenue = (path.revenue * factors[i]).max(1.0);
                coarse.base_margin = Some(path.margin);
                a.fcf_margin = (path.margin + 0.06 * delta + 0.16 * health).clamp(-0.08, 0.30);
                coarse.free_cash_flow_margin = a.fcf_margin;
                a.free_cash_flow = a.revenue * a.fcf_margin;
                a.cash_reserves = (path.start_cash * a.revenue / path.start_revenue
                    + a.free_cash_flow.max(0.0) * years * 0.25)
                    .clamp(0.0, a.revenue * 2.5);
            }
        }
        for (i, c) in countries.iter_mut().enumerate() {
            let start = before_population[i];
            let end = end_population[i];
            c.values.bevoelkerung = if elapsed == months {
                end
            } else {
                start * ((end / start).ln() * elapsed / months).exp()
            };
        }
        let remaining = ((months - elapsed) / 12.0 * 365.2425).round_ties_even() as i64;
        let date = (when - Duration::days(remaining)).to_string();
        for (country, demand) in countries.iter_mut().zip(&demands) {
            crate::society_start::apply_workforce(country, &date, *demand, false);
        }
    }
}
fn refresh_composites(
    w: &mut GenesisWorld,
    previous: &Prices,
    previous_caps: &BTreeMap<String, f64>,
    bonds: Option<&bond_funds::HeldBonds>,
) {
    let caps: BTreeMap<_, _> = w
        .finance
        .market
        .companies
        .iter()
        .map(|r| (r.ticker.clone(), r.asset.market_cap.max(0.0)))
        .collect();
    for r in &mut w.finance.market.indices {
        let a = &mut r.asset;
        let old = sum(a
            .constituents
            .0
            .iter()
            .map(|(c, _)| previous_caps.get(c).copied().unwrap_or(0.0)));
        let current = sum(a
            .constituents
            .0
            .iter()
            .map(|(c, _)| caps.get(c).copied().unwrap_or(0.0)));
        let old_level = a.kurs.max(0.05);
        if old > 0.0 {
            a.kurs = (old_level * current / old).max(0.05);
        }
        a.market_cap = current;
        a.constituent_count = a.constituents.0.len();
        for (c, v) in &mut a.constituents.0 {
            *v = if current != 0.0 {
                caps.get(c).copied().unwrap_or(0.0) / current
            } else {
                0.0
            };
        }
        a.aenderung = (a.kurs / old_level - 1.0) * 100.0;
    }
    let current = prices(w);
    for r in &mut w.finance.funds {
        let a = &mut r.asset;
        let mut ret = 0.0;
        for h in &a.holdings.entries {
            if h.asset_type == "Bond" {
                if let Some(gain) = bonds.and_then(|marks| marks.gain(&h.ticker, &a.land, 1.0)) {
                    ret += h.weight * gain;
                }
                continue;
            }
            let key = (h.asset_type.clone(), h.ticker.clone());
            let old = previous.get(&key).copied().unwrap_or(0.0);
            let new = current.get(&key).copied().unwrap_or(old);
            if old > 0.0 && new.is_finite() {
                ret += h.weight * (new / old - 1.0);
            }
        }
        if ["Short ETF", "Leveraged ETF", "Short Leveraged ETF"].contains(&a.fund_type.as_str()) {
            ret *= a.leverage;
        }
        ret *= 1.0 - a.cash_allocation.clamp(0.0, 1.0);
        let old = a.kurs.max(0.05);
        a.kurs = (old * (1.0 + ret).max(0.05)).max(0.05);
        a.aenderung = (a.kurs / old - 1.0) * 100.0;
        a.aum = (a.aum.max(1.0) * (1.0 + ret).max(0.05)).max(1.0);
        a.market_cap = a.aum;
    }
}
pub fn handoff(w: &mut GenesisWorld, plan: &Plan) {
    handoff_at(w, plan, None);
}

fn handoff_at(w: &mut GenesisWorld, plan: &Plan, issue: Option<(NaiveDate, &[crate::opening::CountryOpening])>) {
    w.finance.opening.datum = date_time(plan.burn_in_start);
    for r in &mut w.finance.market.companies {
        let a = &mut r.asset;
        let margin = a.free_cash_flow / a.revenue.max(1.0);
        a.previous_revenue = a.revenue.max(1.0);
        a.revenue_growth = 0.0;
        a.previous_revenue_growth = 0.0;
        a.previous_free_cash_flow = a.free_cash_flow;
        a.fcf_margin = margin;
        a.previous_fcf_margin = margin;
        // W07 bank earnings include expected losses; the cash proxy does not.
        // Preserve that distinction when handing the coarse world to runtime.
        a.eps = a.report.as_ref().and_then(|r|r.bank_report.as_ref()).map_or_else(
            ||(a.free_cash_flow / a.aktien_anzahl.max(1.0)).max(0.1),
            |b|b.net_income/a.aktien_anzahl.max(1.0));
        a.previous_eps = a.eps;
        a.previous_dividend_yield = a.dividend_yield;
        a.operating_health = a.coarse.as_ref().and_then(|c| c.health).unwrap_or(0.0);
        if let Some(c) = &mut a.coarse {
            c.base_margin = None;
            c.health = None;
            c.free_cash_flow_margin = margin;
        }
        a.fundamental_repricing_remaining = 0.0;
        a.fundamental_repricing_days = 0;
        a.psychology = Some(Default::default());
        a.news_momentum = 0.0;
    }
    if plan.daily_days != 0 {
        install_lookbacks(w, plan.burn_in_start);
    }
    // Aggregate periods are history, not completed live simulation days.
    w.daily.last_completed = (plan.daily_days != 0)
        .then(|| date_time(plan.burn_in_start - Duration::days(1)));
    w.finance.opening.status.last_report_month = -1;
    w.finance.opening.status.last_policy_date = None;
    w.finance.bonds = crate::bond_opening::initialize_bonds_at(
        &mut w.rng,
        &mut w.finance.market.companies,
        &mut w.finance.opening.countries,
        plan.burn_in_start,
        issue,
    );
    w.daily.bond_archive.clear();
    w.daily.bond_archive_count = 0;
    w.daily.bond_refresh_cursor = None;
}
fn install_lookbacks(w: &mut GenesisWorld, end: NaiveDate) {
    macro_rules! book {
        ($rows:expr) => {
            for r in $rows {
                let a = &mut r.asset;
                let price = a.kurs.max(0.000001);
                a.historie = (0..180)
                    .map(|i| {
                        PricePoint::Legacy((
                            price * (0.99 + i as f64 / 18000.0),
                            date_label(end - Duration::days(179 - i)).into(),
                            "burn-in seed".into(),
                        ))
                    })
                    .collect();
                a.aenderung = 0.0;
            }
        };
    }
    book!(&mut w.finance.market.companies);
    book!(&mut w.finance.opening.commodities);
    book!(&mut w.finance.market.cryptos);
    book!(&mut w.finance.funds);
    for r in &mut w.finance.market.companies {
        let a = &mut r.asset;
        a.prognose_target = a.kurs.max(0.000001);
        let cap = a.market_cap.max(1.0);
        a.long_interest = cap * 0.020;
        a.short_interest = cap * 0.016;
        a.open_interest = cap * 0.036;
    }
    for r in &mut w.finance.opening.commodities {
        let a = &mut r.asset;
        a.prognose_target = a.kurs.max(0.000001);
        let cap = a.market_cap.max(1.0);
        a.long_interest = cap * 0.020;
        a.short_interest = cap * 0.016;
        a.open_interest = cap * 0.036;
    }
    for r in &mut w.finance.market.cryptos {
        let a = &mut r.asset;
        a.prognose_target = Some(a.kurs.max(0.000001));
        let cap = a.market_cap.max(1.0);
        a.long_interest = cap * 0.020;
        a.short_interest = cap * 0.016;
        a.open_interest = cap * 0.036;
    }
    for r in &mut w.finance.funds {
        let a = &mut r.asset;
        a.seed_marks = Some(SeedPositioning {
            marks: seed_marks(a.kurs, a.market_cap),
            open_interest: a.market_cap.max(1.0) * 0.036,
        });
    }
    // V1 also adds these lookback fields to indices and derivatives.
    for r in &mut w.finance.market.indices {
        r.asset.historie = (0..180)
            .map(|i| {
                PricePoint::Legacy((
                    r.asset.kurs.max(0.000001) * (0.99 + i as f64 / 18000.0),
                    date_label(end - Duration::days(179 - i)).into(),
                    "burn-in seed".into(),
                ))
            })
            .collect();
        r.asset.aenderung = 0.0;
        r.asset.seed_marks = Some(SeedPositioning {
            marks: seed_marks(r.asset.kurs, r.asset.market_cap),
            open_interest: r.asset.market_cap.max(1.0) * 0.036,
        });
    }
    for r in &mut w.derivatives {
        let a = &mut r.asset;
        let price = a.kurs.max(0.000001);
        a.historie = (0..180)
            .map(|i| {
                PricePoint::Legacy((
                    price * (0.99 + i as f64 / 18000.0),
                    date_label(end - Duration::days(179 - i)).into(),
                    "burn-in seed".into(),
                ))
            })
            .collect();
        a.aenderung = 0.0;
        a.seed_marks = Some(seed_marks(price, a.market_cap));
        let cap = a.market_cap.max(1.0);

        a.open_interest = cap * 0.036;
    }
    let forex_seed_count=if crate::worldstart::enabled(&w.finance){2}else{180};
    for h in &mut w.finance.opening.forex_history {
        let (base, quote) = h.pair.split_once('/').unwrap();
        let rate = crate::investor_market::currency_rate(&w.finance.opening.waehrungen_staerke,base,quote);
        h.points = (0..forex_seed_count)
            .map(|i| {
                (
                    rate,
                    date_label(end - Duration::days(forex_seed_count - 1 - i)).into(),
                    "burn-in seed".into(),
                )
            })
            .collect();
    }
    for c in &w.finance.opening.countries {
        let m = &c.values;
        for (suffix, value) in [
            ("ZINS", m.zins),
            ("BIP", m.bip_abs),
            ("INF", m.inflation),
            ("ALO", m.arbeitslosigkeit),
            ("BS", m.balance_sheet),
            ("DEBT_GDP", m.debt_to_gdp),
            ("CREDIT", m.credit_growth),
            ("DEFICIT", m.fiscal_deficit),
        ] {
            w.finance.opening.macro_history.insert(
                format!("{}_{suffix}", c.country),
                (0..24)
                    .map(|i| {
                        (
                            value,
                            date_label(end - Duration::days(30 * (23 - i))),
                            "burn-in seed".into(),
                        )
                    })
                    .collect(),
            );
        }
    }
    w.finance.opening.global_macro_history = w
        .finance
        .opening
        .global_macro
        .iter()
        .map(|(k, v)| {
            (
                k.clone(),
                (0..180)
                    .map(|i| {
                        (
                            *v,
                            date_label(end - Duration::days(179 - i)),
                            "burn-in seed".into(),
                        )
                    })
                    .collect(),
            )
        })
        .collect();
    crate::macro_daily::update_liquidity_index(&mut w.finance);
    w.finance.opening.gli_history = vec![15420.0; 180];
}
#[derive(Clone, Copy)]
pub struct Bucket {
    pub resolution: &'static str,
    pub start: NaiveDate,
    pub end: NaiveDate,
}
pub fn coarse_history(
    w: &mut GenesisWorld,
    years: i32,
    burn_in: i64,
    mut capture: impl FnMut(&mut GenesisWorld, &Bucket, usize, usize) -> Result<(), String>,
) -> Result<Plan, String> {
    let plan = build_plan(crate::daily::today(w), years, burn_in)?;
    let fast = plan.daily_days == 0;
    let mut national_prices = fast.then(|| macro_history::History::new(w, plan.start));
    let mut bond_marks = fast.then(|| bond_funds::HeldBonds::new(w));
    let opening_product_prices: Vec<_> = w.finance.opening.products.iter()
        .map(|r| r.asset.quantities.price_index).collect();
    // Coarse synthetic buckets keep their existing aggregate approximation.
    // Do not project a frozen opening-day W11 firm result across fifty years.
    w.finance.opening.energy=None;
    w.finance.opening.resources=None;
    w.finance.opening.financial_distress=None;
    for c in &mut w.finance.opening.countries {if let Some(s)=c.values.activity.as_mut().and_then(|a|a.banking.as_mut()){s.resolution=None;}}
    for c in &mut w.finance.opening.countries{if let Some(a)=&mut c.values.activity{a.sovereign=None;a.fiscal_policy=None;a.aggregate_activity=None;}}
    w.finance.opening.mergers=None;
    w.finance.opening.property=None;
    let planning=w.finance.opening.demand_planning.take().is_some();
    let sales=w.finance.market.companies.iter().any(|c|c.asset.sales.is_some());
    if sales {for c in &mut w.finance.market.companies {c.asset.sales=None;}}
    let funded=w.finance.opening.funded_companies.take().is_some();
    if funded {for c in &mut w.finance.market.companies {c.asset.funded=None;}}
    let regional_trade=w.finance.opening.regional_trade.take().is_some();
    if regional_trade {for c in &mut w.finance.market.companies {if let Some(a)=&mut c.asset.activity {a.realised=None;}}}
    // Coarse synthetic history remains the existing approximation. Organic
    // measurement starts at its actual hourly handoff, without invented CPI.
    if w.daily.prices.is_some(){for c in &mut w.finance.opening.countries{c.values.activity.as_mut().map(|a|a.make_mut()).unwrap().households.as_mut().unwrap().model_version=1;}}
    let mut buckets = vec![];
    for year in plan.start.year()..=plan.yearly_end.year() {
        buckets.push(Bucket {
            resolution: "yearly",
            start: NaiveDate::from_ymd_opt(year, 1, 1).unwrap(),
            end: NaiveDate::from_ymd_opt(year, 12, 31).unwrap(),
        });
    }
    let mut cursor = NaiveDate::from_ymd_opt(plan.yearly_end.year() + 1, 1, 1).unwrap();
    while cursor <= plan.monthly_end {
        let next = if cursor.month() == 12 {
            NaiveDate::from_ymd_opt(cursor.year() + 1, 1, 1).unwrap()
        } else {
            cursor.with_month(cursor.month() + 1).unwrap()
        };
        buckets.push(Bucket {
            resolution: "monthly",
            start: cursor,
            end: (next - Duration::days(1)).min(plan.monthly_end),
        });
        cursor = next;
    }
    let total = buckets.len();
    let mut previous = plan.start;
    let mut contracts = None;
    for (i, b) in buckets.iter().enumerate() {
        let last_market_open = (fast && i + 1 == total).then(|| market_path::Opening::capture(w));
        if last_market_open.is_some() {
            contracts = Some(contract_history::Contracts::capture(w, b.end));
        }
        let dt = ((b.end - previous).num_days() as f64 / 365.2425).max(1.0 / 365.0);
        let before:Vec<_>=w.finance.opening.countries.iter().map(|c|serde_json::json!({"growth":c.values.bip_prozent,"unemployment":c.values.arbeitslosigkeit,"inflation":c.values.inflation})).collect();
        advance_bucket(w, b.end, dt, national_prices.as_mut(),
            bond_marks.as_mut().map(|marks| (marks, (b.end - previous).num_days())));
        crate::politics_daily::advance_coarse(w, previous, b.end, &before);
        if fast {
            // Keep the current household, bank and political state. Only
            // the detailed-mode exporter consumes the intermediate events.
            w.politics_events.clear();
            w.daily.politics_months.clear();
        }
        if let Some(open) = last_market_open {
            market_path::install(w, open, b.start, b.end, bond_marks.as_ref().unwrap());
        }
        // Coarse years represent the elapsed profile-review calendar, while
        // keeping their existing aggregate specialization approximation. Carry
        // completed five-year intervals forward without replaying daily output
        // changes or creating an overdue review at the calibrated handoff.
        for c in &mut w.finance.opening.countries {
            let last = &mut c.values.activity.as_mut().unwrap().economic_profile.last_rebalanced_year;
            let elapsed = b.end.year() - *last;
            if elapsed >= 5 { *last += (elapsed / 5) * 5; }
        }
        if let Some(history) = &mut national_prices { history.close_bucket(w, b); }
        capture(w, b, i + 1, buckets.len())?;
        previous = b.end;
    }
    // Historical product paths are rebased to the live opening by the writer.
    // Preserve the calibrated price basis used to initialize the live economy.
    for (r, price) in w.finance.opening.products.iter_mut().zip(opening_product_prices) {
        r.asset.quantities.price_index = price;
    }
    handoff_at(w, &plan, contracts.as_ref().map(|c| (c.issue(), c.countries.as_slice())));
    if let Some(marks) = bond_marks { marks.bind_live(w)?; }
    if fast {
        w.derivatives = crate::derivative_opening::initialize_derivatives(&w.finance);
        // Publish a common opening observation for direct and cross rates.
        // The previous years still store only the GD bases.
        let opening = &mut w.finance.opening;
        let label = date_label(plan.target);
        for series in &mut opening.forex_history {
            let (base, quote) = series.pair.split_once('/').expect("configured currency pair");
            let value = crate::investor_market::currency_rate(&opening.waehrungen_staerke,base,quote);
            series.points.push((value,label.clone().into(),String::new().into()));
        }
    }
    crate::energy::initialize(w);
    if regional_trade { let date=crate::daily::today(w); crate::regional_supply::initialize(&mut w.finance, date); }
    if planning {let date=crate::daily::today(w);crate::demand_planning::initialize(&mut w.finance,date);}
    // The coarse opening becomes the public starting statement, not a past
    // quarterly disclosure. Real hourly publications begin during the burn-in.
    if w.daily.clock.as_ref().is_some_and(|c|c.step==0){crate::prices::initialize(w);if funded {crate::funded_companies::initialize(&mut w.finance);}if sales {crate::company_sales::initialize(&mut w.finance);}crate::property::initialize(w);crate::releases::initialize(w);crate::mergers::initialize(w);crate::resources::initialize(w);}
    if let Some(history) = national_prices {
        crate::prices::install_prehistory(w, plan.start, history.countries.into_iter().map(|c| c.months))?;
    }
    if matches!(w.config.economic_model_version.as_str(),"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1") && w.daily.clock.is_some(){let date=crate::daily::today(w);crate::financial_distress::initialize(&mut w.finance,date);}
    crate::sovereign::initialize(w);
    crate::bank_resolution::initialize(w);
    crate::fiscal_policy::initialize(w);
    let forecasts = fast.then(|| w.finance.opening.countries.iter()
        .map(|c| (c.values.expected_growth, c.values.expected_inflation)).collect::<Vec<_>>());
    crate::aggregate_activity::initialize(w)?;
    if let Some(forecasts) = forecasts {
        // Start the live forecast with the last historical estimate while
        // the live GDP reporting calendar starts its own measurements.
        for (country, (growth, inflation)) in w.finance.opening.countries.iter_mut().zip(forecasts) {
            let m = &mut country.values;
            m.expected_growth = growth;
            m.expected_inflation = inflation;
            if let Some(activity) = m.activity.as_mut().and_then(|a| a.aggregate_activity.as_mut()) {
                activity.growth_driver = growth;
                activity.inflation_driver = inflation;
            }
        }
        macro_history::project_global_levels(w, None);
        crate::macro_daily::project_yield_curve(w, false);
    }
    if let Some(contracts) = contracts {
        contracts.install(w, plan.target)?;
    }
    Ok(plan)
}
pub type AggregateValue = (String, String, String, SemanticType, f64);

#[path = "prehistory_contracts.rs"]
mod contract_history;

pub fn fast_contract_history(w: &GenesisWorld) -> Result<Vec<(Bucket, Vec<AggregateValue>)>, String> {
    contract_history::archive(w)
}

pub fn fast_live_date(w: &GenesisWorld) -> Option<NaiveDate> {
    (w.config.mode == crate::world_config::WorldMode::Established
        && w.generation.as_ref().is_some_and(|g| g.strategy == "aggregate_market_v1"))
        .then(|| NaiveDate::from_ymd_opt(1990 + w.config.prehistory_years, 1, 1)).flatten()
}

pub fn bucket_values(w: &GenesisWorld, resolution: &str) -> Vec<AggregateValue> {
    capture_values(w, resolution, false)
}

pub fn fast_bucket_values(w: &GenesisWorld, resolution: &str) -> Vec<AggregateValue> {
    capture_values(w, resolution, true)
}

#[path = "prehistory_market_path.rs"]
mod market_path;

fn capture_values(w: &GenesisWorld, resolution: &str, fast: bool) -> Vec<AggregateValue> {
    let mut out = vec![];
    let mut add = |table: &str, entity: &str, field: &str, semantic: SemanticType, value: f64| {
        if value.is_finite() {
            out.push((table.into(), entity.into(), field.into(), semantic, value));
        }
    };
    macro_rules! assets {
        ($kind:expr,$rows:expr,$key:ident) => {
            for r in $rows {
                add(
                    "asset_daily",
                    &format!("{}:{}", $kind, r.$key),
                    "price",
                    SemanticType::Price,
                    r.asset.kurs,
                );
            }
        };
    }
    assets!("Stock", &w.finance.market.companies, ticker);
    assets!("Commodity", &w.finance.opening.commodities, ticker);
    assets!("Crypto", &w.finance.market.cryptos, ticker);
    assets!("Fund", &w.finance.funds, ticker);
    assets!("Index", &w.finance.market.indices, ticker);
    if !fast {
        assets!("Derivative", &w.derivatives, ticker);
    }
    if resolution == "yearly" {
        for r in &w.finance.market.companies {
            for (field, value, kind) in [
                ("price", r.asset.kurs, SemanticType::Price),
                ("market_cap", r.asset.market_cap, SemanticType::Level),
                ("revenue", r.asset.revenue, SemanticType::Level),
                (
                    "free_cash_flow",
                    r.asset.free_cash_flow,
                    SemanticType::Level,
                ),
            ] {
                add("company_daily", &r.ticker, field, kind, value);
            }
        }
    }
    for c in &w.finance.opening.countries {
        let m = &c.values;
        for (field, value, rate) in [
            ("population", m.bevoelkerung, false),
            ("gdp", m.bip_abs, false),
            ("growth", m.bip_prozent, true),
            ("rate", m.zins, true),
            ("inflation", m.inflation, true),
            ("unemployment", m.arbeitslosigkeit, true),
            ("debt_to_gdp", m.debt_to_gdp, true),
            ("balance_sheet", m.balance_sheet, false),
        ] {
            add(
                "country_daily",
                &c.country,
                field,
                if rate {
                    SemanticType::Rate
                } else {
                    SemanticType::Level
                },
                value,
            );
        }
        if let Some(wf) = m.activity.as_ref().and_then(|a| a.workforce.as_ref()) {
            add(
                "country_workforce_monthly",
                &c.country,
                "population_growth_annualized",
                SemanticType::Rate,
                wf.population_growth_annualized,
            );
            for pool in ["aggregate"] {
                for (metric, value, level) in [
                    ("supply", wf.supply[pool], true),
                    ("demand", wf.demand[pool], true),
                    ("coverage", wf.coverage[pool], false),
                    ("shortage", wf.shortage[pool], false),
                ] {
                    add(
                        "country_workforce_monthly",
                        &c.country,
                        &format!("{pool}_{metric}"),
                        if level {
                            SemanticType::Level
                        } else {
                            SemanticType::Rate
                        },
                        value,
                    );
                }
            }
        }
    }
    for r in &w.finance.opening.commodities {
        let q = r.asset.quantities.as_ref();
        for (field, value, kind) in [
            ("price", r.asset.kurs, SemanticType::Price),
            ("produced", q.map_or(0.0, |q| q.supply), SemanticType::Level),
            ("demanded", q.map_or(0.0, |q| q.demand), SemanticType::Level),
            (
                "inventories",
                q.map_or(0.0, |q| q.inventories),
                SemanticType::Level,
            ),
        ] {
            add("product_daily", &r.ticker, field, kind, value);
        }
    }
    for r in &w.finance.opening.products {
        for (field, value, kind) in [
            ("price", r.asset.quantities.price_index, SemanticType::Price),
            ("produced", r.asset.supply, SemanticType::Level),
            ("demanded", r.asset.demand, SemanticType::Level),
            ("inventories", r.asset.inventories, SemanticType::Level),
        ] {
            add("product_daily", &r.code, field, kind, value);
        }
    }
    if fast {
        for key in ["global_gdp_growth", "global_unemployment", "global_cpi", "expected_global_growth", "expected_global_cpi", "expected_avg_policy_rate", "macro_surprise_index",
            "global_m2", "central_bank_balance_sheets", "rrp", "tga", "net_liquidity"]
            .into_iter().chain(crate::global_view::GOVERNMENT_YIELD_KEYS).chain([crate::global_view::YIELD_CURVE_KEY])
            .chain(crate::global_view::VOLATILITY_AND_REGIME_KEYS) {
            add("global_macro_daily", key, "value", crate::global_view::history_semantic(key), w.finance.opening.global_macro[key]);
        }
        if let Some(code) = crate::global_view::market_regime_code(&w.market_regime) {
            add("global_macro_daily", crate::global_view::MARKET_REGIME_KEY, "value", SemanticType::Level, code);
        }
        for (country, rate) in &w.finance.opening.waehrungen_staerke {
            add("forex_daily", &format!("{country}/GD"), "rate", SemanticType::Price, *rate);
        }
    } else {
        for h in &w.finance.opening.forex_history {
            let (base, quote) = h.pair.split_once('/').unwrap();
            let rate = crate::investor_market::currency_rate(&w.finance.opening.waehrungen_staerke,base,quote);
            add("forex_daily", &h.pair, "rate", SemanticType::Price, rate);
        }
    }
    out
}
