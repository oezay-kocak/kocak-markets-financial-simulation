//! V1 core/history.py semantics. No retention or persistence changes.
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub const RAW_RETENTION_DAYS: usize = 730;
pub const HOT_PRICE_POINTS: usize = 520;
pub const HOT_METRIC_POINTS: usize = 900;
pub const HOT_FUND_POINTS: usize = 1040;
pub const HOT_REALIZED_EVENTS: usize = 2000;
pub const DEFAULT_PIXEL_BUDGET: usize = 1200;
pub const MAX_PIXEL_BUDGET: usize = 2000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SemanticType {
    Price,
    Level,
    Rate,
    Flow,
    Event,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryPoint {
    pub date: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticAggregate {
    pub start: String,
    pub end: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub mean: f64,
    pub total: f64,
    pub count: usize,
}

impl SemanticAggregate {
    // V1's property currently returns close for every semantic type; preserve it.
    pub fn value(&self) -> f64 {
        self.close
    }
}

pub fn parse_date(text: &str) -> Result<NaiveDate, String> {
    let result = if text.len() == 10 && text.as_bytes()[2] == b'.' && text.as_bytes()[5] == b'.' {
        NaiveDate::parse_from_str(text, "%d.%m.%Y")
    } else {
        let prefix = text.get(..10).ok_or("Invalid date")?;
        NaiveDate::parse_from_str(prefix, "%Y-%m-%d")
    };
    result.map_err(|e| e.to_string())
}

pub fn aggregate_values(
    points: &[HistoryPoint],
    semantic: SemanticType,
) -> Result<SemanticAggregate, String> {
    let mut ordered = points
        .iter()
        .map(|p| Ok((parse_date(&p.date)?, p.value)))
        .collect::<Result<Vec<_>, String>>()?;
    // Python sorts (date, value) tuples, including the value on duplicate dates.
    ordered.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    let first = ordered
        .first()
        .ok_or("Cannot aggregate an empty history bucket")?;
    let last = ordered.last().unwrap();
    let sum = ordered.iter().fold(0.0, |sum, p| sum + p.1);
    Ok(SemanticAggregate {
        start: first.0.to_string(),
        end: last.0.to_string(),
        open: first.1,
        high: ordered
            .iter()
            .map(|p| p.1)
            .fold(f64::NEG_INFINITY, f64::max),
        low: ordered.iter().map(|p| p.1).fold(f64::INFINITY, f64::min),
        close: last.1,
        mean: sum / ordered.len() as f64,
        total: if matches!(semantic, SemanticType::Flow) {
            sum
        } else {
            0.0
        },
        count: ordered.len(),
    })
}
