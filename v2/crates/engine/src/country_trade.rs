//! Original aggregate country trade matching for Genesis preparation.
use crate::{
    companies::OutputMix,
    finance_opening::FinanceOpening,
    ratings::default_probability,
    real_economy::{add, best, quantity, value},
    real_state::append_shared as append,
    world_catalog,
};
use std::collections::{BTreeMap,HashMap};

pub fn update(
    finance: &mut FinanceOpening,
    exposure_mixes: &[OutputMix],
    date: chrono::NaiveDate,
    shocks: &mut Vec<crate::daily_types::Shock>,
) {
    update_mode(finance,exposure_mixes,date,shocks,crate::daily::parallel_economy());
}
fn update_mode(
    finance: &mut FinanceOpening,
    exposure_mixes: &[OutputMix],
    date: chrono::NaiveDate,
    shocks: &mut Vec<crate::daily_types::Shock>,
    parallel: bool,
) {
    let mut timer=std::env::var_os("KM_LOOKUP_PROFILE").is_some().then(std::time::Instant::now);
    let label: crate::history_text::HistoryText = crate::daily::date_label(date).into();
    let count = finance.opening.countries.len();
    let codes: Vec<String> = finance
        .opening
        .commodities
        .iter()
        .map(|r| r.ticker.clone())
        .chain(finance.opening.products.iter().map(|r| r.code.clone()))
        .collect();
    let active_codes: std::collections::HashSet<_> = codes.iter().map(String::as_str).collect();
    let items = codes.len();
    let mut supplies = vec![vec![0.0; items]; count];
    let mut demands = vec![vec![0.0; items]; count];
    let names: Vec<_> = finance
        .opening
        .countries
        .iter()
        .map(|c| c.country.clone())
        .collect();
    let mut sector_totals = vec![vec![]; count];
    // First occurrence wins, as in the original Vec searches. These lookups
    // live only for this trade phase and never determine iteration order.
    let mut country_positions=HashMap::new();
    for (i,name) in names.iter().enumerate(){country_positions.entry(name.as_str()).or_insert(i);}
    let mut code_positions=HashMap::new();
    for (i,code) in codes.iter().enumerate(){code_positions.entry(code.as_str()).or_insert(i);}
    for (company, mix) in finance.market.companies.iter().zip(exposure_mixes) {
        let Some(country) = (if crate::countries::w04_reference(){names.iter().position(|c|*c==company.asset.land)}else{country_positions.get(company.asset.land.as_str()).copied()}) else {
            continue;
        };
        let macro_values = &finance.opening.countries[country].values;
        let activity = macro_values.activity.as_ref().unwrap();
        let focus = activity
            .economic_profile
            .sector_focus
            .0
            .iter()
            .find(|(k, _)| *k == company.asset.branche)
            .map_or(1.0, |(_, v)| *v);
        let strength =
            (1.05 - default_probability(Some(&macro_values.rating)) * 0.75).clamp(0.72, 1.08);
        let capacity = company.asset.production.production_capacity.max(1.0);
        for (code, share) in &mix.0 {
            if let Some(item) = if crate::countries::w04_reference(){codes.iter().position(|c|c==code)}else{code_positions.get(code.as_str()).copied()} {
                supplies[country][item] += capacity * share * (focus * strength);
            }
        }
        add(
            &mut sector_totals[country],
            &company.asset.branche,
            company.asset.production.production_capacity,
        );
    }
    if finance.opening.regional_trade.is_none() {
    let household_weights:Vec<_>=finance.opening.countries.iter().map(|c|crate::households::demand_weight(&c.values)).collect();
    let household_total=crate::python_numeric::sum(household_weights.iter().copied());
    let definitions = crate::opening_catalog::catalog();
    for (item, code) in codes.iter().enumerate() {
        let q = quantity(finance, code).unwrap();
        let global_demand = q.demand;
        let global_supply = q.supply;
        let household=q.household_demand.unwrap_or(0.0).clamp(0.0,global_demand);
        let weights: Vec<f64> = finance
            .opening
            .countries
            .iter()
            .map(|c| {
                let v = &c.values;
                let a = v.activity.as_ref().unwrap();
                let population = v.bevoelkerung / 20_000_000.0;
                let mut growth = 1.0 + (crate::stable_markets::growth(&v) * 3.0).clamp(-0.20, 0.25);
                let mut unemployment = (1.0 - (v.arbeitslosigkeit - 0.05).max(0.0) * 2.0).max(0.65);
                let mut rate = (1.0 - (v.zins - 0.035).max(0.0) * 4.0).max(0.70);
                let focus = a
                    .economic_profile
                    .product_focus
                    .0
                    .iter()
                    .find(|(k, _)| k == code)
                    .map_or(1.0, |(_, v)| *v);
                if definitions.discretionary(code) {
                    growth *= 1.0 + (crate::stable_markets::growth(&v) * 4.0).max(-0.15);
                    rate *= 0.95;
                }
                if definitions.essential(code) {
                    unemployment = unemployment.max(0.90);
                    rate = rate.max(0.92);
                }
                (population * growth * unemployment * rate * focus).max(0.10)
            })
            .collect();
        let total_weight = crate::python_numeric::sum(weights.iter().copied());
        let total_weight = if total_weight == 0.0 {
            1.0
        } else {
            total_weight
        };
        let total_supply = crate::python_numeric::sum(supplies.iter().map(|country| country[item]));
        for country in 0..count {
            let share = weights[country] / total_weight;
            demands[country][item] = (global_demand-household)*share+if household_total>0.0{household*household_weights[country]/household_total}else{0.0};
            if total_supply > 0.0 && global_supply > 0.0 {
                supplies[country][item] = supplies[country][item] * global_supply / total_supply;
            } else if total_supply <= 0.0 && global_supply > 0.0 {
                supplies[country][item] = global_supply * share;
            }
        }
    }
    }
    if finance.opening.regional_trade.is_some() {
        // Explicit W11 physical quantities: never normalise these back to a target.
        for (i,c) in finance.opening.countries.iter().enumerate() {
            let a=c.values.activity.as_ref().unwrap();
            for (j,code) in codes.iter().enumerate() {
                supplies[i][j]=a.regional_supply.get(code).copied().unwrap_or(0.);
                demands[i][j]=a.regional_demand.get(code).copied().unwrap_or(0.);
            }
        }
    }
    let matched_model = finance.opening.demand_planning.is_some();
    let (trust, capacity) = trade_capacities(finance, date, shocks, true);
    // Services and network delivery retain supply/event limits but do not
    // consume truck/ship freight. Keep the legacy unplanned world unchanged.
    let service_capacity = matched_model.then(||trade_capacities(finance,date,shocks,false).1);
    crate::real_economy::profile_stage(&mut timer,"trade_preparation");
    let base_weights: Vec<Vec<f64>> = names
        .iter()
        .map(|country| {
            let raw = world_catalog::catalog()
                .partner_weights
                .iter()
                .find(|(c, _)| c == country)
                .map(|(_,v)|v);
            let mut weights: Vec<_> = names
                .iter()
                .enumerate()
                .map(|(j, partner)| raw.map_or_else(||crate::worldstart::distance_weight(country,partner),|v|value(v,partner)) * trust[j])
                .collect();
            let total = crate::python_numeric::sum(weights.iter().copied());
            let total = if total == 0.0 { 1.0 } else { total };
            for weight in &mut weights {
                *weight /= total;
            }
            weights
        })
        .collect();
    crate::real_economy::profile_stage(&mut timer,"trade_weights");
    let mut exports: Vec<BTreeMap<String, f64>> = vec![BTreeMap::new(); count];
    let mut imports = exports.clone();
    let mut partners = vec![vec![]; count];
    let mut details: Vec<BTreeMap<String, crate::investor_types::PlayerBook<f64>>> =
        vec![BTreeMap::new(); count];
    for (item, code) in codes.iter().enumerate() {
        if code=="REAL" && finance.opening.property.is_some(){continue;}
        let limits=if !crate::demand_planning::requires_freight(code) {
            service_capacity.as_deref().unwrap_or(&capacity)
        }else{&capacity};
        let (mut exportable, importable, volume)=quantity_quotas(count,|i|supplies[i][item],|i|demands[i][item],limits,matched_model);
        if volume==0. {continue;}
        // Quantity units are synthetic and can be very small. A fixed absolute
        // cutoff must not erase viable trades in a small market.
        let epsilon = if matched_model {volume * (64. * f64::EPSILON)} else {0.0001};
        for (importer, mut target) in importable {
            while target > epsilon && !exportable.is_empty() {
                let mut selected = 0;
                for j in 1..exportable.len() {
                    if exportable[j].1 * base_weights[importer][exportable[j].0]
                        > exportable[selected].1 * base_weights[importer][exportable[selected].0]
                    {
                        selected = j;
                    }
                }
                let (exporter, remaining) = exportable[selected];
                let shipment = target.min(remaining);
                *imports[importer].entry(code.clone()).or_default() += shipment;
                *exports[exporter].entry(code.clone()).or_default() += shipment;
                add(&mut partners[importer], &names[exporter], shipment);
                add(&mut partners[exporter], &names[importer], shipment);
                add(
                    &mut details[importer].entry(code.clone()).or_default().0,
                    &names[exporter],
                    shipment,
                );
                add(
                    &mut details[exporter].entry(code.clone()).or_default().0,
                    &names[importer],
                    shipment,
                );
                target -= shipment;
                exportable[selected].1 -= shipment;
                if exportable[selected].1 <= epsilon {
                    exportable.remove(selected);
                }
            }
        }
    }
    crate::real_economy::profile_stage(&mut timer,"trade_matching");
    let physical_model=finance.opening.regional_trade.is_some();
    let cash = imports.iter_mut().zip(exports.iter_mut());
    let trading = partners.iter_mut().zip(details.iter_mut());
    let physical = supplies.iter().zip(demands.iter()).zip(sector_totals.iter());
    let mut batch: Vec<_> = finance.opening.countries.iter_mut().zip(cash).zip(trading).zip(physical)
        .map(|(((country,(imports,exports)),(partners,details)),((supplies,demands),sectors))| CountryWork { physical_model, country, supplies, demands, imports, exports, partners, details, sectors }).collect();
    let balances = finish_country_batch(&mut batch,&codes,&active_codes,&label,parallel);
    drop(batch);
    let average = if count > 0 {
        crate::python_numeric::sum(balances.iter().copied()) / count as f64
    } else {
        0.0
    };
    for c in &mut finance.opening.countries {
        let a = c.values.activity.as_mut().map(|a|a.make_mut()).unwrap();
        a.trade_balance -= average;
        append(&mut a.trade_balance_history, a.trade_balance, &label);
    }
}

struct CountryWork<'a> {
    physical_model:bool,
    country: &'a mut crate::opening::CountryOpening,
    supplies: &'a [f64],
    demands: &'a [f64],
    imports: &'a mut BTreeMap<String, f64>,
    exports: &'a mut BTreeMap<String, f64>,
    partners: &'a mut crate::world_catalog::Numbers,
    details: &'a mut BTreeMap<String, crate::investor_types::PlayerBook<f64>>,
    sectors: &'a crate::world_catalog::Numbers,
}
fn finish_countries(
    batch: &mut [CountryWork<'_>],
    codes: &[String],
    active_codes: &std::collections::HashSet<&str>,
    label: &crate::history_text::HistoryText,
) -> Vec<f64> {
    let mut balances = vec![];
    for work in batch {
        let a = work.country.values.activity.as_mut().map(|a|a.make_mut()).unwrap();
        a.regional_supply
            .retain(|code, _| active_codes.contains(code.as_str()));
        a.regional_demand
            .retain(|code, _| active_codes.contains(code.as_str()));
        a.regional_shortage
            .retain(|code, _| active_codes.contains(code.as_str()));
        a.regional_pressure
            .retain(|code, _| active_codes.contains(code.as_str()));
        let mut shortages = vec![];
        for (item, code) in codes.iter().enumerate() {
            let supply = work.supplies[item];
            let demand = work.demands[item];
            let import = *work.imports.get(code).unwrap_or(&0.0);
            let export = *work.exports.get(code).unwrap_or(&0.0);
            let effective = (supply + import - export).max(0.0);
            let denominator=demand.max(if work.physical_model {1e-12}else{1.});
            let shortage = (demand - effective).max(0.0) / denominator;
            let pressure = (shortage * 0.44
                - (effective - demand).max(0.0) / denominator * 0.08)
                .clamp(-0.10, 0.32);
            if let Some(value) = a.regional_supply.get_mut(code) {
                *value = supply;
            } else {
                a.regional_supply.insert(code.clone(), supply);
            }
            if let Some(value) = a.regional_demand.get_mut(code) {
                *value = demand;
            } else {
                a.regional_demand.insert(code.clone(), demand);
            }
            if let Some(value) = a.regional_shortage.get_mut(code) {
                *value = shortage;
            } else {
                a.regional_shortage.insert(code.clone(), shortage);
            }
            if let Some(value) = a.regional_pressure.get_mut(code) {
                *value = pressure;
            } else {
                a.regional_pressure.insert(code.clone(), pressure);
            }
            shortages.push((code.clone(), shortage));
            let history = a.regional_history.entry(code.clone()).or_default();
            for (metric, value) in [
                ("produced", supply),
                ("demanded", demand),
                ("gap", supply - demand),
                ("shortage", shortage * 100.0),
                ("pressure", pressure * 100.0),
                ("exports", export),
                ("imports", import),
                ("net", export - import),
            ] {
                if let Some(series) = history.get_mut(metric) {
                    if work.physical_model {crate::regional_supply::record(series,value,label);} else {append(series, value, &label);}
                } else {
                    append(history.entry(metric.into()).or_default(), value, &label);
                }
            }
        }
        let total_imports = crate::python_numeric::sum(work.imports.values().copied());
        let total_exports = crate::python_numeric::sum(work.exports.values().copied());
        let total_demand = crate::python_numeric::sum(work.demands.iter().copied());
        let total_demand = if total_demand == 0.0 {
            1.0
        } else {
            total_demand
        };
        a.exports = std::mem::take(work.exports);
        a.imports = std::mem::take(work.imports);
        work.partners.sort_by(|a, b| b.1.total_cmp(&a.1));
        work.partners.truncate(4);
        a.trade_partners = OutputMix(std::mem::take(work.partners));
        a.trade_partner_details = std::mem::take(work.details);
        a.trade_balance = total_exports - total_imports;
        balances.push(a.trade_balance);
        a.import_dependency = total_imports / total_demand;
        a.export_strength = total_exports / total_demand;
        a.main_sector = best(work.sectors).unwrap_or("").into();
        let code = best(&shortages).unwrap_or("");
        a.main_bottleneck = crate::companies::catalog()
            .output_names
            .get(code)
            .cloned()
            .unwrap_or_else(|| code.into());
        append(
            &mut a.import_dependency_history,
            a.import_dependency * 100.0,
            &label,
        );
        append(
            &mut a.export_strength_history,
            a.export_strength * 100.0,
            &label,
        );
    }
    balances
}
fn finish_country_batch(
    batch: &mut [CountryWork<'_>],
    codes: &[String],
    active_codes: &std::collections::HashSet<&str>,
    label: &crate::history_text::HistoryText,
    parallel: bool,
) -> Vec<f64> {
    let timer = std::env::var_os("KM_LOOKUP_PROFILE")
        .is_some()
        .then(std::time::Instant::now);
    let result = if parallel && batch.len() >= 8 {
        let middle = batch.len() / 2;
        let (front, back) = batch.split_at_mut(middle);
        std::thread::scope(|scope| {
            match std::thread::Builder::new()
                .name("country-trade-results".into())
                .spawn_scoped(scope, move || {
                    finish_countries(back, codes, active_codes, label)
                }) {
                Ok(worker) => {
                    let mut balances = finish_countries(front, codes, active_codes, label);
                    balances.extend(
                        worker
                            .join()
                            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                    );
                    Some(balances)
                }
                Err(_) => None,
            }
        })
    } else {
        None
    };
    let balances = result.unwrap_or_else(|| finish_countries(batch, codes, active_codes, label));
    if let Some(timer) = timer {
        eprintln!(
            "{}",
            serde_json::json!({"lookup_stage":"country_trade_results","ms":timer.elapsed().as_secs_f64()*1000.})
        );
    }
    balances
}

#[cfg(test)]
mod reuse_tests {
    #[test]
    fn p38_parallel_country_results_match_serial_fields_histories_and_balance_sum() {
        let w = crate::world_start::initialize_genesis(
            crate::world_config::WorldGenerationConfig::default(),
        )
        .unwrap();
        let mut serial = w.finance;
        let mut parallel = serial.clone();
        for day in 16..19 {
            let mixes: Vec<_> = serial
                .market
                .companies
                .iter()
                .map(|c| c.asset.production.output_mix.clone())
                .collect();
            let date = chrono::NaiveDate::from_ymd_opt(1990, 1, day).unwrap();
            super::update_mode(&mut serial, &mixes, date, &mut vec![], false);
            super::update_mode(&mut parallel, &mixes, date, &mut vec![], true);
            assert_eq!(
                serde_json::to_vec(&serial).unwrap(),
                serde_json::to_vec(&parallel).unwrap()
            );
        }
    }
    #[test]
    fn p38_regional_maps_replace_stale_values_and_remove_obsolete_codes() {
        let w = crate::world_start::initialize_genesis(
            crate::world_config::WorldGenerationConfig::default(),
        )
        .unwrap();
        let mut reused = w.finance;
        let mut cleared = reused.clone();
        for c in &mut reused.opening.countries {
            let a = c.values.activity.as_mut().map(|a|a.make_mut()).unwrap();
            for map in [
                &mut a.regional_supply,
                &mut a.regional_demand,
                &mut a.regional_shortage,
                &mut a.regional_pressure,
            ] {
                for v in map.values_mut() {
                    *v = 1e300;
                }
                map.insert("obsolete Ω".into(), -123.);
            }
        }
        for c in &mut cleared.opening.countries {
            let a = c.values.activity.as_mut().map(|a|a.make_mut()).unwrap();
            for map in [
                &mut a.regional_supply,
                &mut a.regional_demand,
                &mut a.regional_shortage,
                &mut a.regional_pressure,
            ] {
                map.clear();
            }
        }
        let date = chrono::NaiveDate::from_ymd_opt(1990, 1, 16).unwrap();
        crate::real_economy::update(&mut reused, date, false, &mut vec![]);
        crate::real_economy::update(&mut cleared, date, false, &mut vec![]);
        assert_eq!(
            serde_json::to_vec(&reused).unwrap(),
            serde_json::to_vec(&cleared).unwrap()
        );
    }
}

fn trade_capacities(finance:&FinanceOpening,date:chrono::NaiveDate,shocks:&mut Vec<crate::daily_types::Shock>,apply_freight:bool)->(Vec<f64>,Vec<(f64,f64)>) {
    let matched_model=finance.opening.demand_planning.is_some();
    let freight = quantity(finance, "FREIGHT").map_or(0.0, |q| q.shortage);
    let freight_factor = if apply_freight {(1.0 - freight * 0.65).clamp(0.45, 1.0)}else{1.};
    let trust: Vec<_> = finance
        .opening
        .countries
        .iter()
        .map(|c| (1.05 - default_probability(Some(&c.values.rating)) * 0.65).clamp(0.62, 1.08))
        .collect();
    let capacity: Vec<_> = finance
        .opening
        .countries
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let a = c.values.activity.as_ref().unwrap();
            let dependency = (1.0 - a.import_dependency * 0.35).max(0.58);
            let import = if matched_model {freight_factor} else {(0.42 + trust[i] * 0.34 * freight_factor * dependency).clamp(0.25, 0.82)};
            let export = if matched_model {freight_factor} else {
                (0.46 + trust[i] * 0.28 * freight_factor + (a.export_strength * 0.16).min(0.40))
                    .clamp(0.28, 0.88)};
            (
                (export
                    * crate::events_daily::multiplier(
                        shocks,
                        "trade",
                        &format!("{}:export", c.country),
                        date,
                    ))
                .clamp(0.05, 1.0),
                (import
                    * crate::events_daily::multiplier(
                        shocks,
                        "trade",
                        &format!("{}:import", c.country),
                        date,
                    ))
                .clamp(0.05, 1.0),
            )
        })
        .collect();
    (trust,capacity)
}
fn quantity_quotas(count: usize, supply: impl Fn(usize)->f64, demand: impl Fn(usize)->f64,
    capacity:&[(f64,f64)], matched_model:bool)->(Vec<(usize,f64)>,Vec<(usize,f64)>,f64) {
    let mut exports:Vec<_>=(0..count).map(|i|(i,(supply(i)-demand(i)).max(0.)*capacity[i].0)).filter(|(_,v)|*v>0.).collect();
    let mut imports:Vec<_>=(0..count).map(|i|(i,(demand(i)-supply(i)).max(0.)*capacity[i].1)).filter(|(_,v)|*v>0.).collect();
    if exports.is_empty() || imports.is_empty(){return (vec![],vec![],0.);}
    let total_exports=crate::python_numeric::sum(exports.iter().map(|(_,v)|*v));
    let total_imports=crate::python_numeric::sum(imports.iter().map(|(_,v)|*v));
    let volume=total_exports.min(total_imports);
    if matched_model {for (_,v) in &mut exports {*v=volume**v/total_exports;}}
    imports.sort_by(|a,b|b.1.total_cmp(&a.1));
    for (_,v) in &mut imports {*v=volume**v/total_imports;}
    (exports,imports,volume)
}

/// Read-only national coverage of the four planned fuel needs. The actual
/// matcher consumes these same quotas; partner ranking cannot change a
/// country's aggregate quantity. No RNG, cash, history or trade state is written.
pub fn planned_fuel_coverage(finance:&FinanceOpening,needs:&BTreeMap<String,[f64;4]>,
    date:chrono::NaiveDate,shocks:&[crate::daily_types::Shock])->Vec<[f64;4]> {
    // The legacy multiplier prunes expired shocks. Preview only a small local
    // shock list, so preparing coverage cannot consume the world's events.
    let mut local_shocks=shocks.to_vec();
    let count=finance.opening.countries.len();let (_,capacity)=trade_capacities(finance,date,&mut local_shocks,true);
    let mut result=vec![[1.;4];count];
    for (fuel,code) in crate::energy::FUELS.iter().enumerate(){
        let demand=|i:usize|needs.get(&finance.opening.countries[i].country).map_or(0.,|v|v[fuel]);
        let supply=|i:usize|finance.opening.countries[i].values.activity.as_ref().unwrap().regional_supply.get(*code).copied().unwrap_or(0.);
        let (exports,imports,_)=quantity_quotas(count,supply,demand,&capacity,true);
        let mut available:Vec<_>=(0..count).map(supply).collect();
        for(i,v)in exports {available[i]-=v;}for(i,v)in imports {available[i]+=v;}
        for i in 0..count {let d=demand(i);result[i][fuel]=if d>0.{(available[i]/d).clamp(0.,1.)}else{1.};}
    }
    result
}
