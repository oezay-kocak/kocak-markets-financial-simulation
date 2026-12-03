//! W12: one bounded, self-funded capital/research decision per model month.
use crate::{companies::Company, finance_opening::FinanceOpening};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const WEAR: f64 = 0.0025;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub distress:Option<crate::financial_distress::State>,
    pub resource_access:f64,
    #[serde(default)]
    pub reserved_acquisition:f64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub merger:Option<crate::mergers::Bridge>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub property:Option<crate::property::Construction>,
    pub version: u32,
    pub real_unit_cost: f64,
    pub innovation: f64,
    pub demand_average: f64,
    pub supply_average: f64,
    pub observed_on: Option<String>,
    pub last: Option<Month>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Month {
    #[serde(default="neutral_education")]
    pub education_factor:f64,
    #[serde(default)]
    pub reserved_acquisition:f64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub property:Option<crate::property::BuildFlow>,
    pub date: String,
    pub revenue: f64,
    pub cash_base: f64,
    pub cash_after: f64,
    pub reserved_dividends: f64,
    pub budget: f64,
    pub maintenance: f64,
    pub expansion: f64,
    pub research: f64,
    pub base_profit: f64,
    pub base_cash_flow: f64,
    pub profit: f64,
    pub cash_flow: f64,
    pub capacity_before: f64,
    pub capacity_after: f64,
    pub unit_cost: f64,
    pub innovation_used: f64,
    pub innovation_after: f64,
    pub previous_profit_margin: f64,
}
impl Month {
    pub fn investment(&self) -> f64 {
        self.maintenance + self.expansion
    }
}
pub fn price_factor(m: &crate::opening::CountryMacro) -> f64 {
    m.activity
        .as_ref()
        .and_then(|a| a.households.as_ref())
        .map_or(1., |h| h.price_factor)
}
pub fn initialize_company(a: &mut Company, price: f64) {
    a.funded = Some(State {
        distress:None, property:None, reserved_acquisition:0.,merger:None, resource_access:1.,
        version: 1,
        real_unit_cost: a.revenue.max(1.) / a.production.production_capacity.max(1e-12) / price,
        innovation: 0.,
        demand_average: 1.,
        supply_average: 1.,
        observed_on: None,
        last: None,
    });
}
pub fn initialize(f: &mut FinanceOpening) {
    f.opening.funded_companies = Some(1);
    for c in &mut f.market.companies {
        let m = &f
            .opening
            .countries
            .iter()
            .find(|m| m.country == c.asset.land)
            .unwrap()
            .values;
        initialize_company(&mut c.asset, price_factor(m));
    }
}
pub fn observe(f: &mut FinanceOpening, date: NaiveDate, potential: &BTreeMap<String, f64>) {
    if f.opening.funded_companies.is_none() {
        return;
    }
    let ratios: BTreeMap<_, _> = potential
        .iter()
        .map(|(code, p)| {
            let demand = crate::demand_planning::planned_demand(f, code);
            (code.as_str(), (demand / p.max(1e-12)).clamp(0., 1.2))
        })
        .collect();
    let day = date.to_string();
    let leases:std::collections::HashMap<_,_>=f.opening.property.as_ref().map_or_else(std::collections::HashMap::new,|s|s.countries.iter().map(|c|(c.country.clone(),c.markets.iter().map(|m|m.occupied).sum::<f64>()/c.markets.iter().map(|m|m.stock).sum::<f64>())).collect());
    for c in &mut f.market.companies {
        let a = &mut c.asset;
        let Some(s) = &mut a.funded else { continue };
        if s.observed_on.as_ref() == Some(&day) {
            continue;
        }
        let mut load = 0.;
        let mut total = 0.;
        for (code, w) in &a.production.output_mix.0 {
            load += w * if code=="REAL" {leases.get(&a.land).copied().unwrap_or_else(||ratios.get(code.as_str()).copied().unwrap_or(0.))}else{ratios.get(code.as_str()).copied().unwrap_or(0.)};
            total += w;
        }
        let load = if total > 0. {
            (load / total).clamp(0., 1.2)
        } else {
            0.
        };
        let supply = a
            .activity
            .as_ref()
            .and_then(|a| a.realised.as_ref())
            .map_or(1., |r| r.coverage);
        if s.observed_on.is_none() {
            s.demand_average = load;
            s.supply_average = supply;
        } else {
            s.demand_average += (load - s.demand_average) / 30.;
            s.supply_average += (supply - s.supply_average) / 30.;
        }
        s.observed_on = Some(day.clone());
    }
}
pub fn efficiency(a: &Company) -> f64 {
    a.funded.as_ref().map_or(0., |s| 0.02 * s.innovation)
}
pub fn earnings(a: &Company) -> f64 {
    a.funded
        .as_ref()
        .and_then(|s| s.last.as_ref())
        .map_or(a.free_cash_flow, |r| r.profit * crate::company_sales::factor(a))
}
pub fn previous_profit_margin(a: &Company) -> f64 {
    a.funded
        .as_ref()
        .and_then(|s| s.last.as_ref())
        .map_or(a.previous_fcf_margin, |r| r.previous_profit_margin)
}
pub fn profit_margin(a: &Company) -> f64 {
    if a.funded.is_some() {
        earnings(a) / a.revenue.max(1.)
    } else {
        a.fcf_margin
    }
}

/// The baseline cash balance already includes the existing financing and
/// capital-return path. This function debits only the new W12 spending once.
fn neutral_education()->f64{1.}
pub fn settle(a:&mut Company,date:NaiveDate,price:f64,funding:f64,revenue:f64,base_profit:f64,base_cash_flow:f64)->bool {
    settle_with_policy(a,date,price,funding,revenue,base_profit,base_cash_flow,1.)
}
pub fn settle_with_policy(
    a: &mut Company,
    date: NaiveDate,
    price: f64,
    funding: f64,
    revenue: f64,
    base_profit: f64,
    base_cash_flow: f64,
    education_factor:f64,
) -> bool {
    let restricted=crate::financial_distress::restricted(a);
    let share=crate::property::real_share(a);
    let annualization=crate::company_sales::factor(a);
    let Some(s) = &mut a.funded else { return false };
    if s.last
        .as_ref()
        .is_some_and(|r| r.date[..7] == date.to_string()[..7])
    {
        return false;
    }
    let k = a.production.production_capacity;
    let cash = a.cash_reserves.max(0.);
    let reserved_dividends = (a.market_cap.max(0.) * a.dividend_yield.max(0.) / 12.).min(cash);
    let budget = (cash - revenue * 0.08 - reserved_dividends - s.reserved_acquisition)
        .max(0.)
        .min(revenue * 0.02);
    let unit = s.real_unit_cost * price;
    let maintenance = budget.min(k * unit * WEAR);
    let research = if base_profit > 0. && !restricted {
        (budget - maintenance).max(0.).min(revenue * 0.01 / 12.)
    } else {
        0.
    };
    let growth = if base_profit > 0. && !restricted {
        // W53: respond to desired demand above full installed capacity.
        // Existing cash, input, resource and funding constraints still apply.
        let base = (0.04 * (s.demand_average - 0.85)).max(0.);
        let shortage = if a.branche == "Finanzen" { 0. } else { (s.demand_average - 1.).max(0.) / 6. };
        let limit = if a.branche == "Finanzen" { 0.01 } else { 0.02 };
        (base + shortage).min(limit) * s.supply_average * s.resource_access
            / (1. + 10. * funding.max(0.))
    } else {
        0.
    };
    let expansion = (budget - maintenance - research)
        .max(0.)
        .min(k * unit * growth);
    let property=s.property.as_mut().map(|p|crate::property::settle_build(p,k,share,maintenance,expansion,unit));
    let normal_capacity=k*(1.-WEAR)+(maintenance+expansion)/unit;
    let capacity_after = normal_capacity+property.as_ref().map_or(0.,|p|p.completed-p.deferred);
    if let Some(p)=&property {for (g,q) in &mut a.production.output_mix.0 {
        *q=if g=="REAL" {p.rental_after/capacity_after.max(1e-12)} else {*q*normal_capacity/capacity_after.max(1e-12)};
    }}
    let intensity = (12. * research / (revenue * 0.01).max(1e-12)).clamp(0., 1.);
    let innovation_after = (s.innovation + 0.02 * intensity * education_factor * (1. - s.innovation)).clamp(0., 1.);
    let result = Month {
        education_factor,
        reserved_acquisition:s.reserved_acquisition,
        property,
        date: date.to_string(),
        revenue,
        cash_base: cash,
        cash_after: cash - maintenance - expansion - research,
        reserved_dividends,
        budget,
        maintenance,
        expansion,
        research,
        base_profit,
        base_cash_flow,
        profit: base_profit - research,
        cash_flow: base_cash_flow - maintenance - expansion - research,
        capacity_before: k,
        capacity_after,
        unit_cost: unit,
        innovation_used: s.innovation,
        innovation_after,
        previous_profit_margin: s.last.as_ref().map_or(a.previous_fcf_margin, |r| {
            annualization * r.profit / r.revenue.max(1.)
        }),
    };
    a.cash_reserves = result.cash_after;
    a.production.production_capacity = capacity_after;
    s.innovation = innovation_after;
    s.last = Some(result);
    s.merger=None;
    true
}

/// Existing W07 books retain their funding/earnings rules. Research is a bank
/// operating expense; capex is not a second loss or a new loan/deposit flow.
pub(crate) fn settle_banks(f: &mut FinanceOpening, date: NaiveDate) {
    if f.opening.funded_companies.is_none() {
        return;
    }
    let positions: std::collections::HashMap<_, _> = f
        .market
        .companies
        .iter()
        .enumerate()
        .map(|(i, c)| (c.ticker.clone(), i))
        .collect();
    for c in &mut f.opening.countries {
        let price = price_factor(&c.values);
        let policy = c.values.zins;
        let education=crate::fiscal_policy::education_factor(&c.values);
        let s = c
            .values
            .activity
            .as_mut().map(|a|a.make_mut())
            .unwrap()
            .banking
            .as_mut()
            .unwrap();
        let climate = s.climate;
        for b in &mut s.banks {
            let Some(&i) = positions.get(&b.ticker) else {
                continue;
            };
            let a = &mut f.market.companies[i].asset;
            crate::financial_distress::bank_month(a,date,b.equity,b.loans());
            if crate::financial_distress::restricted(a){a.dividend_yield=0.;}
            let rate = (policy
                + crate::ratings::rating_spread(Some(&a.rating))
                + 0.010
                + 0.020 * (1. - climate))
                .max(0.);
            if settle_with_policy(
                a,
                date,
                price,
                rate,
                b.interest_income * 12.,
                b.profit,
                b.interest_income - b.interest_expense - b.operating_costs,
                education,
            ) {
                let research = a.funded.as_ref().unwrap().last.as_ref().unwrap().research;
                b.operating_costs += research;
                b.profit -= research;
                b.equity -= research;
            }
        }
        s.climate = crate::banking::climate(s);
    }
}

pub fn validate(w: &crate::world_start::GenesisWorld) -> Result<(), String> {
    let f = &w.finance;
    let required = w.config.country_catalog_version == 1
        && matches!(w.config.economic_model_version.as_str(),"funded-companies-v1"|"aggregate-sales-v1"|"demand-led-v1" | "balanced-production-v1" | "matched-trade-v1" | "aggregate-property-v1" | "cash-mergers-v1" | "resource-reserves-v1" | "aggregate-energy-v1" | "financial-distress-v1" | "sovereign-restructuring-v1" | "bank-resolution-v1" | "aggregate-fiscal-policy-v1" | "coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1");
    let bad = || "Ungültiges finanziertes Unternehmensmodell.".to_string();
    if f.opening.funded_companies.is_none() {
        return if required || f.market.companies.iter().any(|c| c.asset.funded.is_some()) {
            Err(bad())
        } else {
            Ok(())
        };
    }
    if f.opening.funded_companies != Some(1) {
        return Err(bad());
    }
    let finite = |x: f64| x.is_finite();
    let positive = |x: f64| finite(x) && x >= 0.;
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.);
    let day = crate::daily::today(w);
    for c in &f.market.companies {
        let a = &c.asset;
        let s = a.funded.as_ref().ok_or_else(bad)?;
        if !s.resource_access.is_finite() || !(0.0..=1.).contains(&s.resource_access) || s.version != 1
            || !finite(s.real_unit_cost)
            || s.real_unit_cost <= 0.
            || !finite(s.innovation)
            || !(0.0..=1.).contains(&s.innovation)
            || !finite(s.demand_average)
            || !(0.0..=1.2).contains(&s.demand_average)
            || !finite(s.supply_average)
            || !(0.0..=1.).contains(&s.supply_average)
        {
            return Err(bad());
        }
        if let Some(d) = &s.observed_on {
            if NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| bad())? > day {
                return Err(bad());
            }
        }
        if let Some(r) = &s.last {
            let date = NaiveDate::parse_from_str(&r.date, "%Y-%m-%d").map_err(|_| bad())?;
            if date > day
                || date.format("%d").to_string() != "15"
                || ![
                    r.revenue,
                    r.cash_base,
                    r.cash_after,
                    r.reserved_dividends,
                    r.reserved_acquisition,
                    r.budget,
                    r.maintenance,
                    r.expansion,
                    r.research,
                    r.capacity_before,
                    r.capacity_after,
                    r.unit_cost,
                    r.innovation_used,
                    r.innovation_after,
                ]
                .iter()
                .all(|v| positive(*v))
                || r.unit_cost <= 0.
                || ![
                    r.base_profit,
                    r.base_cash_flow,
                    r.profit,
                    r.cash_flow,
                    r.previous_profit_margin,
                ]
                .iter()
                .all(|v| finite(*v))
            {
                return Err(bad());
            }
            if r.property.as_ref().is_some_and(|p| ![p.deferred,p.completed,p.rental_before,p.rental_after].iter().all(|v|v.is_finite()&&*v>=0.) || p.deferred>r.expansion/r.unit_cost*(1.+1e-9) || (s.merger.is_none()&&!close(crate::property::rental_capacity(a),p.rental_after))) {return Err(bad());}
            if !r.education_factor.is_finite() || !(0.8..=1.2).contains(&r.education_factor) || !close(r.cash_after, r.cash_base - r.investment() - r.research)
                || !close(r.profit, r.base_profit - r.research)
                || !close(r.cash_flow, r.base_cash_flow - r.investment() - r.research)
                || !close(
                    r.capacity_after,
                    r.capacity_before * (1. - WEAR) + r.investment() / r.unit_cost + r.property.as_ref().map_or(0.,|p|p.completed-p.deferred),
                )
                || !close(a.production.production_capacity, s.merger.as_ref().map_or(r.capacity_after,|b|b.capacity))
                || !close(s.innovation, s.merger.as_ref().map_or(r.innovation_after,|b|b.innovation))
                || r.innovation_after > 1.
                || r.innovation_used > r.innovation_after
                // Summing three financed components can differ by one binary
                // rounding unit. Accept arithmetic roundoff, never real excess.
                || r.investment() + r.research > r.budget + (1e-8_f64).max(8.*f64::EPSILON*r.budget.abs().max(1.))
                || r.budget > r.revenue * 0.02 + 1e-8
                || r.research > r.revenue * 0.01 / 12. + 1e-8
                || !close(
                    r.budget,
                    (r.cash_base - r.revenue * 0.08 - r.reserved_dividends - r.reserved_acquisition)
                        .max(0.)
                        .min(r.revenue * 0.02),
                )
                || !close(
                    r.maintenance,
                    r.budget.min(r.capacity_before * r.unit_cost * WEAR),
                )
                || !close(
                    r.innovation_after,
                    r.innovation_used
                        + 0.02
                            * (12. * r.research / (r.revenue * 0.01).max(1e-12)).clamp(0., 1.)
                            * r.education_factor
                            * (1. - r.innovation_used),
                )
                || !close(a.eps * a.aktien_anzahl.max(1.), crate::company_sales::factor(a) * r.profit)
                || !close(a.free_cash_flow, crate::company_sales::factor(a) * r.cash_flow)
            {
                return Err(bad());
            }
        }
    }
    Ok(())
}
