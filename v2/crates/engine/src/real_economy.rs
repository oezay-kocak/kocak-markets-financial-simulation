//! V1 aggregate production: startup passes and existing daily/monthly updates.
use crate::{
    companies::{self, OutputMix},
    finance_opening::FinanceOpening,
    goods_opening::{initial_demand, initial_inventories, initial_supply},
    opening_catalog,
    real_state::{CompanyActivity, CountryActivity, MarketQuantity, append_shared as append},
    world_catalog::{self, Numbers},
};

pub(crate) fn value(values: &Numbers, key: &str) -> f64 {
    values
        .iter()
        .find(|(k, _)| k == key)
        .map_or(0.0, |(_, v)| *v)
}
pub(crate) fn add(values: &mut Numbers, key: &str, amount: f64) {
    if let Some((_, v)) = values.iter_mut().find(|(k, _)| k == key) {
        *v += amount;
    } else {
        values.push((key.into(), amount));
    }
}
// Ordered values remain authoritative. Positions accelerate only lookup, never
// iteration or the sequence of additions. No entries survive a production pass.
struct OrderedTotals {
    values: Numbers,
    positions: std::collections::HashMap<String,usize>,
    counts: std::collections::HashMap<String,usize>,
    indexed: bool,
}
#[cfg(test)]
mod p46_tests {
    use super::*;
    #[test]
    fn p46_totals_and_production_keep_order_rounding_and_original_lookup() {
        let mut old=OrderedTotals::new(false);let mut fast=OrderedTotals::new(true);
        for i in 0..2000 {
            let key=format!("Ω{}{}",i%67,if i%3==0 {":count"} else {""});
            let amount=match i%5 {0=>1e100,1=>-1e100,2=>-0.0,_=>0.010000000000000002};
            old.add(&key,amount);fast.add(&key,amount);old.count(&key);fast.count(&key);
            assert_eq!(old.values.len(),fast.values.len());
            for ((a,x),(b,y)) in old.values.iter().zip(&fast.values) {assert_eq!(a,b);assert_eq!(x.to_bits(),y.to_bits());}
        }
        let mut original=crate::world_start::initialize_genesis(Default::default()).unwrap().finance;
        let mut fast=original.clone();
        for (day,monthly) in [(14,false),(15,true),(16,false)] {
            let date=chrono::NaiveDate::from_ymd_opt(1990,1,day).unwrap();
            run_mode(&mut original,date,monthly,monthly,&mut vec![],false);
            run_mode(&mut fast,date,monthly,monthly,&mut vec![],true);
            assert_eq!(serde_json::to_vec(&original).unwrap(),serde_json::to_vec(&fast).unwrap());
        }
        let mut indexed=fast.clone();let mixes:Vec<_>=fast.market.companies.iter().map(|c|c.asset.production.output_mix.clone()).collect();
        let label="17.01.1990".into();let lookups=CompanyLookups::new(&indexed.opening);
        company_production(&mut fast.market.companies,&mixes,&fast.opening,true,&label,None,None);
        company_production(&mut indexed.market.companies,&mixes,&indexed.opening,true,&label,None,Some(&lookups));
        assert_eq!(serde_json::to_vec(&fast).unwrap(),serde_json::to_vec(&indexed).unwrap());
        let opening=&mut indexed.opening;let code=opening.commodities[0].ticker.clone();
        opening.commodities[1].ticker=code.clone();opening.commodities[0].asset.quantities=None;opening.products[0].code=code.clone();
        let lookup=CompanyLookups::new(opening);
        for code in [code.as_str(),"missing","FREIGHT"] {
            assert_eq!(serde_json::to_value(opening_quantity(opening,code)).unwrap(),serde_json::to_value(lookup.quantities.get(code).copied().flatten()).unwrap());
        }
    }
}
impl OrderedTotals {
    fn new(indexed: bool) -> Self { Self {values:vec![],positions:Default::default(),counts:Default::default(),indexed} }
    fn add(&mut self, key:&str, amount:f64) {
        if !self.indexed { add(&mut self.values,key,amount); return; }
        if let Some(&index)=self.positions.get(key) {self.values[index].1+=amount;}
        else {self.positions.insert(key.into(),self.values.len());self.values.push((key.into(),amount));}
    }
    fn count(&mut self, key:&str) {
        if !self.indexed {add(&mut self.values,&format!("{key}:count"),1.0);return;}
        if let Some(&index)=self.counts.get(key) {self.values[index].1+=1.0;}
        else {
            let marker=format!("{key}:count");self.add(&marker,1.0);
            self.counts.insert(key.into(),self.positions[&marker]);
        }
    }
    fn get(&self,key:&str)->Option<f64> {
        if self.indexed {self.positions.get(key).map(|&i|self.values[i].1)}
        else {self.values.iter().find(|(k,_)|k==key).map(|(_,v)|*v)}
    }
    fn value(&self,key:&str)->f64 {self.get(key).unwrap_or(0.0)}
    fn count_value(&self,key:&str)->f64 {
        if self.indexed {self.counts.get(key).map_or_else(||self.value(&format!("{key}:count")),|&i|self.values[i].1)}
        else {self.value(&format!("{key}:count"))}
    }
}
pub(crate) fn best(values: &Numbers) -> Option<&str> {
    let mut result: Option<(&str, f64)> = None;
    for (key, v) in values {
        if result.is_none_or(|(_, old)| *v > old) {
            result = Some((key, *v));
        }
    }
    result.map(|(key, _)| key)
}
pub fn quantity<'a>(finance: &'a FinanceOpening, code: &str) -> Option<&'a MarketQuantity> {
    opening_quantity(&finance.opening, code)
}
fn opening_quantity<'a>(opening: &'a crate::opening::OpeningStocks, code: &str) -> Option<&'a MarketQuantity> {
    opening
        .commodities
        .iter()
        .find(|r| r.ticker == code)
        .and_then(|r| r.asset.quantities.as_ref())
        .or_else(|| {
            opening
                .products
                .iter()
                .find(|r| r.code == code)
                .map(|r| &r.asset.quantities)
        })
}
fn availability(finance: &FinanceOpening, requirements: &Numbers) -> f64 {
    if requirements.is_empty() {
        return 1.0;
    }
    let mut ratios = vec![];
    for (code, required) in requirements {
        let raw = finance
            .opening
            .commodities
            .iter()
            .any(|r| r.ticker == *code);
        let product = finance.opening.products.iter().any(|r| r.code == *code);
        if let Some(q) = quantity(finance, code) {
            ratios.push(((q.supply + q.inventories * 0.35) / required.max(1.0)).clamp(0.15, 1.25));
        } else if raw || product {
            ratios.push(((100.0 + 100.0 * 0.35) / required.max(1.0)).clamp(0.15, 1.25));
        } else {
            ratios.push(0.90);
        }
    }
    (crate::python_numeric::sum(ratios) / requirements.len() as f64).min(1.15)
}
pub(crate) fn buffered(previous: f64, supply: f64, demand: f64) -> f64 {
    let gap = supply - demand;
    if gap < 0.0 {
        (previous - (previous * 0.45).min(gap.abs() * 0.70)).max(1.0)
    } else {
        (previous + (gap * 0.55).min((demand * 1.8 - previous).max(0.0))).max(1.0)
    }
}
/// W43: delivery flows and services have no physical inventory. CLEAN and CARE
/// are cleaning/personal-care PRODUCTS in the catalog, so remain stockable.
pub(crate) fn stockable(code: &str) -> bool {
    !matches!(code, "ELC"|"HEAT"|"SDIG"|"HLTH"|"SOFT"|"CLOUD"|"PLAT"|"REAL"
        |"FREIGHT"|"MOB"|"FIX"|"DATA"|"LOAN"|"INS"|"ASSETM"|"PAY"
        |"EXCH"|"CUST"|"RISK"|"RATING"|"WATR"|"WASTE"|"SHIP"|"AIRF"
        |"RAIL"|"PORT"|"WARE"|"RND"|"EDU"|"IP"|"CYBR"
        |"CRSTORE"|"CRPAY"|"CRDATA"|"CRGRID")
}
/// Statistical buffer only: it neither supplies trade nor creates sales/cash.
/// Unlike the V1 helper, no absolute one-unit stock in a rescaled tiny market.
pub(crate) fn coherent_inventory(code: &str, previous: f64, supply: f64, demand: f64) -> f64 {
    if !stockable(code) { return 0.; }
    let gap = supply - demand;
    if gap < 0. {
        (previous - (previous * 0.45).min(-gap * 0.70)).max(0.)
    } else {
        (previous + (gap * 0.55).min((demand * 1.8 - previous).max(0.))).max(0.)
    }
}
/// Call once after the final opening quantities, before fixed money/price
/// anchors. Reuse the catalog's bounded coverage, never its absolute V1 units.
pub(crate) fn coherent_opening(q: &mut MarketQuantity, code: &str, label: &crate::history_text::HistoryText) {
    let cover=(initial_inventories(code)/initial_demand(code)).clamp(0.18,1.8);
    q.inventories=if stockable(code) {q.demand*cover} else {0.};
    q.previous_production=Some(q.supply); q.previous_supply=Some(q.supply);
    q.previous_demand=Some(q.demand); q.previous_inventories=Some(q.inventories);
    q.production_change=Some(0.); q.supply_change=0.; q.demand_change=0.; q.inventories_change=0.;
    q.price_pressure=0.; q.previous_price_pressure=0.;
    q.price_index=100.; q.previous_price_index=Some(100.);
    for (key,v) in [("inventory_history",q.inventories),("price_pressure_history",0.),("price_index_history",100.)] {
        crate::regional_supply::record(q.histories.entry(key.into()).or_default(),v,label);
    }
}
fn smooth(previous: f64, target: f64, shock: bool) -> f64 {
    let p = previous.max(1.0);
    let t = target.max(1.0);
    let step = if shock { 0.16 } else { 0.055 };
    let capped = p * (1.0 + ((t - p) / p).clamp(-step, step));
    p + (capped - p) * if shock { 0.72 } else { 0.34 }
}

#[cfg(test)]
mod w43_tests {
    use super::*;
    fn tick(q:&mut MarketQuantity,code:&str,s:f64,d:f64) {
        let stock=coherent_inventory(code,q.inventories,s,d);
        set_balance(q,code,q.supply,q.demand,q.inventories,s,d,stock,&"02.01.1990".into(),false,true,true);
    }
    #[test]
    fn w43_balanced_and_planned_buffer_have_no_forced_price_drift() {
        for scale in [0.001,1.,1000.] {
            for ratio in [1.,1.05] {
                let mut q=MarketQuantity::new(scale*ratio,scale,scale*48.57);
                for _ in 0..365 {tick(&mut q,"FUEL",scale*ratio,scale);}
                assert!((q.price_index-100.).abs()<1e-9);
                assert!(q.price_pressure.abs()<1e-12);
            }
        }
    }
    #[test]
    fn w43_real_shortage_and_unwanted_surplus_still_move_prices() {
        for scale in [0.001,1000.] {
            let mut scarce=MarketQuantity::new(scale*0.7,scale,scale);
            let mut excess=MarketQuantity::new(scale*1.3,scale,scale);
            for _ in 0..30 {tick(&mut scarce,"CHEM",scale*0.7,scale);tick(&mut excess,"CHEM",scale*1.3,scale);}
            assert!(scarce.price_index>100.);assert!(excess.price_index<100.);
            assert!((scarce.shortage-0.3).abs()<1e-10);
        }
    }
    #[test]
    fn w43_opening_and_nonstock_flows_have_consistent_units() {
        for code in ["PORT","WARE","HEAT","ELC","SOFT","LOAN","WASTE","CRDATA","FUEL","CLEAN","CARE"] {
            for demand in [0.,0.001,1000.] {
                let mut q=MarketQuantity::new(demand,demand,1e12);q.price_pressure=-0.18;q.price_index=30.;
                coherent_opening(&mut q,code,&"01.01.1990".into());
                assert_eq!(q.price_index,100.);assert_eq!(q.price_pressure,0.);
                assert!(q.inventories<=1.8*demand+1e-12);
                if !stockable(code) {assert_eq!(q.inventories,0.);}
                tick(&mut q,code,demand,demand);assert_eq!(q.price_index,100.);
                if !stockable(code) {assert_eq!(q.inventories,0.);}
            }
        }
        assert!(stockable("CLEAN")&&stockable("CARE")&&stockable("FUEL"));
    }
}
pub(crate) fn set_balance(
    q: &mut MarketQuantity,
    code: &str,
    previous_supply: f64,
    previous_demand: f64,
    previous_inventory: f64,
    mut supply: f64,
    mut demand: f64,
    mut inventories: f64,
    label: &crate::history_text::HistoryText,
    shock: bool,
    exact_quantities: bool,
    coherent: bool,
) {
    let pressure = q.price_pressure;
    let first = q.histories.get("supply_history").is_none_or(|h| h.is_empty())
        && q.histories.get("demand_history").is_none_or(|h| h.is_empty());
    let (old_supply, old_demand, old_inventory) = if first {
        (supply, demand, inventories)
    } else {
        if !exact_quantities {
            supply = smooth(previous_supply, supply, shock);
            demand = smooth(previous_demand, demand, shock);
            inventories = smooth(previous_inventory, inventories, shock);
        }
        (previous_supply, previous_demand, previous_inventory)
    };
    let denominator=demand.max(if coherent {1e-12} else {1.});
    let shortage = (demand - supply).max(0.0) / denominator;
    let surplus = (supply - demand).max(0.0) / denominator;
    let cover = inventories / demand.max(1.0);
    q.previous_production = Some(old_supply);
    q.previous_supply = Some(old_supply);
    q.previous_demand = Some(old_demand);
    q.previous_inventories = Some(old_inventory);
    q.previous_price_pressure = pressure;
    q.production = Some(supply);
    q.supply = supply;
    q.demand = demand;
    q.inventories = inventories;
    q.shortage = shortage;
    q.surplus = surplus;
    q.imbalance = shortage - surplus;
    let change = ((supply - old_supply) / old_supply.max(1e-12)).clamp(-0.18, 0.18);
    q.production_change = Some(change);
    q.supply_change = change;
    q.demand_change = ((demand - old_demand) / old_demand.max(1e-12)).clamp(-0.18, 0.18);
    q.inventories_change = ((inventories - old_inventory) / old_inventory.max(1e-12)).clamp(-0.22, 0.22);
    let profile = opening_catalog::catalog().balance_profile(code);
    // A statistical buffer that cannot deliver goods must not depress prices
    // as if its units were saleable stock. The demand plan deliberately keeps
    // 5% headroom; only excess beyond that is an unwanted supply surplus.
    let price_surplus=if coherent {(surplus-0.05).max(0.)} else {surplus};
    let stock_pressure=if coherent {0.} else {-(cover-2.).max(0.)*0.045+(0.45-cover).max(0.)*0.035};
    let raw = (shortage * 0.45 - price_surplus * 0.28 + q.demand_change * 0.18
        + stock_pressure)
        * profile.pressure_multiplier;
    q.price_pressure = (pressure * 0.82 + raw * 0.18).clamp(-0.18, 0.55);
    let previous_index = q.price_index.max(1.0);
    let index_return = (q.price_pressure * 0.020 + q.demand_change * 0.010
        - if coherent {0.} else {q.inventories_change * 0.005})
        .clamp(-0.020, 0.030);
    q.previous_price_index = Some(previous_index);
    q.price_index = (previous_index * (1.0 + index_return)).max(1.0);
    q.code = Some(code.into());
    for (key, v) in [
        ("supply_history", supply),
        ("demand_history", demand),
        ("inventory_history", inventories),
        ("shortage_history", shortage * 100.0),
        ("surplus_history", surplus * 100.0),
        ("imbalance_history", (shortage - surplus) * 100.0),
        ("price_pressure_history", q.price_pressure * 100.0),
        ("price_index_history", q.price_index),
    ] {
        if exact_quantities {crate::regional_supply::record(q.histories.entry(key.into()).or_default(),v,label);} else {append(q.histories.entry(key.into()).or_default(), v, &label);}
    }
}
fn sector_multiplier(sector: &str) -> f64 {
    let key = if [
        "Stromerzeuger",
        "Gesundheit",
        "Landwirtschaft",
        "Telekommunikation",
    ]
    .contains(&sector)
    {
        "essential"
    } else if ["Technologie", "Verteidigung", "Automobil"].contains(&sector) {
        "cyclical"
    } else if ["Konsumgüter", "Finanzen"].contains(&sector) {
        "discretionary"
    } else {
        "industrial"
    };
    opening_catalog::catalog().balance_profiles[key].capacity_multiplier
}
pub(crate) fn opportunity(finance: &FinanceOpening, code: &str) -> f64 { opening_opportunity(&finance.opening, code) }
fn opening_opportunity(opening: &crate::opening::OpeningStocks, code: &str) -> f64 {
    opening_quantity(opening, code).map_or(0.0, |q| {
        (q.shortage * 0.65
            + q.price_pressure * 0.35
            + (q.demand / q.supply.max(1.0) - 1.0).max(0.0) * 0.08)
            .clamp(0.0, 1.5)
    })
}
fn rebalanced_mix(opening: &crate::opening::OpeningStocks, sector: &str, mix: &OutputMix) -> Option<OutputMix> {
    let allowed = companies::catalog().sector_outputs.get(sector)?;
    let scores: Numbers = allowed
        .iter()
        .map(|code| (code.clone(), opening_opportunity(opening, code)))
        .collect();
    rebalanced_scored_mix(&scores,mix)
}
fn rebalanced_scored_mix(scores: &Numbers, mix: &OutputMix) -> Option<OutputMix> {
    let target = best(&scores)?;
    let mut next = mix.0.clone();
    let mut changed = false;
    if !next.iter().any(|(code, _)| code == target)
        && next.len() < 3
        && value(&scores, target) > 0.25
    {
        let mut donor = 0;
        for i in 1..next.len() {
            if next[i].1 < next[donor].1 {
                donor = i;
            }
        }
        let shift = (next[donor].1 - 0.12).max(0.0).min(0.08);
        if shift > 0.0 {
            next[donor].1 -= shift;
            next.push((target.into(), shift));
            changed = true;
        }
    } else {
        let mut donor = 0;
        for i in 1..next.len() {
            if value(&scores, &next[i].0) < value(&scores, &next[donor].0) {
                donor = i;
            }
        }
        if target != next[donor].0 && value(&scores, target) > value(&scores, &next[donor].0) + 0.10
        {
            let shift = (next[donor].1 - 0.10).max(0.0).min(0.045);
            if shift > 0.0 {
                next[donor].1 -= shift;
                add(&mut next, target, shift);
                changed = true;
            }
        }
    }
    if !changed {
        return None;
    }
    next.retain(|(code, share)| !code.is_empty() && *share > 0.001);
    let total = crate::python_numeric::sum(next.iter().map(|(_, v)| v.max(0.0)));
    for (_, share) in &mut next {
        *share = share.max(0.0) / total;
    }
    Some(OutputMix(next))
}

fn rebalance_country_profiles(finance: &mut FinanceOpening, date: chrono::NaiveDate) {
    use chrono::Datelike;
    for country in &mut finance.opening.countries {
        let a = country.values.activity.as_mut().map(|a|a.make_mut()).unwrap();
        if date.year() - a.economic_profile.last_rebalanced_year < 5 {
            continue;
        }
        let winning = a.main_sector.clone();
        let focus = &mut a.economic_profile.sector_focus.0;
        if !winning.is_empty() {
            if let Some((_, v)) = focus.iter_mut().find(|(k, _)| *k == winning) {
                // Real-country focus is a relative allocation and can already
                // exceed the older soft ceiling. A positive review must never
                // cut an existing specialization down to that ceiling.
                *v = (*v + 0.08).min((*v).max(1.38));
            } else {
                focus.push((winning.clone(), 1.08));
            }
        }
        let mut weakest = 0;
        for i in 1..focus.len() {
            if focus[i].1 < focus[weakest].1 {
                weakest = i;
            }
        }
        let losing = focus.get(weakest).map_or(String::new(), |(k, _)| k.clone());
        if losing != winning && !losing.is_empty() {
            // Likewise, weakening a small allocation must not raise it to the
            // legacy floor and manufacture effective production capacity.
            let old = focus[weakest].1;
            focus[weakest].1 = (old - 0.05).max(old.min(1.02));
        }
        let mut products = vec![];
        for (sector, _) in focus.iter() {
            if let Some(outputs) = companies::catalog().sector_outputs.get(sector) {
                for code in outputs.iter().take(3) {
                    if !products.iter().any(|(k, _)| k == code) {
                        products.push((code.clone(), 1.10));
                    }
                }
            }
        }
        a.economic_profile.product_focus = OutputMix(products);
        a.economic_profile.last_rebalanced_year = date.year();
        if !winning.is_empty() {
            a.profile_change_news = Some(
                serde_json::json!({"year":date.year(),"gaining_sector":winning,"losing_sector":if losing==winning{""}else{&losing}}),
            );
        }
    }
}

pub fn production_step(finance: &mut FinanceOpening) {
    run(
        finance,
        chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap(),
        false,
        true,
        &mut vec![],
    );
}
pub fn update(
    finance: &mut FinanceOpening,
    date: chrono::NaiveDate,
    monthly: bool,
    shocks: &mut Vec<crate::daily_types::Shock>,
) {
    run(finance, date, monthly, monthly, shocks);
}
fn run(
    finance: &mut FinanceOpening,
    date: chrono::NaiveDate,
    advance_population: bool,
    rebalance_outputs: bool,
    shocks: &mut Vec<crate::daily_types::Shock>,
) {
    run_mode(finance,date,advance_population,rebalance_outputs,shocks,crate::daily::prepared_day_lookups());
}
pub(crate) fn profile_stage(timer:&mut Option<std::time::Instant>,stage:&str) {
    if let Some(start)=timer.take() {
        eprintln!("{}",serde_json::json!({"lookup_stage":stage,"ms":start.elapsed().as_secs_f64()*1000.}));
        *timer=Some(std::time::Instant::now());
    }
}
fn run_mode(
    finance: &mut FinanceOpening,
    date: chrono::NaiveDate,
    advance_population: bool,
    rebalance_outputs: bool,
    shocks: &mut Vec<crate::daily_types::Shock>,
    indexed: bool,
) {
    let mut timer=std::env::var_os("KM_LOOKUP_PROFILE").is_some().then(std::time::Instant::now);
    let label: crate::history_text::HistoryText = crate::daily::date_label(date).into();
    let shock_mode = finance.opening.status.aktives_event.is_some();
    let data = world_catalog::catalog();
    let definitions = opening_catalog::catalog();
    for country in &mut finance.opening.countries {
        if country.values.activity.is_none() {
            country.values.activity = Some(CountryActivity::new(&country.country).into());
        }
    }
    if advance_population {
        crate::society_start::advance_population(finance, date);
    }
    let mut capacities = OrderedTotals::new(indexed);
    let mut sector_activity = vec![];
    for company in &mut finance.market.companies {
        let target=crate::worldstart::target_capacity(company);
        let floor=crate::worldstart::capacity_floor(company);
        let asset = &mut company.asset;
        let margin = 1.0 + asset.fcf_margin.clamp(-0.35, 0.45);
        let base = if asset.production.capacity_per_revenue.is_some(){target}else{(asset.revenue.max(1.0).sqrt() / 95.0 * margin).max(12.0)};
        let capacity = if asset.funded.is_some(){asset.production.production_capacity}else{(asset.production.production_capacity * 0.75 + base * 0.25).max(floor)};
        asset.production.production_capacity = capacity;
        for (code, share) in &asset.production.output_mix.0 {
            capacities.add(code, capacity * share);
            if *share >= 0.05 {
                capacities.count(code);
            }
        }
        let growth = asset.revenue_growth.clamp(-0.08, 0.12);
        add(
            &mut sector_activity,
            &asset.branche,
            capacity
                * (0.45 + asset.production.capacity_utilization * 0.25 + growth.max(0.0) * 1.4),
        );
    }
    for crypto in &mut finance.market.cryptos {
        let asset = &mut crypto.asset;
        let supply = asset.network_capacity.max(1.0)
            * (asset.network_utilization.max(0.05) + 0.25).clamp(0.25, 1.2);
        capacities.add(&asset.service_code, supply);
        capacities.count(&asset.service_code);
        asset.production_capacity = Some(supply);
    }
    profile_stage(&mut timer,"production_capacities");
    if finance.opening.regional_trade.is_some() {
        crate::regional_supply::produce(finance, date, shocks, false);
    } else {
    let total_activity = crate::python_numeric::sum(sector_activity.iter().map(|(_, v)| *v));
    let mut input_demand = vec![];
    for (sector, activity) in &sector_activity {
        if let Some((_, weights)) = data.sector_inputs.iter().find(|(s, _)| s == sector) {
            for (code, w) in weights {
                add(&mut input_demand, code, activity * w);
            }
        }
    }
    let consumer_base=finance.opening.countries.iter().map(|c|crate::households::demand_weight(&c.values)).sum::<f64>()/1_000_000.0;
    let mut primary_usage = vec![];
    let mut product_usage = vec![];
    for index in 0..finance.opening.products.len() {
        let definition = &definitions.products[index];
        let code = &definition.code;
        let previous = &finance.opening.products[index].asset.quantities;
        let (old_supply, old_demand, old_inventory) = (
            previous.supply.max(1.0),
            previous.demand.max(1.0),
            previous.inventories.max(1.0),
        );
        let household=consumer_base*value(&data.consumer_basket,code);
        let mut demand = household;
        if definition.users.iter().any(|u| {
            [
                "alle Branchen",
                "alle produzierenden Branchen",
                "produzierende Branchen",
            ]
            .contains(&u.as_str())
        }) {
            demand += total_activity * 0.020;
        }
        for user in &definition.users {
            demand += value(&sector_activity, user) * 0.085;
        }
        demand += value(&input_demand, code) * 0.38;
        demand = (demand
            * (0.92 + companies::stable_unit_interval(&format!("{code}:texture")) * 0.18))
            .max(initial_demand(code) * 0.28);
        let requirements: Numbers = data
            .recipe_coefficients
            .iter()
            .find(|(c, _)| c == code)
            .unwrap()
            .1
            .iter()
            .map(|(c, w)| (c.clone(), demand * w))
            .collect();
        let input_ratio = availability(finance, &requirements);
        let capacity = (initial_supply(code) * 0.72)
            .max(capacities.value(code))
            .max(demand * 0.88);
        let profile = definitions.balance_profile(code);
        let supply = (capacity * input_ratio).clamp(
            demand * profile.supply_floor,
            demand * profile.supply_ceiling,
        );
        let inventory = buffered(old_inventory, supply, demand);
        let q = &mut finance.opening.products[index].asset.quantities;
        set_balance(
            q,
            code,
            old_supply,
            old_demand,
            old_inventory,
            supply,
            demand,
            inventory,
            &label,
            shock_mode,
            false,
            false,
        );
        q.household_demand=Some((household*(0.92+companies::stable_unit_interval(&format!("{code}:texture"))*0.18)).min(demand));
        q.producer_count = capacities.count_value(code);
        q.input_availability = Some(input_ratio);
        for (input, required) in requirements {
            if finance
                .opening
                .commodities
                .iter()
                .any(|r| r.ticker == input)
            {
                add(&mut primary_usage, &input, required);
            } else if finance.opening.products.iter().any(|r| r.code == input) {
                add(&mut product_usage, &input, required);
            }
        }
    }
    for row in &mut finance.opening.commodities {
        let code = &row.ticker;
        let q = row.asset.quantities.get_or_insert_with(|| {
            let mut q = MarketQuantity::new(
                initial_supply(code),
                initial_demand(code),
                initial_inventories(code),
            );
            q.production = Some(q.supply);
            q
        });
        let (old_supply, old_demand, old_inventory) = (
            q.production.unwrap_or(100.0).max(1.0),
            q.demand.max(1.0),
            q.inventories.max(1.0),
        );
        let mut demand = (value(&primary_usage, code) * 0.55
            + consumer_base * data.commodity_consumer_weights[code])
            .max(18.0);
        let shock=crate::events_daily::multiplier(shocks, "demand", code, date);
        demand *= shock;
        let household=(consumer_base*data.commodity_consumer_weights[code]*shock).min(demand);
        let profile = definitions.balance_profile(code);
        let capacity = capacities.get(code).unwrap_or_else(|| initial_supply(code));
        let mut supply = (initial_supply(code) * 0.76).max(capacity).clamp(
            demand * profile.supply_floor,
            demand * profile.supply_ceiling,
        );
        supply *= crate::events_daily::multiplier(shocks, "supply", code, date);
        let inventory = buffered(old_inventory, supply, demand);
        set_balance(
            q,
            code,
            old_supply,
            old_demand,
            old_inventory,
            supply,
            demand,
            inventory,
            &label,
            shock_mode,
            false,
            false,
        );
        q.household_demand=Some(household);
        q.producer_count = capacities.count_value(code);
        q.extraction_balance = Some(((q.supply - q.demand) / q.demand.max(1.0)).clamp(-3.0, 3.0));
    }
    for (code, usage) in product_usage {
        if let Some(product) = finance.opening.products.iter_mut().find(|p| p.code == code) {
            product.asset.downstream_usage = Some(usage);
        }
    }
    }
    profile_stage(&mut timer,"production_goods");
    let exposure_mixes: Vec<_> = finance
        .market
        .companies
        .iter()
        .map(|c| c.asset.production.output_mix.clone())
        .collect();
    let legacy_rebalance = rebalance_outputs && !crate::demand_planning::enabled(finance);
    update_company_production(&mut finance.market.companies, &exposure_mixes, &finance.opening, legacy_rebalance, &label, crate::daily::parallel_economy());
    profile_stage(&mut timer,"production_companies");
    crate::country_trade::update(finance, &exposure_mixes, date, shocks);
    crate::demand_planning::finish(finance,date);
    if rebalance_outputs {crate::start_calibration::rebalance(finance);}
    profile_stage(&mut timer,"production_trade");
    rebalance_country_profiles(finance, date);
}

struct CompanyLookups<'a> {
    quantities: std::collections::HashMap<&'a str,Option<&'a MarketQuantity>>,
    inputs: std::collections::HashMap<&'static str,Vec<&'static str>>,
}
impl<'a> CompanyLookups<'a> {
    fn new(opening: &'a crate::opening::OpeningStocks) -> Self {
        let mut quantities=std::collections::HashMap::new();
        // The first commodity wins even when its optional quantity is absent;
        // only then may the first product supply the existing fallback.
        for r in &opening.commodities {quantities.entry(r.ticker.as_str()).or_insert(r.asset.quantities.as_ref());}
        for r in &opening.products {
            let value=quantities.entry(r.code.as_str()).or_insert(None);
            if value.is_none() {*value=Some(&r.asset.quantities);}
        }
        let mut inputs=std::collections::HashMap::new();
        for r in &opening_catalog::catalog().products {
            inputs.entry(r.code.as_str()).or_insert_with(||r.inputs.iter().map(|i|world_catalog::normalized_input(i)).collect());
        }
        Self {quantities,inputs}
    }
}
fn company_production(
    company_rows: &mut [companies::ListedCompany],
    exposure_mixes: &[OutputMix],
    opening: &crate::opening::OpeningStocks,
    rebalance_outputs: bool,
    label: &crate::history_text::HistoryText,
    scores: Option<&std::collections::BTreeMap<String,Numbers>>,
    lookups: Option<&CompanyLookups<'_>>,
) {
    let definitions = opening_catalog::catalog();
    for (company, mix) in company_rows.iter_mut().zip(exposure_mixes) {
        let mut utilization = 0.0;
        let mut shortage = 0.0;
        let mut input_ratio = 0.0;
        let mut pricing = 0.0;
        for (code, share) in &mix.0 {
            let q = lookups.map_or_else(||opening_quantity(opening,code),|l|l.quantities.get(code.as_str()).copied().flatten()).expect("V1 company output market");
            utilization += (q.demand.max(1.0) / q.supply.max(1.0)).clamp(0.35, 1.25) * share;
            shortage += q.shortage * share;
            input_ratio += q.input_availability.unwrap_or(1.0) * share;
            pricing += q.price_pressure * share;
        }
        if let Some(r)=company.asset.activity.as_ref().and_then(|a|a.realised.as_ref()) { input_ratio=r.coverage; shortage=1.-r.coverage; }
        let sector = &company.asset.branche;
        let pricing = (pricing - 0.10).clamp(-0.35, 0.45);
        let score = (0.03 + (utilization - 0.70) * 0.35 + pricing * 0.25 - shortage * 0.20
            + (input_ratio - 0.75) * 0.15)
            .clamp(-0.35, 0.35);
        let growth = if shortage > 0.20 {
            ((shortage * 0.13 + (utilization - 0.90).max(0.0) * 0.05)
                * (0.55 + (input_ratio * 0.45).min(0.45))
                * sector_multiplier(sector))
            .min(0.18)
        } else if utilization < 0.50 {
            -0.006
        } else {
            0.005
        };
        let rebalanced = if rebalance_outputs {
            match scores {
                Some(scores)=>scores.get(sector).and_then(|scores|rebalanced_scored_mix(scores,mix)),
                None=>rebalanced_mix(opening, sector, mix),
            }
        } else {
            None
        };
        let asset = &mut company.asset;
        asset.production.capacity_utilization = asset.activity.as_ref().and_then(|a|a.realised.as_ref()).map_or(utilization,|r| (r.outputs.values().sum::<f64>()/r.potential.values().sum::<f64>().max(1e-12)).clamp(0.,1.));
        if asset.funded.is_none(){asset.production.production_capacity =
            (asset.production.production_capacity * (1.0 + growth)).max(if asset.production.capacity_per_revenue.is_some(){1e-9}else{8.0});}
        let capacity = asset.production.production_capacity.max(if asset.production.capacity_per_revenue.is_some(){1e-9}else{1.0});
        let activity = asset.activity.get_or_insert_with(||CompanyActivity::default().into()).make_mut();
        activity.input_availability = input_ratio;
        activity.supply_chain_shortage = shortage;
        activity.production_score = score;
        activity.capacity_growth = asset.funded.as_ref().map_or(growth,|s|s.last.as_ref().map_or(0.,|r|r.capacity_after/r.capacity_before.max(1e-12)-1.));
        if let Some(r)=&activity.realised {
            for (code,h) in &mut activity.company_output_history { if !r.outputs.contains_key(code) { crate::regional_supply::record(&mut h.history,0.,label); } }
            for (code,h) in &mut activity.company_input_history { if !r.inputs.contains_key(code) { crate::regional_supply::record(&mut h.history,0.,label); } }
            for (code,amount) in &r.outputs { crate::regional_supply::record(&mut activity.company_output_history.entry(code.clone()).or_default().history,*amount,label); }
            for (code,amount) in &r.inputs { crate::regional_supply::record(&mut activity.company_input_history.entry(code.clone()).or_default().history,*amount,label); }
        } else {
        let mut input_shares = vec![];
        for (code, share) in &mix.0 {
            append(
                &mut activity
                    .company_output_history
                    .entry(code.clone())
                    .or_default()
                    .history,
                capacity * share,
                &label,
            );
            if let Some(lookups)=lookups {
                if let Some(inputs)=lookups.inputs.get(code.as_str()) {
                    let per_input=share/inputs.len().max(1) as f64;
                    for input in inputs {add(&mut input_shares,input,per_input);}
                }
            } else if let Some(definition) = definitions.products.iter().find(|p| p.code == *code) {
                let per_input = share / definition.inputs.len().max(1) as f64;
                for input in &definition.inputs {
                    add(
                        &mut input_shares,
                        world_catalog::normalized_input(input),
                        per_input,
                    );
                }
            }
        }
        for (code, share) in input_shares {
            append(
                &mut activity
                    .company_input_history
                    .entry(code)
                    .or_default()
                    .history,
                capacity * share,
                &label,
            );
        }
        }
        if let Some(mix) = rebalanced {
            let primary = best(&mix.0).unwrap().to_string();
            asset.production.specialization = primary.clone();
            asset.production.specialization_name = companies::catalog()
                .output_names
                .get(&primary)
                .cloned()
                .unwrap_or_else(|| primary.clone());
            asset.production.production_role =
                if companies::catalog().commodity_codes.contains(&primary) {
                    "extractor"
                } else {
                    "processor"
                }
                .into();
            asset.production.output_mix = mix;
            crate::worldstart::restrict_coastal_output(&asset.land,&asset.branche,&mut asset.production);
        }
    }
}
fn update_company_production(
    company_rows: &mut [companies::ListedCompany],
    exposure_mixes: &[OutputMix],
    opening: &crate::opening::OpeningStocks,
    rebalance_outputs: bool,
    label: &crate::history_text::HistoryText,
    parallel: bool,
) {
    static REFERENCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let prepared=!*REFERENCE.get_or_init(||std::env::var_os("KM_P43_REFERENCE").is_some());
    update_company_production_mode(company_rows,exposure_mixes,opening,rebalance_outputs,label,parallel,prepared)
}
fn update_company_production_mode(
    company_rows: &mut [companies::ListedCompany],
    exposure_mixes: &[OutputMix],
    opening: &crate::opening::OpeningStocks,
    rebalance_outputs: bool,
    label: &crate::history_text::HistoryText,
    parallel: bool,
    prepare_scores: bool,
) {
    let timer = std::env::var_os("KM_LOOKUP_PROFILE")
        .is_some()
        .then(std::time::Instant::now);
    // Opening goods are immutable for this entire phase. Compute identical
    // ordered sector opportunities once, rather than once per company. This
    // local map expires before country trade and every next production step.
    let mut prepared=std::collections::BTreeMap::new();
    if rebalance_outputs && prepare_scores {
        for company in company_rows.iter() {
            let sector=&company.asset.branche;
            if !prepared.contains_key(sector) {
                if let Some(allowed)=companies::catalog().sector_outputs.get(sector) {
                    let scores:Numbers=allowed.iter().map(|code|(code.clone(),opening_opportunity(opening,code))).collect();
                    prepared.insert(sector.clone(),scores);
                }
            }
        }
    }
    let scores=prepare_scores.then_some(&prepared);
    let prepared_lookups=crate::daily::prepared_day_lookups().then(||CompanyLookups::new(opening));
    let lookups=prepared_lookups.as_ref();
    let completed = if parallel && company_rows.len() >= 256 {
        let middle = company_rows.len() / 2;
        let (front, back) = company_rows.split_at_mut(middle);
        let (front_mixes, back_mixes) = exposure_mixes.split_at(middle);
        std::thread::scope(|scope| {
            match std::thread::Builder::new()
                .name("company-production".into())
                .spawn_scoped(scope, move || {
                    company_production(back, back_mixes, opening, rebalance_outputs, label,scores,lookups)
                }) {
                Ok(worker) => {
                    company_production(front, front_mixes, opening, rebalance_outputs, label,scores,lookups);
                    worker
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                    true
                }
                Err(_) => false,
            }
        })
    } else {
        false
    };
    if !completed {
        company_production(
            company_rows,
            exposure_mixes,
            opening,
            rebalance_outputs,
            label,
            scores,
            lookups,
        );
    }
    if let Some(timer) = timer {
        eprintln!(
            "{}",
            serde_json::json!({"lookup_stage":"company_production","ms":timer.elapsed().as_secs_f64()*1000.})
        );
    }
}
#[cfg(test)]
mod production_parallel_tests {
    #[test]
    fn p38_parallel_company_production_matches_serial_fields_and_histories() {
        let w = crate::world_start::initialize_genesis(
            crate::world_config::WorldGenerationConfig::default(),
        )
        .unwrap();
        let mut serial = w.finance;
        let mut parallel = serial.clone();
        for (step,monthly) in [false,true,true,false].into_iter().enumerate() {
            if monthly {
                // A new phase must use fresh opportunity values, never a prior
                // month's prepared scores. Both copies receive the same inputs.
                serial.opening.products[0].asset.quantities.shortage=step as f64*0.23;
                serial.opening.products[0].asset.quantities.price_pressure=step as f64*0.17;
                parallel.opening.products[0].asset.quantities=serial.opening.products[0].asset.quantities.clone();
            }
            let mixes: Vec<_> = serial
                .market
                .companies
                .iter()
                .map(|c| c.asset.production.output_mix.clone())
                .collect();
            let label = "16.01.1990".into();
            super::update_company_production_mode(
                &mut serial.market.companies,
                &mixes,
                &serial.opening,
                monthly,
                &label,
                false,
                false,
            );
            super::update_company_production(
                &mut parallel.market.companies,
                &mixes,
                &parallel.opening,
                monthly,
                &label,
                true,
            );
            assert_eq!(
                serde_json::to_vec(&serial).unwrap(),
                serde_json::to_vec(&parallel).unwrap()
            );
        }
    }
}
