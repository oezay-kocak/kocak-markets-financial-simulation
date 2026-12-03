//! W41: bounded behavioural inputs; measured economic quantities remain raw.
use crate::{opening::CountryMacro, world_start::GenesisWorld};

pub fn enabled(w: &GenesisWorld) -> bool {
    w.config.economic_model_version == crate::aggregate_activity::MODEL && w.daily.clock.is_some()
}
pub fn saturate(x: f64, limit: f64) -> f64 { limit * (x / limit).tanh() }
pub fn log_change(new: f64, old: f64, limit: f64) -> f64 {
    if new.is_finite() && old.is_finite() && new > 0. && old > 0. {
        saturate(new.ln() - old.ln(), limit)
    } else { 0. }
}
pub fn surprise(x: f64) -> f64 { if x.is_finite() { x.clamp(-0.10, 0.10) } else { 0. } }
pub fn probability(score: f64, crypto: bool) -> f64 {
    0.5 + if crypto { 0.03 } else { 0.02 } * ((score - 0.5) / 0.10).tanh()
}
pub fn volatility(value: f64, crypto: bool) -> f64 {
    // NaN must reach the rejection guard, rather than becoming an ordinary quote.
    if !value.is_finite() { return f64::NAN; }
    if crypto { value.clamp(0.015, 0.10) } else { value.clamp(0.005, 0.04) }
}
pub fn growth(m: &CountryMacro) -> f64 {
    crate::aggregate_activity::state(m).map_or(m.bip_prozent, |s| s.growth_driver)
}
pub fn inflation(m: &CountryMacro) -> f64 {
    crate::aggregate_activity::state(m).map_or(m.inflation, |s| s.inflation_driver)
}
pub fn measured_growth(m: &CountryMacro) -> Option<f64> {
    match crate::aggregate_activity::state(m) {
        Some(s) => s.published.as_ref().filter(|p| p.measurement.serial > 1).map(|p| p.measurement.growth),
        None => Some(m.bip_prozent),
    }
}
/// Same countries and same measured period on both sides, never a weighted
/// average of percentages with today's nominal GDP weights.
pub fn global_growth(w: &GenesisWorld) -> Option<f64> {
    let serial = global_growth_serial(w)?;
    if serial<2{return None;}
    let (mut current, mut previous) = (0., 0.);
    for c in &w.finance.opening.countries {
        let s = crate::aggregate_activity::state(&c.values)?;
        let m = s.months.iter().find(|m|m.serial==serial)?;
        current += m.real_gdp; previous += m.growth_base;
    }
    (previous > 0.).then_some(current / previous - 1.)
}
pub fn global_growth_serial(w: &GenesisWorld) -> Option<u64> {
    w.finance.opening.countries.iter().try_fold(u64::MAX, |serial, c| {
        let reported = crate::aggregate_activity::state(&c.values)?.published.as_ref()?.measurement.serial;
        Some(serial.min(reported))
    }).filter(|serial| *serial != u64::MAX)
}
pub fn global_basis(w:&GenesisWorld)->String {
    let serial=w.finance.opening.countries.iter().filter_map(|c|crate::aggregate_activity::state(&c.values)?.published.as_ref().map(|p|p.measurement.serial)).min().unwrap_or(0);
    crate::aggregate_activity::comparison_basis(serial).into()
}
pub fn growth_forecast(m: &CountryMacro, serial: u64) -> f64 {
    if serial < 2 { 0. } else { (growth(m) / if serial <= 12 {12.} else {1.}).exp_m1() }
}
/// Check only the current market surface and newly produced bars. Full retained
/// histories are validated by loading, not materialised on every hour.
pub fn validate(w: &GenesisWorld) -> Result<(), String> {
    if !enabled(w) { return Ok(()); }
    let positive = |x:f64| x.is_finite() && x > 0.;
    let nonnegative = |x:f64| x.is_finite() && x >= 0.;
    let bad = |id:&str| format!("Ungültige Kurs-/Bewertungsdaten ({id}). Stunde verworfen; Simulation pausiert.");
    for r in &w.finance.market.companies {
        let a=&r.asset;
        if !positive(a.kurs) || !positive(a.aktien_anzahl) || !nonnegative(a.market_cap)
            || !nonnegative(a.kurs*a.aktien_anzahl) || !a.aenderung.is_finite() { return Err(bad(&r.ticker)); }
    }
    for r in &w.finance.market.cryptos {
        let a=&r.asset;
        if !positive(a.kurs) || !positive(a.circulating_supply) || !nonnegative(a.market_cap)
            || !nonnegative(a.kurs*a.circulating_supply) || !a.aenderung.is_finite()
            || a.prognose_target.is_some_and(|target| !positive(target)) { return Err(bad(&r.ticker)); }
    }
    // An option may expire worthless and a defaulted bond may have zero value.
    for (id,p) in w.finance.opening.commodities.iter().map(|r|(r.ticker.as_str(),r.asset.kurs))
        .chain(w.finance.market.indices.iter().map(|r|(r.ticker.as_str(),r.asset.kurs)))
        .chain(w.finance.bonds.bonds.iter().map(|r|(r.symbol.as_str(),r.price)))
        .chain(w.derivatives.iter().map(|r|(r.ticker.as_str(),r.asset.kurs))) {
        if !nonnegative(p){return Err(bad(id));}
    }
    if w.finance.funds.iter().any(|r|!positive(r.asset.kurs)||!nonnegative(r.asset.aum)||!nonnegative(r.asset.market_cap)) {return Err(bad("Fonds-NAV/AUM"));}
    if w.finance.opening.waehrungen_staerke.values().any(|v|!positive(*v)){return Err(bad("Devisen"));}
    if w.finance.opening.waehrungen_staerke.get("GD")!=Some(&1.) {return Err(bad("GD-Recheneinheit"));}
    for point in w.finance.market.companies.iter().filter_map(|r|r.asset.historie.last())
        .chain(w.finance.market.cryptos.iter().filter_map(|r|r.asset.historie.last()))
        .chain(w.finance.funds.iter().filter_map(|r|r.asset.historie.last())) {
        use crate::daily_types::PricePoint;
        let valid=match point {
            PricePoint::Legacy(p)=>nonnegative(p.0),
            PricePoint::Ohlc(p)=>[p.0,p.3,p.4,p.5].into_iter().all(nonnegative)&&p.4>=p.0.max(p.3)&&p.5<=p.0.min(p.3),
        };
        if !valid{return Err(bad("neue OHLC-Daten"));}
    }
    if let Some(c)=&w.daily.clock {
        if c.nav.values().any(|v|!nonnegative(*v)) || c.hours.back().is_some_and(|h|h.fx.values().any(|v|!positive(*v))) {return Err(bad("Stunden-NAV/FX"));}
        for b in c.day.values().chain(c.hours.back().into_iter().flat_map(|h|h.bars.iter())) {
            if ![b.open,b.high,b.low,b.close].into_iter().all(nonnegative)
                || b.high<b.open.max(b.close) || b.low>b.open.min(b.close) { return Err(bad(&b.key)); }
        }
    }
    if !crate::investor_market::net_worth(w).is_finite() { return Err(bad("Depotbewertung")); }
    Ok(())
}
