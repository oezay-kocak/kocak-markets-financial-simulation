//! W05 aggregate households. One income and cash balance per country.
use crate::{finance_opening::FinanceOpening, opening::CountryMacro};
use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

pub const REFERENCE_CONSUMPTION: f64 = 973.2;
const DEPOSIT_INCOME_MONTHS: f64 = 3.0;

/// Estimate the portion of household reserves held as bank deposits.
pub fn estimated_deposits(reserves: f64, monthly_income: f64) -> f64 {
    reserves.min(DEPOSIT_INCOME_MONTHS * monthly_income)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Month {
    pub date: String,
    pub population: f64,
    pub working_age: f64,
    pub employed: f64,
    pub not_employed: f64,
    pub net_income: f64,
    pub price_index: f64,
    pub liquid: f64,
    pub income: f64,
    pub consumption: f64,
    pub savings: f64,
    pub investment_potential: f64,
    pub planned_consumption: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Households {
    pub model_version: u32,
    pub initial_income: f64,
    pub initial_gdp_per_capita: f64,
    pub currency_anchor: f64,
    pub net_income: f64,
    pub price_factor: f64,
    pub liquid: f64,
    pub month: String,
    pub last_day: Option<String>,
    pub income_flow: f64,
    pub consumption_flow: f64,
    pub savings_flow: f64,
    pub investment_flow: f64,
    pub planned_flow: f64,
    pub completed: Option<Month>,
}
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub working_age: f64,
    pub employed: f64,
    pub not_employed: f64,
    pub income: f64,
    pub consumption: f64,
    pub savings: f64,
}
pub fn net_income(m:&CountryMacro)->f64 {
    m.activity.as_ref().and_then(|a|a.households.as_ref()).map_or(0.,|h|h.net_income)*crate::fiscal_policy::income_factor(m)
}
pub fn budget(m: &CountryMacro) -> Budget {
    let h = m
        .activity
        .as_ref()
        .and_then(|a| a.households.as_ref())
        .expect("W05 households initialized");
    let e = m.bevoelkerung * 0.65;
    let b = crate::aggregate_activity::state(m).map_or(e * (1.0 - m.arbeitslosigkeit),|s|s.employed.min(0.98*e));
    let income = b * net_income(m);
    let need = m.bevoelkerung * 600.0 * h.currency_anchor * h.price_factor;
    let consumption = income.min(need + 0.60 * (income - need).max(0.0));
    Budget {
        working_age: e,
        employed: b,
        not_employed: e - b,
        income,
        consumption,
        savings: income - consumption,
    }
}
pub fn demand_weight(m: &CountryMacro) -> f64 {
    let Some(h) = m.activity.as_ref().and_then(|a| a.households.as_ref()) else {
        return 0.0;
    };
    budget(m).consumption / (h.currency_anchor * h.price_factor * REFERENCE_CONSUMPTION)
}
pub fn initialize(f: &mut FinanceOpening) {
    let roots = f.opening.worldstart.as_ref();
    for c in &mut f.opening.countries {
        let m = &mut c.values;
        if m.activity.is_none() {
            m.activity = Some(crate::real_state::CountryActivity::new(&c.country).into());
        }
        let wealth = roots
            .and_then(|s| s.roots.iter().find(|r| r.country == c.country))
            .map_or(
                (m.bip_abs / m.bevoelkerung) / (5000.0 / 20_000_000.0),
                |r| r.wealth,
            );
        let q = crate::investor_market::currency_rate(&f.opening.waehrungen_staerke,"GD",&c.country);
        let income = 2000.0 * wealth * q;
        m.activity.as_mut().map(|a|a.make_mut()).unwrap().households = Some(Households {
            model_version: 1,
            initial_income: income,
            initial_gdp_per_capita: m.bip_abs / m.bevoelkerung,
            currency_anchor: q,
            net_income: income,
            price_factor: 1.0,
            liquid: m.bevoelkerung * 0.65 * (1.0 - m.arbeitslosigkeit) * income * DEPOSIT_INCOME_MONTHS,
            month: f.opening.datum[..7].into(),
            last_day: None,
            income_flow: 0.0,
            consumption_flow: 0.0,
            savings_flow: 0.0,
            investment_flow: 0.0,
            planned_flow: 0.0,
            completed: None,
        });
    }
}
fn snapshot(m: &CountryMacro, date: String) -> Month {
    let h = m.activity.as_ref().unwrap().households.as_ref().unwrap();
    let b = budget(m);
    Month {
        date,
        population: m.bevoelkerung,
        working_age: b.working_age,
        employed: b.employed,
        not_employed: b.not_employed,
        net_income: net_income(m),
        price_index: h.price_factor * 100.0,
        liquid: h.liquid,
        income: h.income_flow,
        consumption: h.consumption_flow,
        savings: h.savings_flow,
        investment_potential: h.investment_flow,
        planned_consumption: h.planned_flow,
    }
}
/// A save on the first day may precede the next simulation step. Project the
/// completed month without mutating or inventing an extra earning day.
pub fn completed(m: &CountryMacro, as_of: NaiveDate) -> Option<Month> {
    let h = m.activity.as_ref()?.households.as_ref()?;
    let first = as_of.with_day(1)?;
    if h.month < as_of.format("%Y-%m").to_string()
        && h.last_day.as_deref() == Some(&(first - Duration::days(1)).to_string())
    {
        Some(snapshot(m, (first - Duration::days(1)).to_string()))
    } else {
        h.completed.clone()
    }
}
fn adjust_income(m: &mut CountryMacro, months: f64) {
    let real_gdp=crate::aggregate_activity::state(m).map_or(m.bip_abs,|s|s.real_gdp);
    let h = m.activity.as_mut().map(|a|a.make_mut()).unwrap().households.as_mut().unwrap();
    if h.model_version==1{h.price_factor *= (1.0 + m.inflation).powf(months / 12.0);}
    let target =
        h.initial_income * (real_gdp / m.bevoelkerung) / h.initial_gdp_per_capita * h.price_factor;
    let adjustment = (1.0 - 0.85_f64.powf(months)) * (target - h.net_income);
    h.net_income += adjustment.clamp(
        (0.98_f64.powf(months) - 1.0) * h.net_income,
        (1.02_f64.powf(months) - 1.0) * h.net_income,
    );
}
pub fn begin_day(f:&mut FinanceOpening,date:NaiveDate)->Result<(),String>{begin_day_with_prices(f,date,None)}
pub fn begin_day_with_prices(f: &mut FinanceOpening, date: NaiveDate, factors:Option<&[f64]>) -> Result<(), String> {
    validate(f)?;
    let key = date.format("%Y-%m").to_string();
    // Reject gaps/replays before changing any country's population or cash.
    for c in &f.opening.countries {
        let h = c
            .values
            .activity
            .as_ref()
            .unwrap()
            .households
            .as_ref()
            .unwrap();
        let first = NaiveDate::parse_from_str(&format!("{}-01", h.month), "%Y-%m-%d").unwrap();
        let next = if first.month() == 12 {
            NaiveDate::from_ymd_opt(first.year() + 1, 1, 1).unwrap()
        } else {
            NaiveDate::from_ymd_opt(first.year(), first.month() + 1, 1).unwrap()
        };
        if date < first
            || date > next
            || h.last_day.as_deref().is_some_and(|d| {
                NaiveDate::parse_from_str(d, "%Y-%m-%d")
                    .is_ok_and(|last| date != last + Duration::days(1))
            })
        {
            return Err("Nicht fortlaufender Haushaltstag.".into());
        }
    }
    if factors.is_some_and(|v|v.len()!=f.opening.countries.len()||v.iter().any(|p|!p.is_finite()||*p<=0.)){return Err("Ungültige gemeinsame Haushaltspreise.".into());}
    let mut changed = false;
    for (index,c) in f.opening.countries.iter_mut().enumerate() {
        let m = &mut c.values;
        if m.activity
            .as_ref()
            .unwrap()
            .households
            .as_ref()
            .unwrap()
            .month
            == key
        {
            if let Some(factors)=factors{m.activity.as_mut().map(|a|a.make_mut()).unwrap().households.as_mut().unwrap().price_factor=factors[index];}
            continue;
        }
        changed = true;
        let previous = snapshot(
            m,
            (date.with_day(1).unwrap() - Duration::days(1)).to_string(),
        );
        let a = m.activity.as_mut().map(|a|a.make_mut()).unwrap();
        let h = a.households.as_mut().unwrap();
        h.completed = Some(previous);
        h.month = key.clone();
        h.income_flow = 0.0;
        h.consumption_flow = 0.0;
        h.savings_flow = 0.0;
        h.investment_flow = 0.0;
        h.planned_flow = 0.0;
        let before = m.bevoelkerung;
        let natural = (a.birth_rate.unwrap() - a.death_rate.unwrap()) / 12.0;
        m.bevoelkerung =
            before + before * a.birth_rate.unwrap() / 12.0 - before * a.death_rate.unwrap() / 12.0;
        m.population_growth = (m.bevoelkerung - before) / before;
        if let Some(w) = &mut a.workforce {
            w.population_interval_years = 1.0 / 12.0;
            w.population_interval_end = Some(date.to_string());
            w.natural_growth = natural;
            w.economic_population_adjustment = 0.0;
            w.population_growth_annualized = (1.0 + m.population_growth).powi(12) - 1.0;
        }
        if let Some(factors)=factors{m.activity.as_mut().map(|a|a.make_mut()).unwrap().households.as_mut().unwrap().price_factor=factors[index];}
        adjust_income(m, 1.0);
    }
    if changed {
        crate::society_start::workforce_on(f, date, false);
    }
    Ok(())
}
pub(crate) fn basket() -> &'static Vec<(String, f64)> {
    static B: std::sync::OnceLock<Vec<(String, f64)>> = std::sync::OnceLock::new();
    B.get_or_init(|| {
        let data = crate::world_catalog::catalog();
        let mut values = data.consumer_basket.clone();
        values.extend(
            data.commodity_consumer_weights
                .iter()
                .map(|(k, v)| (k.clone(), *v)),
        );
        values.retain(|(_, v)| *v > 0.0);
        let total = values.iter().map(|(_, v)| v).sum::<f64>();
        for (_, v) in &mut values {
            *v /= total;
        }
        values
    })
}
pub fn fulfilment(m: &CountryMacro) -> f64 {
    let a = m.activity.as_ref().unwrap();
    if budget(m).consumption == 0.0 {
        return 0.0;
    }
    basket()
        .iter()
        .map(|(code, weight)| {
            weight
                * (1.0
                    - a.regional_shortage
                        .get(code)
                        .copied()
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0))
        })
        .sum::<f64>()
        .clamp(0.0, 1.0)
}
pub fn national_fulfilment(f:&FinanceOpening,land:&str)->f64 {
    let m=&f.opening.countries.iter().find(|c|c.country==land).unwrap().values;
    let value=fulfilment(m);
    let Some(real)=crate::property::housing_fulfilment(f,land)else{return value};
    let weight=basket().iter().find(|(g,_)|g=="REAL").map_or(0.,|(_,v)|*v);
    let old=1.-m.activity.as_ref().unwrap().regional_shortage.get("REAL").copied().unwrap_or(0.).clamp(0.,1.);
    (value+weight*(real-old)).clamp(0.,1.)
}
pub fn finish_day(f: &mut FinanceOpening, date: NaiveDate) -> Result<(), String> {
    let next = if date.month() == 12 {
        NaiveDate::from_ymd_opt(date.year() + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 1).unwrap()
    };
    let days = (next - date.with_day(1).unwrap()).num_days() as f64;
    let label = date.to_string();
    let changes = f
        .opening
        .countries
        .iter()
        .map(|c| {
            let b = budget(&c.values);
            let ratio = national_fulfilment(f,&c.country);
            let h = c
                .values
                .activity
                .as_ref()
                .unwrap()
                .households
                .as_ref()
                .unwrap();
            if h.last_day.as_deref().is_some_and(|d| d >= label.as_str()) {
                return Err("Haushaltstag bereits erfasst.".into());
            }
            let income = b.income / days;
            let planned = b.consumption / days;
            let consumption = planned * ratio;
            let savings = income - consumption;
            let investment = 0.30 * b.savings / days;
            if ![
                income,
                planned,
                consumption,
                savings,
                investment,
                h.liquid + savings,
            ]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
            {
                return Err("Ungültiger Haushaltsfluss.".into());
            }
            Ok((income, consumption, savings, investment, planned))
        })
        .collect::<Result<Vec<_>, String>>()?;
    for (c, (y, cash, s, a, planned)) in f.opening.countries.iter_mut().zip(changes) {
        let h = c
            .values
            .activity
            .as_mut().map(|a|a.make_mut())
            .unwrap()
            .households
            .as_mut()
            .unwrap();
        h.liquid += s;
        h.income_flow += y;
        h.consumption_flow += cash;
        h.savings_flow += s;
        h.investment_flow += a;
        h.planned_flow += planned;
        h.last_day = Some(label.clone());
    }
    Ok(())
}
/// Same adjustment/flow rules on the existing generator's monthly substeps.
/// Population is advanced by its coarse interpolation, not a second time here.
pub fn coarse_month(m: &mut CountryMacro, date: NaiveDate, months: f64) -> Month {
    let b = budget(m);
    let ratio = fulfilment(m);
    let h = m.activity.as_mut().map(|a|a.make_mut()).unwrap().households.as_mut().unwrap();
    let income = b.income * months;
    let planned = b.consumption * months;
    let consumption = planned * ratio;
    let savings = income - consumption;
    h.liquid += savings;
    h.income_flow += income;
    h.consumption_flow += consumption;
    h.savings_flow += savings;
    h.investment_flow += 0.30 * b.savings * months;
    h.planned_flow += planned;
    h.last_day = Some(date.to_string());
    let value = snapshot(m, date.to_string());
    let next = if date.month() == 12 {
        NaiveDate::from_ymd_opt(date.year() + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 1).unwrap()
    };
    if date + Duration::days(1) == next {
        m.activity
            .as_mut().map(|a|a.make_mut())
            .unwrap()
            .households
            .as_mut()
            .unwrap()
            .completed = Some(value.clone());
    }
    value
}
pub fn validate(f: &FinanceOpening) -> Result<(), String> {
    for c in &f.opening.countries {
        let m = &c.values;
        let h = m
            .activity
            .as_ref()
            .and_then(|a| a.households.as_ref())
            .ok_or("Fehlendes Haushaltsmodell.")?;
        if !matches!(h.model_version,1|2)
            || !(0.0..=1.0).contains(&m.arbeitslosigkeit)
            || (!m.inflation.is_finite() || m.inflation <= -1.0)
            || ![
                m.bevoelkerung,
                h.initial_income,
                h.initial_gdp_per_capita,
                h.currency_anchor,
                h.net_income,
                h.price_factor,
            ]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
            || !m.bip_abs.is_finite() || m.bip_abs<0. || (m.bip_abs==0. && crate::aggregate_activity::state(m).is_none())
            || ![
                h.liquid,
                h.income_flow,
                h.consumption_flow,
                h.savings_flow,
                h.investment_flow,
                h.planned_flow,
            ]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
            || h.month.len() != 7
            || NaiveDate::parse_from_str(&format!("{}-01", h.month), "%Y-%m-%d").is_err()
        {
            return Err(format!("Ungültiges Haushaltsmodell: {}", c.country));
        }
        let a = m.activity.as_ref().unwrap();
        if ![a.birth_rate, a.death_rate]
            .iter()
            .all(|v| v.is_some_and(|r| r.is_finite() && (0.0..1.0).contains(&r)))
            || !flows(
                h.income_flow,
                h.consumption_flow,
                h.savings_flow,
                h.investment_flow,
                h.planned_flow,
            )
            || h.last_day
                .as_ref()
                .is_some_and(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").is_err())
            || h.completed.as_ref().is_some_and(|m| !valid_month(m))
        {
            return Err(format!("Ungültige Haushaltsflüsse: {}", c.country));
        }
        let b = budget(m);
        if ![b.income, b.consumption, b.savings]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
        {
            return Err("Ungültiges Haushaltsbudget.".into());
        }
    }
    Ok(())
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-10 * a.abs().max(b.abs()).max(1.0)
}
fn flows(y: f64, c: f64, s: f64, a: f64, p: f64) -> bool {
    let expected_investment = 0.30 * (y - p);
    // Income and planned consumption are accumulated independently over a
    // month. Subtracting nearly equal totals retains rounding at their scale.
    let roundoff = 64.0 * f64::EPSILON * y.max(p) * 0.30;
    [y, c, s, a, p].iter().all(|v| v.is_finite() && *v >= 0.0)
        && c <= p + 1e-10 * y.max(1.0)
        && p <= y + 1e-10 * y.max(1.0)
        && close(y, c + s)
        && (close(a, expected_investment) || (a - expected_investment).abs() <= roundoff)
}

#[cfg(test)]
#[test]
fn w133_monthly_flow_check_allows_only_roundoff_at_the_income_scale() {
    let (mut income, mut planned, mut savings, mut investment) = (0.0, 0.0, 0.0, 0.0);
    for day in 0..30 {
        let gross = 20_000_000_000.0 + f64::from(day) * 1234.0;
        let spend = if day == 29 { gross - 100.0 } else { gross };
        income += gross / 31.0;
        planned += spend / 31.0;
        savings += gross / 31.0 - spend / 31.0;
        investment += 0.30 * (gross - spend) / 31.0;
    }
    assert!(!close(investment, 0.30 * (income - planned)));
    assert!(flows(income, planned, savings, investment, planned));
    assert!(!flows(income, planned, savings, investment + 0.01, planned));
}
fn valid_month(m: &Month) -> bool {
    let Ok(date) = NaiveDate::parse_from_str(&m.date, "%Y-%m-%d") else {
        return false;
    };
    date.succ_opt()
        .is_some_and(|next| next.month() != date.month())
        && [
            m.population,
            m.working_age,
            m.employed,
            m.not_employed,
            m.net_income,
            m.price_index,
            m.liquid,
        ]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.0)
        && close(m.working_age, m.population * 0.65)
        && close(m.working_age, m.employed + m.not_employed)
        && flows(
            m.income,
            m.consumption,
            m.savings,
            m.investment_potential,
            m.planned_consumption,
        )
}
pub fn validate_at(f: &FinanceOpening, as_of: NaiveDate) -> Result<(), String> {
    validate(f)?;
    for c in &f.opening.countries {
        let h = c
            .values
            .activity
            .as_ref()
            .unwrap()
            .households
            .as_ref()
            .unwrap();
        let first = as_of.with_day(1).unwrap();
        let month = NaiveDate::parse_from_str(&format!("{}-01", h.month), "%Y-%m-%d").unwrap();
        let last = h
            .last_day
            .as_ref()
            .map(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap());
        if month > as_of
            || month < first && (as_of.day() != 1 || last != Some(as_of - Duration::days(1)))
            || last.is_some_and(|d| d != as_of - Duration::days(1))
            || last.is_none() && (as_of != month || h.income_flow != 0.0 || h.liquid < 0.0)
            || h.completed
                .as_ref()
                .is_some_and(|m| m.date >= as_of.to_string() || m.date[..7] > h.month[..])
        {
            return Err(format!(
                "Haushaltsdatum passt nicht zum Weltstand: {}",
                c.country
            ));
        }
    }
    Ok(())
}
