//! Aggregate W22 sales: existing country/good pools, no orders or payment ledger.
use crate::{companies::Company, finance_opening::FinanceOpening, world_start::GenesisWorld};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Anchor {
    pub quantity: f64,
    pub weight: f64,
    pub price: f64,
    pub absorption: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Flow {
    pub days: u32,
    pub revenue: f64,
    pub variable: f64,
    pub fixed: f64,
    pub interest: f64,
}
impl Flow {
    pub fn profit(&self) -> f64 {
        self.revenue - self.variable - self.fixed - self.interest
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Statement {
    pub date: String,
    pub flow: Flow,
    pub annualization: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub energy_input_opening:Option<f64>,
    pub version: u32,
    pub reference_revenue: f64,
    pub reference_margin: f64,
    pub wage: f64,
    pub fx: f64,
    pub outputs: BTreeMap<String, Anchor>,
    pub inputs: BTreeMap<String, Anchor>,
    pub anchored: bool,
    pub observed_on: Option<String>,
    pub closed_on: Option<String>,
    pub today: Flow,
    pub pending: Flow,
    pub last: Option<Statement>,
}
fn quotes(f: &FinanceOpening) -> BTreeMap<String, f64> {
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
fn fx(f: &FinanceOpening, country: &str) -> f64 {
    crate::investor_market::currency_rate(&f.opening.waehrungen_staerke,"GD",country)
}
fn wage(m: &crate::opening::CountryMacro) -> f64 {
    m.activity
        .as_ref()
        .and_then(|a| a.households.as_ref())
        .map_or(1., |h| h.net_income)
        .max(1e-12)
}
pub fn initialize(f: &mut FinanceOpening) {
    for i in 0..f.market.companies.len() {
        initialize_one(f, i);
    }
}
pub fn initialize_one(f: &mut FinanceOpening, i: usize) {
    if f.market.companies[i].asset.branche == "Finanzen" {
        return;
    }
    let mut prices = quotes(f);
    let a = &f.market.companies[i].asset;
    if let Some(p)=crate::energy::quote(f,&a.land){prices.insert("ELC".into(),p);}
    let m = &f
        .opening
        .countries
        .iter()
        .find(|c| c.country == a.land)
        .unwrap()
        .values;
    let focus = m
        .activity
        .as_ref()
        .unwrap()
        .economic_profile
        .sector_focus
        .0
        .iter()
        .find(|(c, _)| *c == a.branche)
        .map_or(1., |(_, v)| *v);
    let strength =
        (1.05 - crate::ratings::default_probability(Some(&m.rating)) * 0.75).clamp(0.72, 1.08);
    // Anchor every allowed output at one unit of product share, so an existing
    // product-mix rebalance needs no moving revenue/price anchor.
    let allowed = crate::companies::catalog().sector_outputs.get(&a.branche);
    let outputs: BTreeMap<_, _> = allowed
        .into_iter()
        .flatten()
        .filter_map(|code| {
            let price = *prices.get(code)?;
            let quantity = a.production.production_capacity
                * focus
                * strength
                * f.opening
                    .regional_trade
                    .as_ref()?
                    .supply_units
                    .get(code)
                    .copied()
                    .unwrap_or(1.)
                * if crate::demand_planning::enabled(f) {crate::start_calibration::NORMAL_UTILIZATION}else{1.};
            (quantity > 0.).then_some((
                code.clone(),
                Anchor {
                    quantity,
                    weight: 1.,
                    price,
                    absorption: if crate::demand_planning::enabled(f) {crate::start_calibration::NORMAL_CLEARANCE}else{1.},
                },
            ))
        })
        .collect();
    let mut potential=crate::regional_supply::company_potential(f,i,&f.opening.regional_trade.as_ref().unwrap().supply_units);
    if f.opening.energy.is_some(){potential.remove("ELC");}
    let needs=crate::regional_supply::effective_needs_at(f,&potential,&a.branche,&a.land);
    let total = needs.values().sum::<f64>().max(1e-12);
    let inputs = needs
        .into_iter()
        .filter(|(c, q)| *q > 0. && prices.contains_key(c))
        .map(|(c, q)| {
            let price = prices[&c];
            (
                c,
                Anchor {
                    quantity: q,
                    weight: q / total,
                    price,
                    absorption: 1.,
                },
            )
        })
        .collect();
    let m = &f
        .opening
        .countries
        .iter()
        .find(|c| c.country == a.land)
        .unwrap()
        .values;
    let state = State {
        energy_input_opening:if f.opening.energy.is_some()&&crate::companies::catalog().sector_outputs.get(&a.branche).is_some_and(|v|v.iter().any(|g|g=="ELC")){Some(crate::energy::input_index(f,&a.land))}else{None},
        version: 1,
        reference_revenue: a.revenue.max(1.),
        reference_margin: a.fcf_margin.clamp(-0.08, 0.35),
        wage: wage(m),
        fx: fx(f, &a.land),
        outputs,
        inputs,
        anchored: false,
        observed_on: None,
        closed_on: None,
        today: Flow::default(),
        pending: Flow::default(),
        last: None,
    };
    f.market.companies[i].asset.sales = Some(state);
}
/// Uniform allocation within an existing national pool. Imports belong to the
/// supplying country's producers and never create a second domestic sale.
pub fn sell_through(production: f64, demand: f64, exports: f64) -> f64 {
    if production <= 0. {
        0.
    } else {
        ((production.min(demand.max(0.)) + exports.max(0.)) / production).clamp(0., 1.)
    }
}
pub fn costs(
    reference: f64,
    margin: f64,
    production: f64,
    wage: f64,
    input: f64,
    efficiency: f64,
) -> (f64, f64) {
    let cost = reference * (1. - margin);
    let variable = (cost * 0.8 * production * (wage + input) * 0.5
        - reference * production * efficiency)
        .max(0.);
    (cost * 0.2 * wage, variable)
}
pub fn observe(w: &mut GenesisWorld, date: NaiveDate) {
    if !w
        .finance
        .market
        .companies
        .iter()
        .any(|c| c.asset.sales.is_some())
    {
        return;
    }
    let prices = quotes(&w.finance);
    let country: HashMap<_, _> = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| {
            let a = c.values.activity.as_ref().unwrap();
            let ratios: BTreeMap<_, _> = a
                .regional_supply
                .iter()
                .map(|(g, s)| {
                    (
                        g.clone(),
                        sell_through(
                            *s,
                            a.regional_demand.get(g).copied().unwrap_or(0.),
                            a.exports.get(g).copied().unwrap_or(0.),
                        ),
                    )
                })
                .collect();
            (
                c.country.clone(),
                (
                    ratios,
                    wage(&c.values),
                    fx(&w.finance, &c.country),
                    &c.values,
                ),
            )
        })
        .collect();
    let years_days = if date.with_ordinal(366).is_some() {
        366.
    } else {
        365.
    };
    let day = date.to_string();
    let planned_world = w.finance.opening.demand_planning.is_some();
    let rental:HashMap<_,_>=w.finance.market.companies.iter().filter_map(|r|crate::property::rental_income(&w.finance,&r.asset).map(|v|(r.ticker.clone(),v))).collect();
    let business:HashMap<_,_>=w.finance.opening.property.as_ref().map_or_else(HashMap::new,|s|s.countries.iter().map(|c|(c.country.clone(),c.business_scale)).collect());
    let occupied:HashMap<_,_>=w.finance.opening.countries.iter().filter_map(|c|crate::property::utilization(&w.finance,&c.country).map(|v|(c.country.clone(),v))).collect();
    let energy_prices:HashMap<_,_>=w.finance.opening.countries.iter().filter_map(|c|crate::energy::quote(&w.finance,&c.country).map(|p|(c.country.clone(),(p,crate::energy::input_index(&w.finance,&c.country))))).collect();
    for row in &mut w.finance.market.companies {
        let a = &mut row.asset;
        let efficiency = crate::funded_companies::efficiency(a);
        let Some(s) = a.sales.as_mut() else { continue };
        if s.observed_on.as_deref() == Some(&day) {
            continue;
        }
        let Some(r) = a.activity.as_ref().and_then(|a| a.realised.as_ref()) else {
            continue;
        };
        let (ratios, wage_now, fx_now, m) = &country[&a.land];
        if !s.anchored {
            // The opening pools are a synthetic capacity statement. Use the
            // first *actual* production/trade phase as the monetary reference;
            // its input coverage and cleared quantities can differ strongly.
            // Freeze this scale once. Zero output/zero demand never earns cash.
            if !planned_world {
            for (code, anchor) in &mut s.outputs {
                if let (Some(actual), Some(potential)) =
                    (r.outputs.get(code), r.potential.get(code))
                {
                    if *actual > 0. && *potential > 0. {
                        // Choosing to idle a plant must not turn a tiny first
                        // batch into its full annual monetary capacity anchor.
                        anchor.quantity *= if planned_world {
                            r.coverage
                        } else {
                            actual / potential
                        };
                    }
                }
                let sold = ratios.get(code).copied().unwrap_or(0.);
                anchor.absorption = if sold > 0. { sold } else { 1. };
                anchor.price = prices[code];
            }
            for (code, anchor) in &mut s.inputs {
                anchor.price = prices[code];
            }
            s.wage = *wage_now;
            s.fx = *fx_now;
            }
            s.anchored = true;
        }
        let fx_ratio = fx_now / s.fx;
        let mut revenue = 0.;
        let mut production = 0.;
        for (code, quantity) in &r.outputs {
            if let Some(anchor) = s.outputs.get(code) {
                let units = quantity / anchor.quantity;
                production += anchor.weight * units * if code=="REAL" {occupied.get(&a.land).copied().unwrap_or(1.)}else{1.};
                if !(code=="REAL" && rental.contains_key(&row.ticker)) {
                revenue += anchor.weight * units * ratios.get(code).copied().unwrap_or(0.)
                    / anchor.absorption
                    * if code=="ELC" {energy_prices.get(&a.land).map_or(prices[code],|v|v.0)}else{prices[code]}
                    / anchor.price
                    * fx_ratio;}
            }
        }
        let input_total = s.inputs.values().map(|a| a.weight).sum::<f64>();
        let input = if input_total > 0. {
            s.inputs
                .iter()
                .map(|(code, b)| b.weight * if code=="ELC"{energy_prices.get(&a.land).map_or(prices[code],|v|v.0)}else{prices[code]} / b.price)
                .sum::<f64>()
                / input_total
                * fx_ratio
        } else {
            1.
        };
        let hedge = a
            .hedge
            .as_ref()
            .map_or(0., |h| h.hedge_profile.input_cost)
            .clamp(0., 1.);
        let input=if let Some(anchor)=s.energy_input_opening{
            let portion=s.outputs.get("ELC").map_or(0.,|b|b.weight*r.outputs.get("ELC").copied().unwrap_or(0.)/b.quantity)/production.max(1e-12);
            input*(1.-portion.clamp(0.,1.))+portion.clamp(0.,1.)*energy_prices.get(&a.land).map_or(anchor,|v|v.1)/anchor
        }else{input};
        let input = 1. + (input - 1.) * (1. - hedge);
        let reference = s.reference_revenue / years_days;
        let (mut fixed, variable) = costs(
            reference,
            s.reference_margin,
            production,
            wage_now / s.wage,
            input,
            efficiency,
        );
        if let Some(scale)=business.get(&a.land){fixed*=1.-crate::property::RENT_COST_SHARE+crate::property::RENT_COST_SHARE*scale;}
        let rental_daily=rental.get(&row.ticker).map_or(0.,|v|v*12./years_days*r.outputs.get("REAL").copied().unwrap_or(0.)/r.potential.get("REAL").copied().unwrap_or(1.).max(1e-12));
        let interest = a.debt * crate::banking::funding_rate(m, &a.rating) / years_days;
        let daily = Flow {
            days: 1,
            revenue: reference * revenue+rental_daily,
            variable:variable*crate::fiscal_policy::variable_factor(m,&a.branche),
            fixed,
            interest,
        };
        s.today = daily;
        s.observed_on = Some(day.clone());
    }
}
/// Only elapsed minutes enter the issuer's local reporting quarter. No future
/// intraday price is read; this divides an already known aggregate daily plan.
pub fn accrue(w: &mut GenesisWorld, minutes: u32) {
    let Some(public) = &mut w.daily.releases else {
        return;
    };
    let part = minutes as f64 / 1440.;
    for row in &w.finance.market.companies {
        let Some(s) = &row.asset.sales else { continue };
        if let Some(p) = public.companies.get_mut(&row.ticker) {
            p.flow.revenue += s.today.revenue * part;
            p.flow.profit += s.today.profit() * part;
            p.flow.cash_flow += s.today.profit() * part;
            p.flow.sales_minutes += minutes;
        }
    }
}
pub fn close_day(w: &mut GenesisWorld, date: NaiveDate) {
    let day = date.to_string();
    for row in &mut w.finance.market.companies {
        let Some(s) = &mut row.asset.sales else {
            continue;
        };
        if s.observed_on.as_deref() != Some(&day) || s.closed_on.as_deref() == Some(&day) {
            continue;
        }
        s.pending.days += 1;
        s.pending.revenue += s.today.revenue;
        s.pending.variable += s.today.variable;
        s.pending.fixed += s.today.fixed;
        s.pending.interest += s.today.interest;
        s.closed_on = Some(day.clone());
    }
}
pub fn take(a: &mut Company, date: NaiveDate) -> Option<Statement> {
    let s = a.sales.as_mut()?;
    let flow = std::mem::take(&mut s.pending);
    let annualization = if flow.days > 0 {
        (if date.with_ordinal(366).is_some() {
            366.
        } else {
            365.
        }) / flow.days as f64
    } else {
        0.
    };
    let statement = Statement {
        date: date.to_string(),
        flow,
        annualization,
    };
    s.last = Some(statement.clone());
    Some(statement)
}
pub fn factor(a: &Company) -> f64 {
    a.sales
        .as_ref()
        .and_then(|s| s.last.as_ref())
        .map_or(12., |s| s.annualization)
}
/// Consume only completed daily observations, before today's production. The
/// existing financing path receives the net cash once; W12 debits only spending.
pub fn settle_month(a: &mut Company, m: &crate::opening::CountryMacro, date: NaiveDate) -> bool {
    if a.sales.is_none() {
        return false;
    }
    if a.sales
        .as_ref()
        .unwrap()
        .last
        .as_ref()
        .is_some_and(|s| s.date.get(..7) == date.to_string().get(..7))
    {
        return true;
    }
    let previous_margin = crate::funded_companies::profit_margin(a);
    a.previous_revenue = a.revenue;
    a.previous_revenue_growth = a.revenue_growth;
    a.previous_free_cash_flow = a.free_cash_flow;
    a.previous_fcf_margin = a.fcf_margin;
    a.previous_dividend_yield = a.dividend_yield;
    a.previous_eps = a.eps;
    let statement = take(a, date).unwrap();
    let scale = statement.annualization;
    a.revenue = statement.flow.revenue * scale;
    a.revenue_growth = if a.previous_revenue > 0. {
        a.revenue / a.previous_revenue - 1.
    } else {
        0.
    };
    let base = statement.flow.profit();
    a.cash_reserves += base;
    let interest=statement.flow.interest*scale;
    // Diagnose after deficit financing below, before discretionary spending.
    let mut capital = a.report.as_ref().and_then(|r| r.capital_return);
    if a.cash_reserves < 0. {
        if crate::financial_distress::state(a).is_some(){
            let wanted=-a.cash_reserves;
            let climate=m.activity.as_ref().and_then(|a|a.banking.as_ref()).map_or(1.,|s|s.climate);
            crate::financial_distress::finance(a,date,climate,wanted,1./1.15);
            if a.cash_reserves<0.{a.funded.as_mut().unwrap().distress.as_mut().unwrap().unfunded=-a.cash_reserves;}
        }else{a.debt += -a.cash_reserves * 1.15;}
        a.cash_reserves = a.cash_reserves.max(0.);
    }
    if statement.flow.days>=28 || crate::financial_distress::state(a).is_some_and(|s|s.unfunded>0.){
        crate::financial_distress::company_month(a,date,base*scale,interest);
    }
    if a.cash_reserves>=0. && !crate::financial_distress::restricted(a) {
        let target = (a.revenue * 0.08).max(a.market_cap.max(1.) * 0.05);
        let returned = (a.cash_reserves - target - a.funded.as_ref().map_or(0.,|s|s.reserved_acquisition)).max(0.) * 0.08;
        a.debt -= (a.debt * 0.015).min(returned * 0.50);
        a.cash_reserves -= returned;
        capital = Some(returned);
    }
    a.debt = a.debt.max(0.);
    a.debt_to_market_cap = a.debt / a.market_cap.max(1.);
    let funding = crate::banking::funding_rate(m, &a.rating);
    if crate::financial_distress::restricted(a){a.dividend_yield=0.;capital=Some(0.);}
    crate::funded_companies::settle_with_policy(
        a,
        date,
        crate::funded_companies::price_factor(m),
        funding,
        a.revenue,
        base,
        base,
        crate::fiscal_policy::education_factor(m),
    );
    let r = a.funded.as_mut().unwrap().last.as_mut().unwrap();
    r.previous_profit_margin = previous_margin;
    let profit = r.profit;
    let cash_flow = r.cash_flow;
    a.free_cash_flow = cash_flow * scale;
    a.eps = profit * scale / a.aktien_anzahl.max(1.);
    a.fcf_margin = a.free_cash_flow / a.revenue.max(1.);
    let profile = crate::companies::catalog()
        .profiles
        .get(&a.branche)
        .copied()
        .unwrap_or(crate::companies::catalog().default_profile);
    a.dividend_yield = if profit > 0. && !crate::financial_distress::restricted(a) {
        (profile.dividend_yield + (profit * scale / a.revenue.max(1.)) * 0.08
            - a.revenue_growth.max(0.) * 0.08)
            .clamp(0., 0.08)
    } else {
        0.
    };
    let interest = statement.flow.interest * scale;
    let old = a.report.take();
    a.report = Some(crate::daily_types::CompanyReport {
        bank_report: None,
        capital_return: capital,
        funding_rate: funding,
        interest_expense: interest,
        interest_coverage: (profit * scale + interest) / interest.max(1.),
        hedge_benefit: a.hedge.as_ref().map_or(0., |h| h.hedge_profile.input_cost),
        credit_score: 0.,
        credit_rating_target: String::new(),
        default_probability: 0.,
        distress_episodes: old.as_ref().and_then(|r| r.distress_episodes),
        rating_upgrades: old.as_ref().and_then(|r| r.rating_upgrades),
        rating_downgrades: old.and_then(|r| r.rating_downgrades),
    });
    crate::company_daily::finish_result(a, profit * scale, true);
    true
}
pub fn validate(w: &GenesisWorld) -> Result<(), String> {
    let goods = quotes(&w.finance);
    let required = w.daily.clock.is_some()
        && w.finance.opening.regional_trade.is_some()
        && matches!(
            w.config.economic_model_version.as_str(),
            "aggregate-sales-v1" | "demand-led-v1" | "balanced-production-v1" | "matched-trade-v1" | "aggregate-property-v1" | "cash-mergers-v1" | "resource-reserves-v1" | "aggregate-energy-v1" | "financial-distress-v1" | "sovereign-restructuring-v1" | "bank-resolution-v1" | "aggregate-fiscal-policy-v1" | "coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1"
        );
    for c in &w.finance.market.companies {
        let a = &c.asset;
        let Some(s) = &a.sales else {
            if required && a.branche != "Finanzen" {
                return Err("Firmenabsatzmodell fehlt".into());
            }
            continue;
        };
        let nonnegative = |v: f64| v.is_finite() && v >= 0.;
        let flow = |f: &Flow| {
            [f.revenue, f.fixed, f.variable, f.interest]
                .into_iter()
                .all(nonnegative)
                && (f.days > 0
                    || [f.revenue, f.fixed, f.variable, f.interest]
                        .into_iter()
                        .all(|v| v == 0.))
        };
        let anchors = |m: &BTreeMap<String, Anchor>| {
            m.iter().all(|(code, a)| {
                goods.contains_key(code)
                    && a.quantity.is_finite()
                    && a.quantity > 0.
                    && a.weight.is_finite()
                    && a.weight >= 0.
                    && a.price.is_finite()
                    && a.price > 0.
                    && a.absorption.is_finite()
                    && a.absorption > 0.
                    && a.absorption <= 1.
            })
        };
        let as_of = crate::daily::today(w);
        if s.energy_input_opening.is_some_and(|v|!v.is_finite()||v<=0.) || s.version != 1
            || a.branche == "Finanzen"
            || ![s.reference_revenue, s.wage, s.fx]
                .into_iter()
                .all(|v| v.is_finite() && v > 0.)
            || !s.reference_margin.is_finite()
            || !(-0.08..=0.35).contains(&s.reference_margin)
            || !anchors(&s.outputs)
            || !anchors(&s.inputs)
            || !flow(&s.pending)
            || !flow(&s.today)
            || s.today.days > 1
            || s.pending.days > 32
            || s.anchored != s.observed_on.is_some()
            || s.today.days != if s.anchored { 1 } else { 0 }
            || s.observed_on.as_ref().is_some_and(|d| {
                NaiveDate::parse_from_str(d, "%Y-%m-%d").map_or(true, |d| d > as_of)
            })
            || s.closed_on.as_ref().is_some_and(|d| {
                NaiveDate::parse_from_str(d, "%Y-%m-%d").map_or(true, |d| d > as_of)
                    || s.observed_on.as_ref().is_none_or(|o| d > o)
            })
            || s.last.as_ref().is_some_and(|l| {
                !flow(&l.flow)
                    || !nonnegative(l.annualization)
                    || NaiveDate::parse_from_str(&l.date, "%Y-%m-%d").is_err()
            })
        {
            return Err("Ungültige Absatz-/Ergebnisrechnung".into());
        }
    }
    Ok(())
}
