//! Port of V1 core/economic_calendar.py, including its existing growth conventions.
use crate::history::parse_date;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarState {
    pub date: String,
    pub macro_data: BTreeMap<String, BTreeMap<String, f64>>,
    pub macro_history: BTreeMap<String, Vec<Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EconomicCalendarItem {
    #[serde(default)]
    pub basis:String,
    #[serde(default)]
    pub price_index:Option<f64>,
    #[serde(default)]
    pub monthly_change:Option<f64>,
    pub date: String,
    pub time: String,
    pub country: String,
    pub indicator: String,
    pub period: String,
    pub actual: Option<f64>,
    pub previous: Option<f64>,
    pub expected: f64,
    pub unit: String,
    pub history_key: String,
    pub history: Vec<f64>,
    pub surprise: Option<f64>,
}

impl EconomicCalendarItem {
    pub fn search_text(&self) -> String {
        format!(
            "{} {} {} {}",
            self.date, self.country, self.indicator, self.period
        )
        .to_lowercase()
    }
}

fn numeric(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn history_value(value: &Value) -> Option<f64> {
    numeric(if let Value::Array(a) = value {
        a.first()?
    } else {
        value
    })
}

fn growth(current: f64, previous: Option<f64>) -> f64 {
    match previous {
        Some(p) if p != 0.0 => (current - p) / p.abs(),
        _ => current,
    }
}

fn item(
    state: &CalendarState,
    date: NaiveDate,
    country: &str,
    indicator: &str,
    suffix: &str,
    expected: f64,
    is_growth: bool,
    is_policy: bool,
) -> EconomicCalendarItem {
    let history_key = format!("{country}_{suffix}");
    let raw = state
        .macro_history
        .get(&history_key)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut history: Vec<f64> = raw.iter().filter_map(history_value).collect();
    let target = date.format("%d.%m.%Y").to_string();
    let mut actual = raw
        .iter()
        .rev()
        .find_map(|entry| {
            let a = entry.as_array()?;
            if a.len() > 1 && a[1].as_str() == Some(&target) {
                Some(numeric(&a[0]))
            } else {
                None
            }
        })
        .flatten();
    let mut previous = history.last().copied();
    if actual.is_some() && history.len() >= 2 {
        previous = Some(history[history.len() - 2]);
    }
    if is_growth {
        actual = actual.map(|v| growth(v, previous));
        // Deliberately matches V1 even when previous points at the penultimate observation.
        previous = previous
            .filter(|_| history.len() >= 2)
            .map(|v| growth(v, Some(history[history.len() - 2])));
        if history.len() >= 2 {
            history = history
                .windows(2)
                .map(|p| growth(p[1], Some(p[0])))
                .collect();
        }
    }
    EconomicCalendarItem {
        basis:String::new(),price_index:None,monthly_change:None,
        date: target,
        time: if is_policy { "02:00 PM" } else { "08:30 AM" }.into(),
        country: country.into(),
        indicator: indicator.into(),
        period: date.format("%b").to_string().to_uppercase(),
        actual,
        previous,
        expected,
        unit: "%".into(),
        history_key,
        history,
        surprise: actual.map(|v| v - expected),
    }
}

pub fn build_economic_calendar(state: &CalendarState) -> Result<Vec<EconomicCalendarItem>, String> {
    let today = parse_date(&state.date)?;
    let report = today.with_day(15).ok_or("Invalid report date")?;
    let next = if today.month() == 12 {
        NaiveDate::from_ymd_opt(today.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1)
    }
    .ok_or("Date overflow")?;
    let month_end = next.pred_opt().ok_or("Date overflow")?;
    let mut items = Vec::with_capacity(state.macro_data.len() * 4);
    for (country, data) in &state.macro_data {
        let field = |name: &str, fallback: &str| {
            data.get(name)
                .or_else(|| data.get(fallback))
                .copied()
                .unwrap_or(0.0)
        };
        items.push(item(
            state,
            report,
            country,
            "GDP Growth YoY",
            "BIP",
            field("expected_growth", "bip_prozent"),
            true,
            false,
        ));
        items.push(item(
            state,
            report,
            country,
            "Inflation Rate YoY",
            "INF",
            field("expected_inflation", "inflation"),
            false,
            false,
        ));
        items.push(item(
            state,
            report,
            country,
            "Unemployment Rate",
            "ALO",
            field("arbeitslosigkeit", "arbeitslosigkeit"),
            false,
            false,
        ));
        items.push(item(
            state,
            month_end,
            country,
            "Policy Rate Decision",
            "ZINS",
            field("expected_rate", "zins"),
            false,
            true,
        ));
    }
    items.sort_by(|a, b| {
        // All rows belong to the same report month; dates need calendar ordering, not DD.MM sorting across months.
        a.date
            .cmp(&b.date)
            .then(a.time.cmp(&b.time))
            .then(a.country.cmp(&b.country))
            .then(a.indicator.cmp(&b.indicator))
    });
    Ok(items)
}
