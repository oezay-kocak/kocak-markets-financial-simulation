//! Original simplified V1 marks and contract rolls, without player settlement.
use crate::{
    daily::date_label,
    daily_types::{DerivativeLive, append_price},
    finance_opening::FinanceOpening,
    python_numeric::sum,
    world_start::GenesisWorld,
};
use chrono::{Duration, NaiveDate, NaiveDateTime};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) struct MarkMarket<'a> {
    pub countries: &'a [crate::opening::CountryOpening],
    pub commodities: &'a [crate::goods_opening::ListedCommodity],
    pub products: &'a [crate::goods_opening::ListedProduct],
    pub companies: &'a [crate::companies::ListedCompany],
    pub indices: &'a [crate::market_opening::ListedIndex],
    pub bonds: &'a [crate::bond_opening::Bond],
    pub fx: &'a BTreeMap<String, f64>,
    pub global: &'a BTreeMap<String, f64>,
}

impl<'a> From<&'a FinanceOpening> for MarkMarket<'a> {
    fn from(f: &'a FinanceOpening) -> Self {
        Self { countries: &f.opening.countries, commodities: &f.opening.commodities,
            products: &f.opening.products, companies: &f.market.companies, indices: &f.market.indices,
            bonds: &f.bonds.bonds, fx: &f.opening.waehrungen_staerke, global: &f.opening.global_macro }
    }
}
fn goods(f: &MarkMarket, code: &str) -> (f64, f64, f64) {
    let coverage = |q: &crate::real_state::MarketQuantity| {
        let flow = q.demand.max(q.supply);
        if flow > 0.0 { (q.inventories / flow).clamp(0.0, 5.0) } else { 0.0 }
    };
    if let Some(r) = f.commodities.iter().find(|r| r.ticker == code) {
        (
            r.asset.kurs,
            r.asset.quantities.as_ref().map_or(0.0, |q| q.shortage),
            r.asset.quantities.as_ref().map_or(0.0, coverage),
        )
    } else if let Some(r) = f.products.iter().find(|r| r.code == code) {
        (r.asset.price_index, r.asset.shortage, coverage(&r.asset.quantities))
    } else {
        (100.0, 0.0, 0.0)
    }
}

fn normal_cdf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.2316419 * x.abs());
    let poly = t * (0.319381530 + t * (-0.356563782
        + t * (1.781477937 + t * (-1.821255978 + t * 1.330274429))));
    let tail = (-0.5 * x * x).exp() * poly / (2.0 * std::f64::consts::PI).sqrt();
    if x < 0.0 { tail } else { 1.0 - tail }
}

pub(crate) fn european_option(spot: f64, strike: f64, years: f64, rate: f64, vol: f64, call: bool) -> f64 {
    if years <= 0.0 {
        return if call { (spot - strike).max(0.0) } else { (strike - spot).max(0.0) };
    }
    let present_strike = strike * (-rate * years).exp();
    let width = vol * years.sqrt();
    let d1 = (spot / present_strike).ln() / width + 0.5 * width;
    let d2 = d1 - width;
    if call {
        (spot * normal_cdf(d1) - present_strike * normal_cdf(d2)).max(0.0)
    } else {
        (present_strike * normal_cdf(-d2) - spot * normal_cdf(-d1)).max(0.0)
    }
}

fn years_remaining(terms: &crate::derivative_opening::DerivativeTerms, at: NaiveDateTime, months: f64) -> f64 {
    terms.expires_at.as_deref().and_then(|s| s.get(..10))
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .map_or(months / 12.0, |d| ((d.succ_opt().unwrap().and_hms_opt(0, 0, 0).unwrap() - at)
            .num_minutes() as f64 / (365.0 * 1440.0)).max(0.0))
}

fn credit_hazard(probability: f64) -> f64 {
    -(-probability.clamp(0.0, 1.0 - 1e-12)).ln_1p()
}

fn protection_price(t: &crate::derivative_opening::DerivativeTerms, hazard: f64, years: f64, rate: f64) -> f64 {
    let loss = t.notional.unwrap_or(10_000_000.0) / t.contract_scale.unwrap_or(10_000.0)
        * (1.0 - t.recovery_rate.unwrap_or(0.4));
    let discount = rate + hazard;
    if discount.abs() < 1e-12 { loss * hazard * years }
    else { loss * hazard * -(-discount * years).exp_m1() / discount }
}
fn modeled(f: &MarkMarket, code: &str) -> f64 {
    if let Some(r) = f.commodities.iter().find(|r| r.ticker == code) {
        r.asset.kurs.max(0.0001)
    } else {
        f.products
            .iter()
            .find(|r| r.code == code)
            .map_or(100.0, |r| r.asset.price_index.max(1.0))
    }
}
pub(crate) fn spot(f: &MarkMarket, kind: &str, code: &str) -> (f64, f64) {
    if kind == "Index" {
        f.indices
            .iter()
            .find(|r| r.ticker == code)
            .map_or((100.0, 0.0), |r| (r.asset.kurs, r.asset.aenderung))
    } else {
        f.commodities
            .iter()
            .find(|r| r.ticker == code)
            .map_or((100.0, 0.0), |r| (r.asset.kurs, r.asset.aenderung))
    }
}
pub fn update(w: &mut GenesisWorld, date: NaiveDate) {
    update_inner(w,date,false);
}
pub fn hourly(w:&mut GenesisWorld,date:NaiveDate){update_inner(w,date,false);}
pub fn initial_marks(w:&mut GenesisWorld,date:NaiveDate){update_inner(w,date,true);}
fn update_inner(w:&mut GenesisWorld,date:NaiveDate,initial:bool){
    let market = MarkMarket::from(&w.finance);
    let at = crate::world_clock::now(w);
    mark_book(&market, &mut w.derivatives, &w.daily.retired_companies, date, at, initial);
}

pub(crate) fn mark_book(
    f: &MarkMarket<'_>, book: &mut [crate::derivative_opening::ListedDerivative],
    retired: &HashSet<String>, date: NaiveDate, at: NaiveDateTime, initial: bool,
) {
    let rate = sum(f.countries.iter().map(|c| c.values.zins))
        / f.countries.len().max(1) as f64;
    let label = date_label(date);
    let strength = |country: &str| crate::investor_market::currency_strength(f.fx,country);
    let country_rate = |country: &str| {
        f.countries
            .iter()
            .find(|c| c.country == country)
            .map_or(rate, |c| c.values.zins)
    };
    let hourly=crate::world_clock::active_fraction().is_some();
    let indices: HashMap<_, _> = f.indices.iter().map(|r| (r.ticker.as_str(), &r.asset)).collect();
    let companies: HashMap<_, _> = f.companies.iter().map(|r| (r.ticker.as_str(), &r.asset)).collect();
    let mut index_dividends = HashMap::new();
    let mut governments = HashMap::<&str, Vec<&crate::bond_opening::Bond>>::new();
    for bond in f.bonds.iter().filter(|b| b.issuer_type == "Government" && b.defaulted != Some(true)) {
        governments.entry(bond.region.as_str()).or_default().push(bond);
    }
    for row in book {
        let a = &mut row.asset;
        if hourly{let country=a.terms.underlying.as_deref().and_then(|k|indices.get(k).map(|i| i.land.as_str())).unwrap_or(&a.land);let f=if crate::countries::reference(country).is_some(){crate::world_clock::fraction(at,country)}else{crate::world_clock::global_fraction(at)};if f==0.0{continue;}crate::world_clock::set_fraction(f);}
        let t = &mut a.terms;
        let underlying = t.underlying.as_deref().unwrap_or("");
        let months = t.tenor_months.unwrap_or(1) as f64;
        let years = t.tenor_years.unwrap_or(1) as f64;
        let live = a.live.get_or_insert_with(DerivativeLive::default);
        let m = f.countries
            .iter()
            .find(|c| c.country == underlying)
            .map(|c| &c.values);
        let price = match a.instrument_type.as_str() {
            "Commodity Future" => {
                let (spot, shortage, inventories) = goods(f, underlying);
                let annual_carry = rate + 0.03 + 0.01 * inventories - 0.30 * shortage.clamp(0.0, 1.0);
                spot * (annual_carry * months / 12.0).exp()
            }
            "Credit Default Swap" => {
                let probability = m
                    .and_then(|m| m.credit.as_ref())
                    .map_or(0.02, |r| r.default_probability);
                let deficit = m.map_or(0.0, |m| m.fiscal_deficit.max(0.0) / m.bip_abs.max(1.0));
                let hazard = credit_hazard(probability);
                live.fiscal_deficit_ratio = Some(deficit);
                live.default_probability = Some(probability);
                t.recovery_rate = Some(t.recovery_rate.unwrap_or(0.4));
                live.spread = Some(hazard * (1.0 - t.recovery_rate.unwrap()));
                protection_price(t, hazard, years_remaining(t, at, months), country_rate(underlying))
            }
            "Corporate Credit Default Swap" => {
                let asset = companies.get(underlying).copied();
                let lgd = 1.0 - t.recovery_rate.unwrap_or(0.4);
                if live.credit_event == Some(true) || retired.contains(underlying)
                {
                    live.credit_event = Some(true);
                    live.default_probability = Some(1.0);
                    live.spread = None;
                    t.notional.unwrap_or(10_000_000.0) / t.contract_scale.unwrap_or(10_000.0) * lgd
                } else {
                    let probability = asset.map_or(0.02, |a| {
                        a.report
                            .as_ref()
                            .map_or_else(|| crate::ratings::default_probability(Some(&a.rating)), |r| r.default_probability)
                    });
                    let hazard = credit_hazard(probability);
                    live.default_probability = Some(probability);
                    live.spread = Some(hazard * lgd);
                    protection_price(t, hazard, years_remaining(t, at, months), country_rate(&a.land))
                }
            }
            "Option" => {
                let kind = t.underlying_type.as_deref().unwrap_or("");
                let (s, change) = spot(f, kind, underlying);
                let strike = t
                    .strike_price
                    .unwrap_or(s * t.strike_moneyness.unwrap_or(1.0));
                let vix = f.global.get("vix").copied().unwrap_or(18.0) / 100.0;
                let base = if kind == "Index" { 0.18 } else { 0.24 };
                let volatility = (base + vix * 0.45 + change.abs() / 100.0 * 5.0).clamp(0.08, 0.95);
                let intrinsic = if t.option_type.as_deref() == Some("CALL") {
                    (s - strike).max(0.0)
                } else {
                    (strike - s).max(0.0)
                };
                let years = years_remaining(t, at, months);
                let expected_dividends = if kind == "Index" {
                    *index_dividends.entry(underlying.to_owned()).or_insert_with(|| {
                        indices.get(underlying).map_or(0.0, |index| index.constituents.0.iter()
                            .map(|(ticker, weight)| weight * companies.get(ticker.as_str())
                                .map_or(0.0, |c| c.dividend_yield)).sum::<f64>())
                    })
                } else { 0.0 };
                let value = european_option(s * (-expected_dividends * years).exp(), strike, years,
                    country_rate(&a.land), volatility, t.option_type.as_deref() == Some("CALL"));
                live.intrinsic_value = Some(intrinsic);
                live.time_value = Some(value - intrinsic);
                value
            }
            "Yield Future" => {
                let tenor = t.tenor_years.unwrap_or(10) as f64;
                let policy = m.map_or(0.035, |m| m.zins);
                let inflation = m.map_or(0.01, |m| crate::stable_markets::inflation(&m));
                let growth = m.map_or(0.01, |m| crate::stable_markets::growth(&m));
                let debt = m.map_or(0.6, |m| m.debt_to_gdp);
                let mut bonds = governments.get(underlying).cloned().unwrap_or_default();
                bonds.sort_by(|a, b| {
                    (a.maturity_years - tenor)
                        .abs()
                        .total_cmp(&(b.maturity_years - tenor).abs())
                });
                let nearest = bonds.len().min(3);
                let bond_yield = if nearest > 0 {
                    sum(bonds[..nearest].iter().map(|b| b.yield_to_maturity)) / nearest as f64
                } else {
                    0.0
                };
                let curve = tenor / 30.0
                    * (inflation * 0.45 + (debt - 0.55).max(0.0) * 0.025 - growth * 0.20);
                let macro_yield =
                    policy * if tenor <= 2.0 { 0.72 } else { 0.45 } + inflation * 0.55 + curve;
                let yield_rate = if bond_yield != 0.0 {
                    macro_yield * 0.60 + bond_yield * 0.40
                } else {
                    macro_yield
                }
                .max(0.001);
                live.yield_rate = Some(yield_rate);
                live.bond_market_yield = Some(bond_yield);
                live.yield_curve_component = Some(curve);
                (100.0 - yield_rate * 100.0 * tenor.min(12.0) / 2.8).max(1.0)
            }
            "Freight Future" => {
                let (index, shortage, _) = goods(f, "FREIGHT");
                index * ((rate + 0.12 * shortage.clamp(0.0, 1.0)) * months / 12.0).exp()
            }
            "FX Forward" => {
                let base = t.base_currency.as_deref().unwrap_or("GD");
                let quote = t.quote_currency.as_deref().unwrap_or("GD");
                let s = strength(base) / strength(quote);
                let br = country_rate(base);
                let qr = country_rate(quote);
                let forward = s * (1.0 + qr * months / 12.0).max(0.0001)
                    / (1.0 + br * months / 12.0).max(0.0001);
                live.spot_rate = Some(s);
                live.forward_rate = Some(forward);
                live.rate_differential = Some(br - qr);
                live.price_unit =
                    Some("quote currency per 100 base units (synthetic rolling quote)".into());
                (100.0 * forward).max(0.0001)
            }
            "Inflation Swap" => {
                let current = m.map_or(0.01, |m| m.inflation);
                let expected = m.map_or(current, |m| m.expected_inflation);
                let global = f.global
                    .get("global_cpi")
                    .copied()
                    .unwrap_or(current);
                let expected = (current * 0.55 + expected * 0.30 + global * 0.15 + years * 0.0008)
                    .clamp(-0.03, 0.25);
                let fixed = t.fixed_rate.unwrap_or(expected);
                t.fixed_rate = Some(fixed);
                live.expected_inflation = Some(expected);
                (100.0 + (expected - fixed) * 100.0 * years.min(5.0) * 4.0).max(1.0)
            }
            "Commodity Spread Future" => {
                let (long, ls, _) = goods(f, t.long_leg.as_deref().unwrap_or(""));
                let (short, ss, _) = goods(f, t.short_leg.as_deref().unwrap_or(""));
                let spread = long / short.max(1.0) - 1.0;
                live.spread = Some(spread);
                live.spread_pressure = Some(ls - ss);
                (100.0 * (1.0 + spread + (ls - ss) * 0.18 + months * 0.001)).max(1.0)
            }
            "Input-Cost Spread" => {
                let code = t.output_code.as_deref().unwrap_or("");
                let output = f.products.iter().find(|r| r.code == code);
                let output_price = modeled(f, code);
                let data = crate::world_catalog::catalog();
                let mut inputs = data
                    .recipe_coefficients
                    .iter()
                    .find(|p| p.0 == code)
                    .map(|p| p.1.clone())
                    .unwrap_or_default();
                if inputs.is_empty() {
                    if let Some(r) = output {
                        inputs = r.asset.inputs.iter().map(|c| (c.clone(), 1.0)).collect();
                    }
                }
                let total = sum(inputs.iter().map(|p| p.1));
                let total = if total == 0.0 { 1.0 } else { total };
                let mut cost = 0.0;
                for (code, weight) in &inputs {
                    cost += modeled(f, code) * (weight / total);
                }
                if inputs.is_empty() {
                    cost = 100.0;
                }
                let margin = (output_price - cost) / output_price.max(1.0);
                let shortage = output.map_or(0.0, |r| r.asset.shortage);
                live.input_cost = Some(cost);
                live.margin_spread = Some(margin);
                (100.0 * (1.0 + margin - shortage * 0.12)).max(1.0)
            }
            _ => a.kurs,
        };
        let old = a.kurs;
        a.kurs = price.max(if a.instrument_type == "Option" { 1e-8 } else { 0.01 });
        a.aenderung = if !initial&&old > 0.0 {
            (a.kurs - old) / old * 100.0
        } else {
            0.0
        };
        if !initial {a.market_cap = a.open_interest;
        append_price(&mut a.historie, old, a.kurs, &label, 0.0, 1040);}
    }
}
pub fn roll(w: &mut GenesisWorld, date: NaiveDate) {
    let episodes:std::collections::HashMap<_,_>=w.finance.opening.countries.iter().filter(|c|crate::sovereign::state(&c.values).is_some()).map(|c|(c.country.clone(),crate::sovereign::episode(&c.values))).collect();
    for row in &mut w.derivatives {
        let a = &mut row.asset;
        let t = &mut a.terms;
        let Some(expiry) = t
            .expires_at
            .as_ref()
            .and_then(|s| NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d").ok())
        else {
            continue;
        };
        if date < expiry {
            continue;
        }
        if a.instrument_type == "Option" {
            let spot = spot(
                &MarkMarket::from(&w.finance),
                t.underlying_type.as_deref().unwrap_or(""),
                t.underlying.as_deref().unwrap_or(""),
            )
            .0;
            t.issue_date = Some(date.to_string());
            t.expires_at = Some(
                (date + Duration::days(t.tenor_months.unwrap_or(1).max(1) as i64 * 30)).to_string(),
            );
            t.strike_price = Some(spot * t.strike_moneyness.unwrap_or(1.0));
            t.underlying_at_issue = Some(spot);
        } else if crate::investor_types::cds(&a.instrument_type) {
            if t.underlying.as_ref().is_some_and(|ticker| w.daily.retired_companies.contains(ticker)) {
                continue;
            }
            if let Some(ep)=t.underlying.as_ref().and_then(|c|episodes.get(c)){t.sovereign_episode=Some(*ep);t.recovery_rate=Some(crate::sovereign::RECOVERY);}
            t.issue_date = Some(date.to_string());
            t.expires_at = Some(
                (date + Duration::days(t.tenor_months.unwrap_or(60).max(1) as i64 * 30))
                    .to_string(),
            );
            t.notional = Some(t.notional.unwrap_or(10000000.0));
            t.contract_scale = Some(t.contract_scale.unwrap_or(10000.0));
            t.contract_size = Some(t.notional.unwrap() / t.contract_scale.unwrap().max(1.0));
            t.recovery_rate = Some(t.recovery_rate.unwrap_or(0.4));
        }
    }
}

