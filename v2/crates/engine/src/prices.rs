//! W10: daily national price indices and bounded measured inflation.
use crate::world_start::GenesisWorld;
use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Good {
    pub code: String,
    pub opening: f64,
    pub smoothed: f64,
    pub weight: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Month {
    pub period: String,
    pub serial: u64,
    pub index: f64,
    pub monthly: f64,
    pub annual: f64,
    pub basis: String,
    pub days: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Published {
    pub country: String,
    pub at: String,
    pub measurement: Month,
    pub previous: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct National {
    pub country: String,
    pub opening_inflation: f64,
    pub fx_opening: f64,
    pub factors: Vec<f64>,
    pub regional_opening: Vec<f64>,
    pub cpi: f64,
    pub previous_cpi: f64,
    pub month_sum: f64,
    pub month_days: u32,
    pub serial: u64,
    pub months: VecDeque<Month>,
    pub published: Option<Published>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub start: String,
    pub day: String,
    pub last_closed: Option<String>,
    pub minutes: u32,
    pub raw_sum: Vec<f64>,
    pub fx_sum: Vec<f64>,
    pub goods: Vec<Good>,
    pub countries: Vec<National>,
    pub publications: Vec<Published>,
}
pub fn enabled(w: &GenesisWorld) -> bool {
    w.daily.prices.is_some()
}
fn month(d: NaiveDate) -> String {
    d.format("%Y-%m").to_string()
}
pub fn previous_period(d: NaiveDate) -> String {
    month(d.with_day(1).unwrap() - Duration::days(1))
}
fn fx(w: &GenesisWorld, country: &str) -> f64 {
    crate::investor_market::strength(w, "GD") / crate::investor_market::strength(w, country)
}
pub fn initialize(w: &mut GenesisWorld) {
    if w.daily.clock.is_none() {
        return;
    }
    let weights: HashMap<_, _> = crate::households::basket()
        .iter()
        .map(|(c, w)| (c.as_str(), *w))
        .collect();
    let goods: Vec<_> = w
        .finance
        .opening
        .commodities
        .iter()
        .map(|r| Good {
            code: r.ticker.clone(),
            opening: r.asset.kurs,
            smoothed: 1.,
            weight: weights.get(r.ticker.as_str()).copied().unwrap_or(0.),
        })
        .chain(w.finance.opening.products.iter().map(|r| Good {
            code: r.code.clone(),
            opening: r.asset.quantities.price_index,
            smoothed: 1.,
            weight: weights.get(r.code.as_str()).copied().unwrap_or(0.),
        }))
        .collect();
    let global: Vec<_> = w
        .finance
        .opening
        .commodities
        .iter()
        .map(|r| r.asset.quantities.as_ref().unwrap().price_pressure)
        .chain(
            w.finance
                .opening
                .products
                .iter()
                .map(|r| r.asset.quantities.price_pressure),
        )
        .collect();
    let countries = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| {
            let a = c.values.activity.as_ref().unwrap();
            National {
                country: c.country.clone(),
                opening_inflation: c.values.inflation,
                fx_opening: fx(w, &c.country),
                factors: vec![1.; goods.len()],
                regional_opening: goods
                    .iter()
                    .zip(&global)
                    .map(|(g, p)| a.regional_pressure.get(&g.code).copied().unwrap_or(0.) - p)
                    .collect(),
                cpi: 100.,
                previous_cpi: 100.,
                month_sum: 0.,
                month_days: 0,
                serial: 0,
                months: VecDeque::new(),
                published: None,
            }
        })
        .collect();
    let day = crate::daily::today(w).to_string();
    w.daily.prices = Some(State {
        version: 1,
        start: day.clone(),
        day,
        last_closed: None,
        minutes: 0,
        raw_sum: vec![0.; w.finance.opening.commodities.len()],
        fx_sum: vec![0.; w.finance.opening.countries.len()],
        goods,
        countries,
        publications: vec![],
    });
    // Rebase a coarse opening to 100 without changing its current purchasing
    // power, nominal income or liquid balances. Normal openings are unchanged.
    for c in &mut w.finance.opening.countries {
        let m = &mut c.values;
        let h = m.activity.as_mut().map(|a|a.make_mut()).unwrap().households.as_mut().unwrap();
        h.currency_anchor *= h.price_factor;
        h.initial_income = h.net_income;
        h.initial_gdp_per_capita = m.bip_abs / m.bevoelkerung;
        h.price_factor = 1.;
        h.model_version = 2;
    }
}

pub(crate) fn install_prehistory(
    w: &mut GenesisWorld,
    start: NaiveDate,
    history: impl IntoIterator<Item = VecDeque<Month>>,
) -> Result<(), String> {
    let Some(state) = &mut w.daily.prices else { return Ok(()); };
    let day = NaiveDate::parse_from_str(&state.day, "%Y-%m-%d").map_err(|e| e.to_string())?;
    state.start = start.to_string();
    state.last_closed = day.pred_opt().map(|d| d.to_string());
    for (country, mut months) in state.countries.iter_mut().zip(history) {
        let last = months.back().ok_or("Missing modelled CPI history.")?;
        let scale = 100.0 / last.index;
        country.serial = last.serial;
        // Rebase the carried observations to the existing live basket at 100.
        // Ratios and the household's purchasing power are unchanged.
        for m in &mut months { m.index *= scale; }
        country.months = months;
    }
    Ok(())
}

fn modelled_origin(w: &GenesisWorld) -> Option<NaiveDate> {
    let live = crate::prehistory::fast_live_date(w)?;
    let start = &w.daily.prices.as_ref()?.start;
    (start.as_str() < live.to_string().as_str()).then_some(live)
}

fn uses_modelled_base(w: &GenesisWorld, period: &str) -> bool {
    let Some(live) = modelled_origin(w) else { return false; };
    NaiveDate::parse_from_str(&format!("{period}-01"), "%Y-%m-%d").is_ok_and(|date|
        date.checked_sub_months(chrono::Months::new(12)).is_some_and(|base| base < live))
}
/// Interval-weighted observed endpoint quotes; at most 34+193 scalars per cut.
pub fn observe(w: &mut GenesisWorld, minutes: u32) -> Result<(), String> {
    if !enabled(w) {
        return Ok(());
    }
    let s = w.daily.prices.as_mut().unwrap();
    if minutes == 0 || minutes > 60 || s.minutes + minutes > 1440 {
        return Err("Ungültiges W10-Preisintervall.".into());
    }
    for (sum, r) in s.raw_sum.iter_mut().zip(&w.finance.opening.commodities) {
        if !positive(r.asset.kurs) {
            return Err("Ungültiger Rohstoffpreis.".into());
        }
        *sum += r.asset.kurs * minutes as f64;
    }
    for (sum, c) in s.fx_sum.iter_mut().zip(&w.finance.opening.countries) {
        let rate = crate::investor_market::currency_rate(&w.finance.opening.waehrungen_staerke,"GD",&c.country);
        if !positive(rate) {
            return Err("Ungültiger Preiswechselkurs.".into());
        }
        *sum += rate * minutes as f64;
    }
    s.minutes += minutes;
    Ok(())
}
pub fn price_step(
    previous: f64,
    base: f64,
    exchange: f64,
    import_share: f64,
    regional: f64,
    opening_regional: f64,
) -> f64 {
    let target = base.ln()
        + import_share.clamp(0., 1.) * exchange.ln()
        + (0.50 * (regional - opening_regional)).clamp(-0.20, 0.20);
    previous * (0.10 * (target - previous.ln())).clamp(-0.005, 0.005).exp()
}
pub fn measured(
    period: String,
    serial: u64,
    index: f64,
    days: u32,
    previous: f64,
    year_base: f64,
) -> Month {
    let annual = if serial <= 12 {
        (index / 100.).powf(12. / serial as f64) - 1.
    } else {
        index / year_base - 1.
    };
    Month {
        period,
        serial,
        index,
        monthly: index / previous - 1.,
        annual,
        basis: if serial <= 12 {
            "Seit Weltstart · annualisiert"
        } else {
            "Vorjahresrate"
        }
        .into(),
        days,
    }
}
/// Close the CPI used by the completed day, then prepare next day's prices
/// from only that day's completed markets and physical trade.
pub fn close_day(w: &mut GenesisWorld, date: NaiveDate) -> Result<(), String> {
    let energy_bases=crate::energy::price_bases(w);
    let Some(s) = &mut w.daily.prices else {
        return Ok(());
    };
    if s.day != date.to_string() || s.minutes != 1440 {
        return Err("Unvollständiger W10-Preistag.".into());
    }
    let next = date + Duration::days(1);
    let close_month = next.month() != date.month();
    for c in &mut s.countries {
        c.month_sum += c.cpi;
        c.month_days += 1;
        if close_month {
            let index = c.month_sum / c.month_days as f64;
            let serial = c.serial + 1;
            let previous = c.months.back().map_or(100., |m| m.index);
            let year_base = if serial > 12 {
                c.months
                    .iter()
                    .find(|m| m.serial == serial - 12)
                    .ok_or("Fehlende echte W10-Vorjahresbasis.")?
                    .index
            } else {
                100.
            };
            c.months.push_back(measured(
                month(date),
                serial,
                index,
                c.month_days,
                previous,
                year_base,
            ));
            while c.months.len() > 13 {
                c.months.pop_front();
            }
            c.serial = serial;
            c.month_sum = 0.;
            c.month_days = 0;
        }
    }
    let raw = w.finance.opening.commodities.len();
    let pressures: Vec<_> = w
        .finance
        .opening
        .commodities
        .iter()
        .map(|r| r.asset.quantities.as_ref().unwrap().price_pressure)
        .chain(
            w.finance
                .opening
                .products
                .iter()
                .map(|r| r.asset.quantities.price_pressure),
        )
        .collect();
    for (j, g) in s.goods.iter_mut().enumerate() {
        let observed = if j < raw {
            s.raw_sum[j] / 1440.
        } else {
            w.finance.opening.products[j - raw]
                .asset
                .quantities
                .price_index
        };
        if !positive(observed) || !positive(g.opening) {
            return Err("Ungültige W10-Preisbasis.".into());
        }
        g.smoothed += 0.20 * (observed / g.opening - g.smoothed);
    }
    for (i, (c, source)) in s
        .countries
        .iter_mut()
        .zip(&w.finance.opening.countries)
        .enumerate()
    {
        let a = source.values.activity.as_ref().unwrap();
        let exchange = s.fx_sum[i] / 1440. / c.fx_opening;
        c.previous_cpi = c.cpi;
        for (j, g) in s.goods.iter().enumerate() {
            let demand = a.regional_demand.get(&g.code).copied().unwrap_or(0.);
            let share = if demand > 0. {
                a.imports.get(&g.code).copied().unwrap_or(0.) / demand
            } else {
                0.
            };
            let regional = a.regional_pressure.get(&g.code).copied().unwrap_or(0.) - pressures[j];
            if g.code=="ELC" && energy_bases.contains_key(&c.country){
                c.factors[j]=price_step(c.factors[j],energy_bases[&c.country],1.,0.,regional,c.regional_opening[j]);continue;
            }
            c.factors[j] = price_step(
                c.factors[j],
                g.smoothed,
                exchange,
                share,
                regional,
                c.regional_opening[j],
            );
        }
        if let Some(j)=s.goods.iter().position(|g|g.code=="REAL") {if let Some(factor)=crate::property::rent_factor(&w.finance,&c.country){c.factors[j]=factor;}}
        c.cpi = 100.
            * crate::python_numeric::sum(c.factors.iter().zip(&s.goods).map(|(p, g)| p * g.weight));
        if !positive(c.cpi) {
            return Err("Ungültiger W10-Verbraucherpreisindex.".into());
        }
    }
    s.last_closed = Some(date.to_string());
    s.day = next.to_string();
    s.minutes = 0;
    s.raw_sum.fill(0.);
    s.fx_sum.fill(0.);
    Ok(())
}
pub fn publish(
    w: &mut GenesisWorld,
    index: usize,
    release_month: NaiveDate,
    at: chrono::NaiveDateTime,
) -> Option<Published> {
    let has_history = modelled_origin(w).is_some();
    let s = w.daily.prices.as_mut()?;
    let c = s.countries.get_mut(index)?;
    let period = previous_period(release_month);
    let measurement = c.months.iter().find(|m| m.period == period)?.clone();
    if c.published
        .as_ref()
        .is_some_and(|p| p.measurement.period == period)
    {
        return None;
    }
    let previous = c.published.as_ref().map(|p| p.measurement.annual).or_else(|| {
        if !has_history { return None; }
        c.months.iter().find(|m| m.serial + 1 == measurement.serial).map(|m| m.annual)
    });
    let p = Published {
        country: c.country.clone(),
        at: at.format("%Y-%m-%dT%H:%M:%S").to_string(),
        previous,
        measurement,
    };
    w.finance.opening.countries[index].values.inflation = p.measurement.annual;
    c.published = Some(p.clone());
    s.publications.push(p.clone());
    crate::macro_daily::record(
        w,
        format!("{}_INF", p.country),
        p.measurement.annual,
        at.date(),
    );
    Some(p)
}
pub fn basis(w: &GenesisWorld, country: &str) -> String {
    w.daily
        .prices
        .as_ref()
        .and_then(|s| s.countries.iter().find(|c| c.country == country))
        .map(|c| {
            c.published.as_ref().map_or_else(|| {
                if modelled_origin(w).is_some() { "Modelled CPI history · live release pending".into() }
                else { "Eröffnungsannahme · noch kein gemessener Bericht".into() }
            }, |p| {
                if uses_modelled_base(w, &p.measurement.period) {
                    format!("{} · Year-over-year · Modelled baseline", p.measurement.period)
                } else { format!("{} · {}", p.measurement.period, p.measurement.basis) }
            })
        })
        .unwrap_or_default()
}
pub fn view(w: &GenesisWorld, country: &str) -> Value {
    let Some(c) = w
        .daily
        .prices
        .as_ref()
        .and_then(|s| s.countries.iter().find(|c| c.country == country))
    else {
        return Value::Null;
    };
    let current = if w.daily.clock.as_ref().is_some_and(|c| c.begun) {
        c.cpi
    } else {
        c.previous_cpi
    };
    json!({"current_index":current,"basis":basis(w,country),"published":c.published})
}
pub fn annotate(w: &GenesisWorld, row: &mut crate::calendar::EconomicCalendarItem) {
    if row.indicator != "Inflation" {
        return;
    }
    let Some(s) = &w.daily.prices else {
        return;
    };
    let Some(c) = s.countries.iter().find(|c| c.country == row.country) else {
        return;
    };
    let start = NaiveDate::parse_from_str(&s.start, "%Y-%m-%d").unwrap();
    let d = NaiveDate::parse_from_str(&format!("{}-01", row.period), "%Y-%m-%d").unwrap();
    let count = (d.year() - start.year()) * 12 + d.month() as i32 - start.month() as i32 + 1;
    row.basis = if count <= 12 {
        "Seit Weltstart · annualisiert"
    } else {
        "Vorjahresrate"
    }
    .into();
    if uses_modelled_base(w, &row.period) {
        row.basis = "Year-over-year · Modelled baseline".into();
    }
    if row.actual.is_some() {
        if let Some(m) = c.months.iter().find(|m| m.period == row.period) {
            row.price_index = Some(m.index);
            row.monthly_change = Some(m.monthly);
            if m.serial == 1 {
                row.basis += " · Monatsänderung seit Eröffnung";
            }
        }
    }
}
fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-10 * a.abs().max(b.abs()).max(1.)
}
pub fn validate(w: &GenesisWorld) -> Result<(), String> {
    let required = w.config.country_catalog_version == 1
        && matches!(w.config.economic_model_version.as_str(), "organic-prices-v1" | "regional-trade-v1" | "funded-companies-v1" | "aggregate-sales-v1" | "demand-led-v1" | "balanced-production-v1" | "matched-trade-v1" | "aggregate-property-v1" | "cash-mergers-v1" | "resource-reserves-v1" | "aggregate-energy-v1" | "financial-distress-v1" | "sovereign-restructuring-v1" | "bank-resolution-v1" | "aggregate-fiscal-policy-v1" | "coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1");
    let Some(s) = &w.daily.prices else {
        return if required {
            Err("Fehlendes organisches Preismodell.".into())
        } else {
            Ok(())
        };
    };
    let bad = || "Ungültiges organisches Preismodell.".to_string();
    let clock = w.daily.clock.as_ref().ok_or_else(bad)?;
    let start = NaiveDate::parse_from_str(&s.start, "%Y-%m-%d").map_err(|_| bad())?;
    let day = crate::daily::today(w);
    if s.version != 1
        || start > day
        || s.day != day.to_string()
        || s.last_closed
            != if day == start {
                None
            } else {
                Some((day - Duration::days(1)).to_string())
            }
        || s.minutes != clock.hour as u32 * 60
        || s.raw_sum.len() != w.finance.opening.commodities.len()
        || s.fx_sum.len() != w.finance.opening.countries.len()
        || s.countries.len() != w.finance.opening.countries.len()
        || s.goods.len() != w.finance.opening.commodities.len() + w.finance.opening.products.len()
        || s.publications.len() > 10_000
    {
        return Err(bad());
    }
    if s.raw_sum
        .iter()
        .chain(&s.fx_sum)
        .any(|v| !v.is_finite() || *v < 0.)
        || s.minutes == 0 && s.raw_sum.iter().chain(&s.fx_sum).any(|v| *v != 0.)
    {
        return Err(bad());
    }
    let codes = w
        .finance
        .opening
        .commodities
        .iter()
        .map(|r| r.ticker.as_str())
        .chain(w.finance.opening.products.iter().map(|r| r.code.as_str()));
    let weights: HashMap<_, _> = crate::households::basket()
        .iter()
        .map(|(c, w)| (c.as_str(), *w))
        .collect();
    for (g, code) in s.goods.iter().zip(codes) {
        if g.code != code
            || !positive(g.opening)
            || !positive(g.smoothed)
            || g.weight != weights.get(code).copied().unwrap_or(0.)
        {
            return Err(bad());
        }
    }
    if !close(s.goods.iter().map(|g| g.weight).sum(), 1.) {
        return Err(bad());
    }
    let days = if month(start) == month(day) {
        (day - start).num_days() as u32
    } else {
        day.day() - 1
    };
    let total_months =
        ((day.year() - start.year()) * 12 + day.month() as i32 - start.month() as i32) as u64;
    for (c, source) in s.countries.iter().zip(&w.finance.opening.countries) {
        if c.country != source.country
            || !positive(c.fx_opening)
            || !positive(c.cpi)
            || !positive(c.previous_cpi)
            || c.factors.len() != s.goods.len()
            || c.regional_opening.len() != s.goods.len()
            || c.factors.iter().any(|v| !positive(*v))
            || c.regional_opening.iter().any(|v| !v.is_finite())
            || c.month_days != days
            || c.serial != total_months
            || c.months.len() != total_months.min(13) as usize
            || !c.month_sum.is_finite()
            || c.month_sum < 0.
            || days == 0 && c.month_sum != 0.
        {
            return Err(bad());
        }
        let calculated = 100.
            * crate::python_numeric::sum(c.factors.iter().zip(&s.goods).map(|(p, g)| p * g.weight));
        if !close(calculated, c.cpi) {
            return Err(bad());
        }
        let h = source
            .values
            .activity
            .as_ref()
            .and_then(|a| a.households.as_ref())
            .ok_or_else(bad)?;
        let applied = if clock.begun { c.cpi } else { c.previous_cpi };
        if h.model_version != 2 || !close(h.price_factor, applied / 100.) {
            return Err(bad());
        }
        let mut prior = 0;
        let mut previous_index = None;
        for m in &c.months {
            let d = NaiveDate::parse_from_str(&format!("{}-01", m.period), "%Y-%m-%d")
                .map_err(|_| bad())?;
            let serial = ((d.year() - start.year()) * 12 + d.month() as i32 - start.month() as i32
                + 1) as u64;
            if !positive(m.index)
                || ![m.monthly, m.annual]
                    .iter()
                    .all(|v| v.is_finite() && *v > -1.)
                || m.serial != serial
                || m.serial > c.serial
                || prior != 0 && m.serial != prior + 1
                || m.days == 0
                || m.days > 31
                || m.basis
                    != if m.serial <= 12 {
                        "Seit Weltstart · annualisiert"
                    } else {
                        "Vorjahresrate"
                    }
            {
                return Err(bad());
            }
            let next = (d + Duration::days(32)).with_day(1).unwrap();
            let expected_days = if month(d) == month(start) {
                (next - start).num_days()
            } else {
                (next - d).num_days()
            };
            if m.days != expected_days as u32 {
                return Err(bad());
            }
            if let Some(index) = previous_index.or((m.serial == 1).then_some(100.)) {
                if !close(m.monthly, m.index / index - 1.) {
                    return Err(bad());
                }
            }
            if m.serial <= 12 {
                if !close(m.annual, (m.index / 100.).powf(12. / m.serial as f64) - 1.) {
                    return Err(bad());
                }
            } else if let Some(base) = c.months.iter().find(|p| p.serial == m.serial - 12) {
                if !close(m.annual, m.index / base.index - 1.) {
                    return Err(bad());
                }
            }
            previous_index = Some(m.index);
            prior = m.serial;
        }
        if prior != c.serial || !c.opening_inflation.is_finite() {
            return Err(bad());
        }
        if let Some(p) = &c.published {
            validate_publication(p, c, start, crate::world_clock::now(w))?;
            if !close(p.measurement.annual, source.values.inflation) {
                return Err(bad());
            }
        } else if !close(source.values.inflation, c.opening_inflation) {
            return Err(bad());
        }
    }
    for p in &s.publications {
        let c = s
            .countries
            .iter()
            .find(|c| c.country == p.country)
            .ok_or_else(bad)?;
        validate_publication(p, c, start, crate::world_clock::now(w))?;
    }
    Ok(())
}
fn validate_publication(
    p: &Published,
    c: &National,
    start: NaiveDate,
    now: chrono::NaiveDateTime,
) -> Result<(), String> {
    let bad = || "Ungültige veröffentlichte Inflationsmessung.".to_string();
    let at = crate::releases::parse(&p.at)?;
    let d = NaiveDate::parse_from_str(&format!("{}-01", p.measurement.period), "%Y-%m-%d")
        .map_err(|_| bad())?;
    let next = (d + Duration::days(32)).with_day(15).unwrap();
    if p.country != c.country
        || d < start.with_day(1).unwrap()
        || at > now
        || at != crate::releases::due(next, &p.country)
        || !positive(p.measurement.index)
        || !p.measurement.annual.is_finite()
        || p.measurement.annual <= -1.
        || p.previous.is_some_and(|v| !v.is_finite() || v <= -1.)
    {
        return Err(bad());
    }
    if !c.months.iter().any(|m| *m == p.measurement) {
        return Err(bad());
    }
    Ok(())
}
