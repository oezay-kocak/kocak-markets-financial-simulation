//! W25 normal start references and capacity-conserving aggregate product changes.
//! Reference weights allocate existing capital; they are neither orders nor money.
use crate::{demand_planning as plan, finance_opening::FinanceOpening};
use chrono::NaiveDate;
use std::{collections::BTreeMap, sync::OnceLock};

// Same normal-load threshold already used by W12 expansion decisions.
pub const NORMAL_UTILIZATION: f64 = 0.85;
/// Fixed normal market clearance reference, never a minimum actual sale.
pub const NORMAL_CLEARANCE: f64 = 0.85;

pub fn weights() -> &'static BTreeMap<String, f64> {
    static DATA: OnceLock<BTreeMap<String, f64>> = OnceLock::new();
    DATA.get_or_init(|| {
        let d = crate::world_catalog::catalog();
        let c = crate::companies::catalog();
        let mut root: BTreeMap<String, f64> = d.consumer_basket.iter().cloned().collect();
        for (g, v) in &d.commodity_consumer_weights {
            *root.entry(g.clone()).or_default() += v;
        }
        let total = root.values().sum::<f64>();
        // Existing annual maintenance rate, solely as a normal capacity reference.
        for s in &c.sectors {
            for (g, v) in plan::basket(s) {
                *root.entry(g.into()).or_default() +=
                    total * crate::funded_companies::WEAR * 12. * v / c.sectors.len() as f64;
            }
        }
        let carriage = d
            .sector_inputs
            .iter()
            .map(|(_, r)| {
                r.iter()
                    .filter(|(g, _)| plan::carriage(g))
                    .map(|(_, v)| v)
                    .sum::<f64>()
            })
            .sum::<f64>()
            / c.sectors.len() as f64;
        for (g, v) in plan::CARRIAGE
            .iter()
            .zip([0.40, 0.18, 0.08, 0.14, 0.08, 0.12])
        {
            *root.entry((*g).into()).or_default() += total * carriage * v;
        }
        for g in ["CRSTORE", "CRPAY", "CRDATA", "CRGRID"] {
            root.entry(g.into()).or_insert(total * 0.001);
        }
        let mut old = root.clone();
        // A bounded reference calculation, using the unchanged 80% variable /
        // 50% input cost share. No world steps, purchases or earnings occur.
        for _ in 0..16 {
            let mut next = root.clone();
            for (g, value) in &old {
                let sector = c.sectors.iter().find(|s| c.sector_outputs[*s].contains(g));
                let r = plan::recipe(
                    &BTreeMap::from([(g.clone(), 1.)]),
                    sector.map_or("", String::as_str),
                );
                let sum = r.values().sum::<f64>();
                if sum > 0. {
                    for (i, v) in r {
                        *next.entry(i).or_default() += value * 0.8 * 0.5 * v / sum;
                    }
                }
            }
            old = next;
        }
        old.retain(|_, v| *v > 0.);
        old
    })
}
pub fn mix(sector: &str, land: &str) -> BTreeMap<String, f64> {
    let c = crate::companies::catalog();
    let mut values = BTreeMap::new();
    if let Some(allowed) = c.sector_outputs.get(sector) {
        for g in allowed {
            if g == "FISH" && crate::countries::reference(land).is_some_and(|r| !r.coastal) {
                continue;
            }
            if let Some(w) = weights().get(g) {
                let providers = c
                    .sector_outputs
                    .values()
                    .filter(|v| v.contains(g))
                    .count()
                    .max(1);
                values.insert(g.clone(), w / providers as f64);
            }
        }
    }
    let sum = values.values().sum::<f64>();
    if sum > 0. {
        for v in values.values_mut() {
            *v = (*v / sum).max(0.01);
        }
        let sum = values.values().sum::<f64>();
        for v in values.values_mut() {
            *v /= sum;
        }
    }
    values
}
pub fn sector_weight(sector: &str) -> f64 {
    let c = crate::companies::catalog();
    let ps = c.profiles.get(sector).unwrap_or(&c.default_profile).ps;
    let raw = c
        .sector_outputs
        .get(sector)
        .into_iter()
        .flatten()
        .map(|g| {
            weights().get(g).copied().unwrap_or(0.)
                / c.sector_outputs
                    .values()
                    .filter(|v| v.contains(g))
                    .count()
                    .max(1) as f64
        })
        .sum::<f64>()
        * ps;
    let average = weights().values().sum::<f64>() / c.sectors.len() as f64;
    (raw / average.max(1e-12)).sqrt().clamp(0.5, 2.)
}
fn capital(f: &FinanceOpening, i: usize) -> f64 {
    let c = &f.market.companies[i];
    let m = &f
        .opening
        .countries
        .iter()
        .find(|r| r.country == c.asset.land)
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
        .find(|(s, _)| *s == c.asset.branche)
        .map_or(1., |(_, v)| *v);
    c.asset.production.production_capacity
        * focus
        * (1.05 - crate::ratings::default_probability(Some(&m.rating)) * 0.75).clamp(0.72, 1.08)
}
fn coordinate(f: &mut FinanceOpening) -> BTreeMap<String, f64> {
    let ks: Vec<_> = (0..f.market.companies.len())
        .map(|i| capital(f, i))
        .collect();
    let mut normal = BTreeMap::<String, f64>::new();
    let mut groups = BTreeMap::<(String, String), Vec<usize>>::new();
    for (i, c) in f.market.companies.iter().enumerate() {
        if c.asset.branche == "Finanzen" {
            for (g, v) in &c.asset.production.output_mix.0 {
                *normal.entry(g.clone()).or_default() += ks[i] * v;
            }
            continue;
        }
        groups
            .entry((c.asset.land.clone(), c.asset.branche.clone()))
            .or_default()
            .push(i);
        for (g, v) in mix(&c.asset.branche, &c.asset.land) {
            *normal.entry(g).or_default() += ks[i] * v;
        }
    }
    for (_, mut indices) in groups {
        indices.sort_by(|a, b| {
            ks[*b].total_cmp(&ks[*a]).then_with(|| {
                f.market.companies[*a]
                    .ticker
                    .cmp(&f.market.companies[*b].ticker)
            })
        });
        let mut remaining = BTreeMap::<String, f64>::new();
        for i in &indices {
            let c = &f.market.companies[*i];
            for (g, v) in mix(&c.asset.branche, &c.asset.land) {
                *remaining.entry(g).or_default() += ks[*i] * v;
            }
        }
        for i in indices {
            let c = &f.market.companies[i];
            let allowed = mix(&c.asset.branche, &c.asset.land);
            let mut rest = ks[i];
            let mut chosen = BTreeMap::<String, f64>::new();
            for slot in 0..3 {
                let Some(g) = allowed
                    .keys()
                    .filter(|g| !chosen.contains_key(*g))
                    .max_by(|a, b| {
                        let score = |g: &str| {
                            remaining.get(g).copied().unwrap_or(0.)
                                * (0.98
                                    + 0.04
                                        * crate::companies::stable_unit_interval(&format!(
                                            "w25:{}:{g}",
                                            c.ticker
                                        )))
                        };
                        score(a).total_cmp(&score(b)).then_with(|| a.cmp(b))
                    })
                    .cloned()
                else {
                    break;
                };
                let q = if slot == 2 {
                    rest
                } else {
                    rest.min(remaining.get(&g).copied().unwrap_or(0.).max(0.))
                };
                if q <= 1e-12 {
                    break;
                }
                *remaining.entry(g.clone()).or_default() -= q;
                chosen.insert(g, q / ks[i].max(1e-12));
                rest -= q;
                if rest <= 1e-10 * ks[i].max(1.) {
                    break;
                }
            }
            if chosen.is_empty() {
                chosen = allowed;
                rest = 0.;
            }
            if rest > 1e-10 * ks[i].max(1.) {
                if let Some((g, _)) = chosen.iter().next() {
                    let g = g.clone();
                    *chosen.get_mut(&g).unwrap() += rest / ks[i].max(1e-12);
                }
            }
            let sum = chosen.values().sum::<f64>();
            for v in chosen.values_mut() {
                *v /= sum;
            }
            f.market.companies[i].asset.production.output_mix.0 = chosen.into_iter().collect();
        }
    }
    // Cover required goods with existing eligible capital. Never install a
    // tiny first-country fallback and then use it as the global unit divisor.
    let codes: Vec<_> = weights().keys().cloned().collect();
    for g in codes {
        let actual = f
            .market
            .companies
            .iter()
            .enumerate()
            .map(|(i, c)| {
                ks[i]
                    * c.asset
                        .production
                        .output_mix
                        .0
                        .iter()
                        .find(|(code, _)| *code == g)
                        .map_or(0., |(_, v)| *v)
            })
            .sum::<f64>();
        if actual > 0. || f.market.cryptos.iter().any(|c| c.asset.service_code == g) {
            continue;
        }
        let eligible = (0..f.market.companies.len())
            .filter(|i| {
                mix(
                    &f.market.companies[*i].asset.branche,
                    &f.market.companies[*i].asset.land,
                )
                .contains_key(&g)
            })
            .max_by(|a, b| ks[*a].total_cmp(&ks[*b]));
        if let Some(i) = eligible {
            let share =
                (normal.get(&g).copied().unwrap_or(0.) / ks[i].max(1e-12)).clamp(0.05, 0.40);
            let c = &mut f.market.companies[i].asset;
            for (_, v) in &mut c.production.output_mix.0 {
                *v *= 1. - share;
            }
            c.production.output_mix.0.push((g, share));
        }
    }
    let mut actual = BTreeMap::<String, f64>::new();
    for (i, c) in f.market.companies.iter_mut().enumerate() {
        plan::refocus(&mut c.asset);
        for (g, v) in &c.asset.production.output_mix.0 {
            *actual.entry(g.clone()).or_default() += ks[i] * v;
        }
    }
    for (g, v) in actual {
        let n = normal.entry(g).or_default();
        *n = n.max(v);
    }
    for c in &f.market.cryptos {
        *normal.entry(c.asset.service_code.clone()).or_default() +=
            c.asset.network_capacity.max(1.)
                * (c.asset.network_utilization.max(0.05) + 0.25).clamp(0.25, 1.2);
    }
    normal
}
pub fn initialize(f: &mut FinanceOpening, date: NaiveDate) {
    let normal = coordinate(f);
    crate::energy::set_reference_mix(f);
    let prices = plan::quotes(f);
    let catalog = crate::world_catalog::catalog();
    let consumers = f
        .opening
        .countries
        .iter()
        .map(|c| crate::households::demand_weight(&c.values))
        .sum::<f64>()
        / 1_000_000.;
    let household: BTreeMap<String, f64> = prices
        .keys()
        .map(|g| {
            let w = if catalog.commodity_consumer_weights.contains_key(g) {
                catalog.commodity_consumer_weights[g]
            } else {
                crate::real_economy::value(&catalog.consumer_basket, g)
                    * (0.92
                        + crate::companies::stable_unit_interval(&format!("{g}:texture")) * 0.18)
            };
            (g.clone(), consumers * w)
        })
        .collect();
    // Normal quantity references follow final use through the same recipes.
    // Giving every intermediate a separate nominal budget would count the
    // chain repeatedly and leave most installed capacity without final buyers.
    let total = household.values().sum::<f64>();
    let mut investment_reference: BTreeMap<String, f64> =
        plan::CAPITAL.iter().map(|g| (g.to_string(), 0.)).collect();
    for sector in &crate::companies::catalog().sectors {
        for (g, v) in crate::energy::reference_basket(f,sector) {
            *investment_reference.get_mut(g).unwrap() +=
                total * crate::funded_companies::WEAR * 12. * v
                    / crate::companies::catalog().sectors.len() as f64;
        }
    }
    let carriage_share = catalog
        .sector_inputs
        .iter()
        .map(|(_, r)| {
            r.iter()
                .filter(|(g, _)| plan::carriage(g))
                .map(|(_, v)| v)
                .sum::<f64>()
        })
        .sum::<f64>()
        / catalog.sector_inputs.len() as f64;
    let carriage_reference: BTreeMap<_, _> = plan::CARRIAGE
        .iter()
        .zip([0.40, 0.18, 0.08, 0.14, 0.08, 0.12])
        .map(|(g, w)| (g.to_string(), total * carriage_share * w))
        .collect();
    let mut roots = household.clone();
    for (g, v) in investment_reference.iter().chain(carriage_reference.iter()) {
        *roots.entry(g.clone()).or_default() += v;
    }
    for network in &f.market.cryptos {
        let g = &network.asset.service_code;
        roots.insert(g.clone(), crate::goods_opening::initial_demand(g));
    }
    let mut projected = roots.clone();
    for _ in 0..16 {
        let mut next = roots.clone();
        for (g, q) in &projected {
            let c = crate::companies::catalog();
            let sector = c.sectors.iter().find(|s| c.sector_outputs[*s].contains(g));
            let needs = crate::energy::reference_recipe(f,
                &BTreeMap::from([(g.clone(), 1.)]),sector.map_or("",String::as_str));
            let sum = needs.values().sum::<f64>();
            if sum > 0. {
                for (i, v) in needs {
                    *next.entry(i).or_default() += q * 0.8 * 0.5 * v / if g=="ELC" && f.opening.energy.is_some(){1.}else{sum};
                }
            }
        }
        projected = next;
    }
    let initial_capacity: BTreeMap<_, _> = prices
        .keys()
        .map(|g| (g.clone(), projected.get(g).copied().unwrap_or(0.)))
        .collect();
    let operating_reference: BTreeMap<_, _> = prices
        .keys()
        .map(|g| {
            (
                g.clone(),
                (initial_capacity[g] - roots.get(g).copied().unwrap_or(0.)).max(0.),
            )
        })
        .collect();
    let normal_capital = prices
        .keys()
        .map(|g| (g.clone(), normal.get(g).copied().unwrap_or(0.)))
        .collect();
    let mut money = BTreeMap::<String, f64>::new();
    for c in &f.market.companies {
        for (g, v) in crate::energy::basket(f,&c.asset.land,&c.asset.branche) {
            *money.entry(g.into()).or_default() += c.asset.revenue.max(0.)
                * crate::funded_companies::WEAR
                / plan::fx(f, &c.asset.land)
                / 30.
                * v;
        }
    }
    let average = money.values().sum::<f64>() / plan::CAPITAL.len() as f64;
    let investment_units = investment_reference
        .iter()
        .map(|(g, q)| {
            (
                g.clone(),
                q / money
                    .get(g)
                    .copied()
                    .filter(|v| *v > 0.)
                    .unwrap_or(average)
                    .max(1e-12),
            )
        })
        .collect();
    let movement = plan::moved(f);
    let total = movement.values().sum::<f64>().max(1e-12);
    let carriage_units = carriage_reference
        .iter()
        .map(|(g, q)| (g.clone(), q / total))
        .collect();
    f.opening.demand_planning = Some(plan::State {
        version: 5,
        day: None,
        loads: BTreeMap::new(),
        capacity: BTreeMap::new(),
        initial_capacity,
        operating_reference,
        normal_capital,
        investment_units,
        prices,
        carriage_units,
        moved: movement,
        investment_date: None,
        investments: BTreeMap::new(),
        input_gap: BTreeMap::new(),
        fuel_need: BTreeMap::new(),
    });
    crate::regional_supply::initialize(f, date);
    // Refresh the actual opening without recalculating any unit reference.
    {
        let p = f.opening.demand_planning.as_mut().unwrap();
        let total = p.moved.values().sum::<f64>().max(1e-12);
        for (g, q) in &carriage_reference {
            p.carriage_units.insert(g.clone(), q / total);
        }
        p.day = None;
    }
    crate::regional_supply::produce(f, date, &mut vec![], true);
    let mixes = f
        .market
        .companies
        .iter()
        .map(|c| c.asset.production.output_mix.clone())
        .collect::<Vec<_>>();
    crate::country_trade::update(f, &mixes, date, &mut vec![]);
    // W49: the final balancing pass can change measured movement. Anchor
    // exactly once to that final opening, not the earlier provisional total.
    // The existing normal transport reference and installed capital stay put.
    let final_movement=plan::moved(f);
    let final_total=final_movement.values().sum::<f64>().max(1e-12);
    {
        let p=f.opening.demand_planning.as_mut().unwrap();
        p.carriage_units=carriage_reference.iter().map(|(g,q)|(g.clone(),q/final_total)).collect();
    }
    // All preliminary startup passes are now complete. Their inherited V1
    // inventories/price pressure are not observations from a running economy.
    let label=crate::daily::date_label(date).into();
    for r in &mut f.opening.commodities {
        crate::real_economy::coherent_opening(r.asset.quantities.as_mut().unwrap(),&r.ticker,&label);
    }
    for r in &mut f.opening.products {
        crate::real_economy::coherent_opening(&mut r.asset.quantities,&r.code,&label);
    }
    let prices=plan::quotes(f);
    f.opening.demand_planning.as_mut().unwrap().prices=prices;
    plan::finish(f, date);
    f.opening.demand_planning.as_mut().unwrap().day = None;
}
pub fn rebalance(f: &mut FinanceOpening) {
    let Some(p) = f.opening.demand_planning.as_ref() else {
        return;
    };
    let units = f
        .opening
        .regional_trade
        .as_ref()
        .unwrap()
        .supply_units
        .clone();
    let mut available = p.capacity.clone();
    let targets: BTreeMap<_, _> = p
        .initial_capacity
        .keys()
        .map(|g| {
            let d = crate::real_economy::quantity(f, g).map_or(0., |q| q.demand);
            // Retain useful latent equipment capacity; no order or output floor.
            (
                g.clone(),
                1.05 * d.max(if plan::capital(g) {
                    p.initial_capacity[g]
                } else {
                    0.
                }),
            )
        })
        .collect();
    let mut order: Vec<_> = (0..f.market.companies.len()).collect();
    order.sort_by(|a, b| {
        f.market.companies[*a]
            .ticker
            .cmp(&f.market.companies[*b].ticker)
    });
    for i in order {
        if f.market.companies[i].asset.branche == "Finanzen" || f.market.companies[i].asset.funded.as_ref().is_some_and(|s|s.property.is_some()) {
            continue;
        }
        let k = capital(f, i);
        if k <= 0. {
            continue;
        }
        let a = &f.market.companies[i].asset;
        let allowed = mix(&a.branche, &a.land);
        let target = allowed
            .keys()
            .filter(|g| {
                !(g.as_str()=="REAL" && f.opening.property.is_some()) && units.get(*g).is_some_and(|u| *u > 0.)
                    && targets.get(*g).copied().unwrap_or(0.)
                        > available.get(*g).copied().unwrap_or(0.)
            })
            .max_by(|a, b| {
                let score = |g: &str| {
                    (targets[g] - available.get(g).copied().unwrap_or(0.)) / targets[g].max(1e-12)
                        * (0.98
                            + 0.04
                                * crate::companies::stable_unit_interval(&format!(
                                    "w25:{}:{g}",
                                    f.market.companies[i].ticker
                                )))
                };
                score(a).total_cmp(&score(b))
            })
            .cloned();
        let Some(target) = target else { continue };
        let donor = a
            .production
            .output_mix
            .0
            .iter()
            .filter(|(g, v)| {
                *g != target
                    && *v > 0.
                    && available.get(g).copied().unwrap_or(0.)
                        > targets.get(g).copied().unwrap_or(0.)
            })
            .max_by(|a, b| {
                let score = |g: &str| {
                    (available[g] - targets.get(g).copied().unwrap_or(0.)) / available[g].max(1e-12)
                };
                score(&a.0).total_cmp(&score(&b.0))
            })
            .map(|(g, v)| (g.clone(), *v));
        let Some((donor, share)) = donor else {
            continue;
        };
        let delta = 0.01_f64
            .min(share)
            .min(
                (targets[&target] - available.get(&target).copied().unwrap_or(0.))
                    / (k * units[&target]),
            )
            .min(
                (available[&donor] - targets.get(&donor).copied().unwrap_or(0.))
                    / (k * units[&donor]),
            );
        if delta <= 1e-12 {
            continue;
        }
        let a = &mut f.market.companies[i].asset;
        for (g, v) in &mut a.production.output_mix.0 {
            if *g == donor {
                *v -= delta;
            }
        }
        if let Some((_, v)) = a
            .production
            .output_mix
            .0
            .iter_mut()
            .find(|(g, _)| *g == target)
        {
            *v += delta;
        } else {
            a.production.output_mix.0.push((target.clone(), delta));
        }
        a.production.output_mix.0.retain(|(_, v)| *v > 1e-12);
        plan::refocus(a);
        *available.entry(donor.clone()).or_default() -= k * delta * units[&donor];
        *available.entry(target.clone()).or_default() += k * delta * units[&target];
    }
}
