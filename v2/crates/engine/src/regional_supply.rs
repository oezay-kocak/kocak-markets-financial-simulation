//! W11: bounded country/good pools, not individual orders or supplier contracts.
//! Unit conversions are fixed at world opening. They are never daily supply targets.
use crate::{
    finance_opening::FinanceOpening,
    real_state::CompanyActivity,
    world_catalog,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeState {
    pub version: u32,
    pub day: String,
    pub supply_units: BTreeMap<String, f64>,
    pub input_units: BTreeMap<String, f64>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RealisedProduction {
    pub coverage: f64,
    pub potential: BTreeMap<String, f64>,
    pub outputs: BTreeMap<String, f64>,
    /// Inputs for today's realised production plan, not purchases or a cash flow.
    pub inputs: BTreeMap<String, f64>,
}
fn codes(f: &FinanceOpening) -> Vec<String> {
    f.opening
        .commodities
        .iter()
        .map(|r| r.ticker.clone())
        .chain(f.opening.products.iter().map(|r| r.code.clone()))
        .collect()
}
pub(crate) fn needs(outputs: &BTreeMap<String, f64>, sector: &str) -> BTreeMap<String, f64> {
    let data = world_catalog::catalog();
    let fallback = data
        .sector_inputs
        .iter()
        .find(|(s, _)| s == sector)
        .map(|(_, v)| v);
    let mut result = BTreeMap::new();
    for (code, amount) in outputs {
        // Recipe OR sector fallback. Never add both descriptions of the same need.
        let recipe = data
            .recipe_coefficients
            .iter()
            .find(|(c, _)| c == code)
            .map(|(_, v)| v);
        if let Some(weights) = recipe.filter(|w| !w.is_empty()).or(fallback) {
            for (input, weight) in weights {
                *result.entry(input.clone()).or_default() += amount * weight;
            }
        }
    }
    result
}
pub(crate) fn effective_needs(f:&FinanceOpening,outputs:&BTreeMap<String,f64>,sector:&str)->BTreeMap<String,f64> {
    if crate::demand_planning::enabled(f) {crate::energy::reference_recipe(f,outputs,sector)} else {needs(outputs,sector)}
}
pub(crate) fn effective_needs_at(f:&FinanceOpening,outputs:&BTreeMap<String,f64>,sector:&str,land:&str)->BTreeMap<String,f64>{
    if f.opening.energy.is_some(){crate::energy::recipe(f,land,outputs,sector)}else{effective_needs(f,outputs,sector)}
}
pub(crate) fn record(
    series: &mut crate::real_state::Series,
    value: f64,
    label: &crate::history_text::HistoryText,
) {
    series.append(value,label,true);
}
pub fn coverage(inputs: &BTreeMap<String, f64>, shortage: &BTreeMap<String, f64>) -> f64 {
    let total: f64 = inputs.values().sum();
    if total <= 0. {
        return 1.;
    }
    (inputs
        .iter()
        .map(|(code, amount)| {
            amount * (1. - shortage.get(code).copied().unwrap_or(0.).clamp(0., 1.))
        })
        .sum::<f64>()
        / total)
        .clamp(0., 1.)
}
pub(crate) fn company_potential(
    f: &FinanceOpening,
    i: usize,
    units: &BTreeMap<String, f64>,
) -> BTreeMap<String, f64> {
    let c = &f.market.companies[i];
    let country = f
        .opening
        .countries
        .iter()
        .find(|r| r.country == c.asset.land)
        .expect("company production country");
    let a = country.values.activity.as_ref().unwrap();
    let focus = a
        .economic_profile
        .sector_focus
        .0
        .iter()
        .find(|(s, _)| s == &c.asset.branche)
        .map_or(1., |(_, v)| *v);
    let strength = (1.05
        - crate::ratings::default_probability(Some(&country.values.rating)) * 0.75)
        .clamp(0.72, 1.08);
    c.asset
        .production
        .output_mix
        .0
        .iter()
        .map(|(code, share)| {
            (
                code.clone(),
                if !crate::resources::available(f,&c.asset.land,code){0.}else if code=="REAL" && f.opening.property.is_some() {
                    crate::property::country(f,&c.asset.land).unwrap().markets.iter().map(|m|m.units_per_capacity).sum::<f64>() * crate::property::rental_capacity(&c.asset)
                } else {c.asset.production.production_capacity.max(0.)
                    * share
                    * focus
                    * strength
                    * units.get(code).copied().unwrap_or(1.)},
            )
        })
        .collect()
}
// Existing crypto services have no country domicile. Allocate their aggregate
// hosting footprint by household demand weights, rather than invent new firms.
fn networks(f: &FinanceOpening, units: &BTreeMap<String, f64>) -> Vec<BTreeMap<String, f64>> {
    let mut by_good = BTreeMap::<String, f64>::new();
    for c in &f.market.cryptos {
        let a = &c.asset;
        *by_good.entry(a.service_code.clone()).or_default() += a.network_capacity.max(1.)
            * (a.network_utilization.max(0.05) + 0.25).clamp(0.25, 1.2)
            * units.get(&a.service_code).copied().unwrap_or(1.);
    }
    let weights: Vec<_> = f
        .opening
        .countries
        .iter()
        .map(|c| crate::households::demand_weight(&c.values))
        .collect();
    let total: f64 = weights.iter().sum();
    weights
        .iter()
        .map(|w| {
            by_good
                .iter()
                .map(|(code, amount)| (code.clone(), amount * w / total.max(1e-12)))
                .collect()
        })
        .collect()
}
pub fn initialize(f: &mut FinanceOpening, date: NaiveDate) {
    let codes = codes(f);
    let identity: BTreeMap<_, _> = codes.iter().map(|c| (c.clone(), 1.)).collect();
    let mut sums = BTreeMap::<String, f64>::new();
    for i in 0..f.market.companies.len() {
        for (c, v) in company_potential(f, i, &identity) {
            *sums.entry(c).or_default() += v;
        }
    }
    for n in networks(f, &identity) {
        for (c, v) in n {
            *sums.entry(c).or_default() += v;
        }
    }
    let supply_units: BTreeMap<_, _> = codes
        .iter()
        .map(|code| {
            let q = crate::real_economy::quantity(f, code).unwrap();
            let sum = sums.get(code).copied().unwrap_or(0.);
            (
                code.clone(),
                if sum > 0. {
                    if let Some(p)=&f.opening.demand_planning {
                        p.initial_capacity[code].max(1e-12)*1.05/p.normal_capital[code].max(1e-12)
                    } else {q.supply.max(1e-12)/sum}
                } else {
                    1.
                },
            )
        })
        .collect();
    let mut requirements = BTreeMap::<String, f64>::new();
    for i in 0..f.market.companies.len() {
        for (c, v) in effective_needs(f,
            &company_potential(f, i, &supply_units),
            &f.market.companies[i].asset.branche,
        ) {
            *requirements.entry(c).or_default() += v;
        }
    }
    for n in networks(f, &supply_units) {
        for (c, v) in effective_needs(f,&n, "") {
            *requirements.entry(c).or_default() += v;
        }
    }
    let input_units = codes
        .iter()
        .map(|code| {
            let q = crate::real_economy::quantity(f, code).unwrap();
            let sum = requirements.get(code).copied().unwrap_or(0.);
            // Preserve the existing opening B2B budget once. Thereafter needs move
            // with production plans, not population proxies or a repeated floor.
            (
                code.clone(),
                if sum > 0. {
                    if let Some(p)=&f.opening.demand_planning {p.operating_reference[code]/sum}
                    else {(q.demand - q.household_demand.unwrap_or(0.)).max(0.) / sum}
                } else {
                    1.
                },
            )
        })
        .collect();
    f.opening.regional_trade = Some(TradeState {
        version: 1,
        day: date.to_string(),
        supply_units,
        input_units,
    });
    produce(f, date, &mut vec![], true);
    let mixes = f
        .market
        .companies
        .iter()
        .map(|c| c.asset.production.output_mix.clone())
        .collect::<Vec<_>>();
    crate::country_trade::update(f, &mixes, date, &mut vec![]);
    crate::demand_planning::finish(f,date);
}
pub fn produce(
    f: &mut FinanceOpening,
    date: NaiveDate,
    shocks: &mut Vec<crate::daily_types::Shock>,
    opening: bool,
) {
    if !opening{crate::resources::begin_day(f,date);}
    if !opening{crate::energy::begin_day(f,date);}
    crate::property::prepare(f,date);
    crate::demand_planning::capture_investments(f,date);
    if !opening {crate::energy::prepare_fuel_coverage(f,date,shocks);}
    let state = f.opening.regional_trade.as_ref().unwrap();
    let codes = codes(f);
    let names: Vec<_> = f
        .opening
        .countries
        .iter()
        .map(|c| c.country.as_str())
        .collect();
    let previous: Vec<_> = f
        .opening
        .countries
        .iter()
        .map(|c| &c.values.activity.as_ref().unwrap().regional_shortage)
        .collect();
    let mut supply = vec![BTreeMap::<String, f64>::new(); names.len()];
    let mut demand = supply.clone();
    let mut desired = supply.clone();
    let mut results = Vec::with_capacity(f.market.companies.len());
    let mut potential_totals = BTreeMap::<String, f64>::new();
    let raw: std::collections::BTreeSet<_> = f
        .opening
        .commodities
        .iter()
        .map(|r| r.ticker.clone())
        .collect();
    let scale_inputs = |inputs: &mut BTreeMap<String, f64>| {
        inputs.retain(|c, v| {
            if let Some(scale) = state.input_units.get(c) {
                *v *= scale;
                true
            } else {
                false
            }
        });
    };
    let add_output = |region: usize,
                      outputs: &BTreeMap<String, f64>,
                      input: &BTreeMap<String, f64>,
                      supply: &mut Vec<BTreeMap<String, f64>>,
                      demand: &mut Vec<BTreeMap<String, f64>>| {
        for (c, v) in outputs {
            *supply[region].entry(c.clone()).or_default() += v;
        }
        for (c, v) in input {
            *demand[region].entry(c.clone()).or_default() += v;
        }
    };
    for i in 0..f.market.companies.len() {
        let c = &f.market.companies[i];
        let region = names.iter().position(|n| *n == c.asset.land).unwrap();
        let potential = company_potential(f, i, &state.supply_units);
        for (code, amount) in &potential {
            *potential_totals.entry(code.clone()).or_default() += amount;
        }
        let planned:BTreeMap<String,f64>=potential.iter().map(|(g,q)|(g.clone(),q*if g=="REAL" && f.opening.property.is_some(){1.}else{crate::demand_planning::factor(f,g)})).collect();
        let mut wanted=crate::energy::planned_recipe(f,&c.asset.land,&planned,&c.asset.branche);
        scale_inputs(&mut wanted);
        for(g,q)in wanted{*desired[region].entry(g).or_default()+=q;}
        let mut ordinary=planned.clone();if f.opening.energy.is_some(){ordinary.remove("ELC");}
        let mut inputs = effective_needs_at(f,&ordinary, &c.asset.branche,&c.asset.land);
        scale_inputs(&mut inputs);
        let factor = if opening {
            1.
        } else {
            coverage(&inputs, previous[region])
        };
        let mut outputs:BTreeMap<String,f64> = potential
            .iter()
            .map(|(c, v)| {
                (
                    c.clone(),
                    v * if c=="REAL" && f.opening.property.is_some(){1.}else{crate::demand_planning::factor(f,c)} * factor
                        * if raw.contains(c.as_str()) {
                            crate::events_daily::multiplier(shocks, "supply", c, date)
                        } else {
                            1.
                        },
                )
            })
            .collect();
        // A curtailed factory does not keep requesting inputs for full capacity.
        // Apply the one-day information lag to the output plan, then derive
        // exactly one matching input requirement from that same plan.
        if let Some(e)=f.opening.energy.as_ref().and_then(|s|s.countries.get(&c.asset.land)){
            if let Some(q)=potential.get("ELC"){outputs.insert("ELC".into(),crate::energy::generation(e,q*crate::demand_planning::factor(f,"ELC"),*q));}
        }
        inputs.clear();
        results.push(RealisedProduction {
            coverage: if f.opening.energy.is_some() && potential.contains_key("ELC") {let wanted=planned.values().sum::<f64>();if wanted>0.{(outputs.values().sum::<f64>()/wanted).clamp(0.,1.)}else{1.}}else{factor},
            potential,
            outputs,
            inputs,
        });
    }
    if !opening {if let Some(s)=&mut f.opening.resources{crate::resources::limit(s.make_mut(),&f.market.companies,&mut results);}}
    if let Some(s)=&mut f.opening.energy{crate::energy::finish_production(s.make_mut(),&f.market.companies,&results);}
    for (i,result) in results.iter_mut().enumerate(){
        let c=&f.market.companies[i];let region=names.iter().position(|n|*n==c.asset.land).unwrap();
        result.inputs=effective_needs_at(f,&result.outputs,&c.asset.branche,&c.asset.land);scale_inputs(&mut result.inputs);
        add_output(region,&result.outputs,&result.inputs,&mut supply,&mut demand);
    }
    for (region, potential) in networks(f, &state.supply_units).into_iter().enumerate() {
        for (code, amount) in &potential {
            *potential_totals.entry(code.clone()).or_default() += amount;
        }
        let mut inputs = effective_needs(f,&potential, "");
        scale_inputs(&mut inputs);
        for(g,q)in &inputs{*desired[region].entry(g.clone()).or_default()+=q;}
        let factor = if opening {
            1.
        } else {
            coverage(&inputs, previous[region])
        };
        let outputs = potential
            .into_iter()
            .map(|(c, v)| (c, v * factor))
            .collect();
        inputs = effective_needs(f,&outputs, "");
        scale_inputs(&mut inputs);
        add_output(region, &outputs, &inputs, &mut supply, &mut demand);
    }
    let mut input_gap=BTreeMap::new();
    let mut fuel_extra=vec![[0.;4];names.len()];
    for code in &codes {
        let wanted:f64=desired.iter().map(|m|m.get(code).copied().unwrap_or(0.)).sum();
        let actual:f64=demand.iter().map(|m|m.get(code).copied().unwrap_or(0.)).sum();
        input_gap.insert(code.clone(),(wanted-actual).max(0.));
    }
    for i in 0..names.len(){for(j,g)in crate::energy::FUELS.iter().enumerate(){
        fuel_extra[i][j]=(desired[i].get(*g).copied().unwrap_or(0.)-demand[i].get(*g).copied().unwrap_or(0.)).max(0.);
    }}
    if let Some(s)=&mut f.opening.demand_planning {s.capacity=potential_totals.clone();s.input_gap=input_gap;}

    for (i,land) in names.iter().enumerate() {for(g,q) in crate::demand_planning::extra(f,date,land){*demand[i].entry(g).or_default()+=q;}}
    let household_weights: Vec<_> = f
        .opening
        .countries
        .iter()
        .map(|c| crate::households::demand_weight(&c.values))
        .collect();
    let total_household: f64 = household_weights.iter().sum();
    let data = world_catalog::catalog();
    let rent_index=crate::property::price_index(f);
    let coherent=f.opening.demand_planning.as_ref().is_some_and(|p|p.version>=4);
    let label: crate::history_text::HistoryText = crate::daily::date_label(date).into();
    for code in &codes {
        if code=="REAL" && f.opening.property.is_some(){for region in 0..names.len(){
            let (stock,needed)=crate::property::pools(f,names[region]).unwrap();
            let listed=results.iter().enumerate().filter(|(i,_)|f.market.companies[*i].asset.land==names[region]).map(|(_,r)|r.potential.get("REAL").copied().unwrap_or(0.)).sum::<f64>();
            let actual=supply[region].get("REAL").copied().unwrap_or(0.);
            supply[region].insert(code.clone(),(stock-listed.min(stock)+actual.min(stock)).min(stock).max(0.));
            demand[region].insert(code.clone(),needed);
        }}
        let household = if opening && !crate::demand_planning::enabled(f) {
            crate::real_economy::quantity(f, code)
                .unwrap()
                .household_demand
                .unwrap_or(0.)
        } else {
            let weight = if raw.contains(code.as_str()) {
                data.commodity_consumer_weights
                    .get(code)
                    .copied()
                    .unwrap_or(0.)
            } else {
                crate::real_economy::value(&data.consumer_basket, code)
                    * (0.92
                        + crate::companies::stable_unit_interval(&format!("{code}:texture")) * 0.18)
            };
            total_household / 1_000_000.
                * weight
                * if raw.contains(code.as_str()) {
                    crate::events_daily::multiplier(shocks, "demand", code, date)
                } else {
                    1.
                }
        };
        let household=if code=="REAL" {f.opening.property.as_ref().map_or(household,|s|s.countries.iter().map(|c|{let m=&c.markets[0];m.demand.min(m.budget/m.rent)}).sum())}else{household};
        for region in 0..names.len() {
            if !(code=="REAL" && f.opening.property.is_some()) {
            *demand[region].entry(code.clone()).or_default() +=
                household * household_weights[region] / total_household.max(1e-12);}
        }
        let offered = supply
            .iter()
            .map(|m| m.get(code).copied().unwrap_or(0.))
            .sum();
        let wanted: f64 = demand
            .iter()
            .map(|m| m.get(code).copied().unwrap_or(0.))
            .sum();
        let q = if let Some(i) = f.opening.commodities.iter().position(|r| r.ticker == *code) {
            f.opening.commodities[i].asset.quantities.as_mut().unwrap()
        } else {
            &mut f
                .opening
                .products
                .iter_mut()
                .find(|r| r.code == *code)
                .unwrap()
                .asset
                .quantities
        };
        let inventory = if coherent {crate::real_economy::coherent_inventory(code,q.inventories,offered,wanted)} else {crate::real_economy::buffered(q.inventories, offered, wanted)};
        crate::real_economy::set_balance(
            q,
            code,
            q.supply,
            q.demand,
            q.inventories,
            offered,
            wanted,
            inventory,
            &label,
            false,
            true,
            coherent,
        );
        if code=="REAL" {if let Some(index)=rent_index{q.price_index=index;record(q.histories.entry("price_index_history".into()).or_default(),index,&label);}}
        q.household_demand = Some(household);
        q.downstream_usage = Some((wanted - household).max(0.));
        q.input_availability = Some(if potential_totals.get(code).copied().unwrap_or(0.) > 0. {
            (offered / potential_totals[code]).clamp(0., 1.)
        } else {
            1.
        });
        if raw.contains(code.as_str()) {
            q.extraction_balance = Some(((offered - wanted) / wanted.max(1.)).clamp(-3., 3.));
        }
        q.producer_count = results
            .iter()
            .filter(|r| r.potential.get(code).is_some_and(|v| *v > 0.))
            .count() as f64;
    }
    if let Some(s)=&mut f.opening.demand_planning {
        s.fuel_need=names.iter().enumerate().map(|(i,n)|(n.to_string(),std::array::from_fn(|j|
            demand[i].get(crate::energy::FUELS[j]).copied().unwrap_or(0.)+fuel_extra[i][j]))).collect();
    }
    for (i, c) in f.opening.countries.iter_mut().enumerate() {
        let a = c.values.activity.as_mut().map(|a|a.make_mut()).unwrap();
        a.regional_supply = codes
            .iter()
            .map(|c| (c.clone(), supply[i].get(c).copied().unwrap_or(0.)))
            .collect();
        a.regional_demand = codes
            .iter()
            .map(|c| (c.clone(), demand[i].get(c).copied().unwrap_or(0.)))
            .collect();
    }
    for (company, result) in f.market.companies.iter_mut().zip(results) {
        let a = company
            .asset
            .activity
            .get_or_insert_with(||CompanyActivity::default().into()).make_mut();
        a.input_availability = result.coverage;
        a.supply_chain_shortage = 1. - result.coverage;
        for (c, h) in &mut a.company_output_history {
            if !result.outputs.contains_key(c) {
                record(&mut h.history, 0., &label);
            }
        }
        for (c, h) in &mut a.company_input_history {
            if !result.inputs.contains_key(c) {
                record(&mut h.history, 0., &label);
            }
        }
        for (c, v) in &result.outputs {
            record(
                &mut a
                    .company_output_history
                    .entry(c.clone())
                    .or_default()
                    .history,
                *v,
                &label,
            );
        }
        for (c, v) in &result.inputs {
            record(
                &mut a
                    .company_input_history
                    .entry(c.clone())
                    .or_default()
                    .history,
                *v,
                &label,
            );
        }
        a.realised = Some(result);
    }
    f.opening.regional_trade.as_mut().unwrap().day = date.to_string();
    crate::funded_companies::observe(f,date,&potential_totals);
    crate::energy::mark_global(f,date);
}

pub fn validate(w: &crate::world_start::GenesisWorld) -> Result<(), String> {
    let bad = || "Ungültiges regionales Produktions-/Handelsmodell.".to_string();
    let Some(s) = &w.finance.opening.regional_trade else {
        return if (w.config.country_catalog_version == 1
            && matches!(w.config.economic_model_version.as_str(),"regional-trade-v1"|"funded-companies-v1"|"aggregate-sales-v1"|"demand-led-v1" | "balanced-production-v1" | "matched-trade-v1" | "aggregate-property-v1" | "cash-mergers-v1" | "resource-reserves-v1" | "aggregate-energy-v1" | "financial-distress-v1" | "sovereign-restructuring-v1" | "bank-resolution-v1" | "aggregate-fiscal-policy-v1" | "coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1"))
            || w.finance.market.companies.iter().any(|c| {
                c.asset
                    .activity
                    .as_ref()
                    .is_some_and(|a| a.realised.is_some())
            }) {
            Err(bad())
        } else {
            Ok(())
        };
    };
    let f = &w.finance;
    let codes = codes(f);
    let valid = |v: &f64| v.is_finite() && *v >= 0.;
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.);
    let day = NaiveDate::parse_from_str(&s.day, "%Y-%m-%d").map_err(|_| bad())?;
    if s.version != 1
        || day > crate::daily::today(w)
        || s.supply_units.len() != codes.len()
        || s.input_units.len() != codes.len()
    {
        return Err(bad());
    }
    for code in &codes {
        if !s
            .supply_units
            .get(code)
            .is_some_and(|v| valid(v) && *v > 0.)
            || !s.input_units.get(code).is_some_and(valid)
        {
            return Err(bad());
        }
        let mut offered = 0.;
        let mut wanted = 0.;
        let mut imports = 0.;
        let mut exports = 0.;
        for c in &f.opening.countries {
            let a = c.values.activity.as_ref().ok_or_else(bad)?;
            let supply = *a
                .regional_supply
                .get(code)
                .filter(|v| valid(v))
                .ok_or_else(bad)?;
            let demand = *a
                .regional_demand
                .get(code)
                .filter(|v| valid(v))
                .ok_or_else(bad)?;
            offered += supply;
            wanted += demand;
            imports += a.imports.get(code).copied().unwrap_or(0.);
            exports += a.exports.get(code).copied().unwrap_or(0.);
        }
        let q = crate::real_economy::quantity(f, code).unwrap();
        if !close(offered, q.supply) || !close(wanted, q.demand) || !close(imports, exports) {
            return Err(format!(
                "{} Mengenbilanz {code}: {offered}/{}, {wanted}/{}, {imports}/{exports}",
                bad(),
                q.supply,
                q.demand
            ));
        }
    }
    for c in &f.market.companies {
        let a = c
            .asset
            .activity
            .as_ref()
            .ok_or_else(|| format!("{} Firmenaktivität {}", bad(), c.ticker))?;
        let r = a
            .realised
            .as_ref()
            .ok_or_else(|| format!("{} fehlende Produktionsphase {}", bad(), c.ticker))?;
        if !valid(&r.coverage) || r.coverage > 1. || !close(a.input_availability, r.coverage) {
            return Err(format!("{} Firmenabdeckung {}", bad(), c.ticker));
        }
        for map in [&r.potential, &r.outputs, &r.inputs] {
            if map.iter().any(|(c, v)| !codes.contains(c) || !valid(v)) {
                return Err(format!("{} Firmengüter {}", bad(), c.ticker));
            }
        }
        if r.potential.keys().ne(r.outputs.keys()) {
            return Err(bad());
        }
        for (code, v) in &r.outputs {
            if !a
                .company_output_history
                .get(code)
                .and_then(|h| h.history.back())
                .is_some_and(|h| close(h.0, *v))
            {
                return Err(format!("{} Firmenhistorie {} {code}", bad(), c.ticker));
            }
        }
        for (code, v) in &r.inputs {
            if !a
                .company_input_history
                .get(code)
                .and_then(|h| h.history.back())
                .is_some_and(|p| close(p.0, *v))
            {
                return Err(format!(
                    "{} Vorleistungshistorie {} {code}",
                    bad(),
                    c.ticker
                ));
            }
        }
    }
    Ok(())
}
