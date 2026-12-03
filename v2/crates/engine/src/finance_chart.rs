//! Display transformations from V1 chart_series.py and fundamentals. No world mutation.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChartPoint {
    pub date: String,
    pub value: f64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub ohlc: bool,
}
pub fn points(data: &Value) -> Vec<ChartPoint> {
    data.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let a = p.as_array()?;
            let value = a.first()?.as_f64()?;
            let date = a.get(1).and_then(Value::as_str).unwrap_or("");
            let date =
                crate::history::parse_date(date).map_or_else(|_| date.into(), |d| d.to_string());
            let open = a.get(3).and_then(Value::as_f64).unwrap_or(value);
            Some(ChartPoint {
                date,
                value,
                open,
                high: a
                    .get(4)
                    .and_then(Value::as_f64)
                    .unwrap_or(value)
                    .max(open)
                    .max(value),
                low: a
                    .get(5)
                    .and_then(Value::as_f64)
                    .unwrap_or(value)
                    .min(open)
                    .min(value),
                close: value,
                ohlc: a.len() >= 6,
            })
        })
        .collect()
}
pub fn merge(older: Vec<ChartPoint>, recent: Vec<ChartPoint>) -> Vec<ChartPoint> {
    let mut dated = BTreeMap::new();
    let mut undated = vec![];
    for p in older.into_iter().chain(recent) {
        if p.date.is_empty() {
            undated.push(p);
        } else {
            dated.insert(p.date.clone(), p);
        }
    }
    undated.extend(dated.into_values());
    undated
}
#[derive(Debug, Serialize)]
pub struct ChartView {
    pub points: Vec<ChartPoint>,
    pub candles: Vec<ChartPoint>,
    pub interval: String,
    pub ema: BTreeMap<String, Vec<f64>>,
    pub candle_ema: BTreeMap<String, Vec<f64>>,
    pub performance: Option<f64>,
}
pub fn ema(values: &[f64], period: usize) -> Vec<f64> {
    let Some(first) = values.first() else {
        return vec![];
    };
    let alpha = 2.0 / (period.max(1) as f64 + 1.0);
    let mut current = *first;
    let mut out = vec![current];
    for v in &values[1..] {
        current = *v * alpha + current * (1.0 - alpha);
        out.push(current);
    }
    out
}
pub fn chart(mut points: Vec<ChartPoint>, range: usize) -> Result<ChartView, String> {
    if range==168{let values:Vec<_>=points.iter().map(|p|p.value).collect();let performance=values.first().zip(values.last()).map(|(a,b)|(b/a-1.0)*100.0);return Ok(ChartView{candles:points.clone(),points,interval:"Hourly".into(),ema:Default::default(),candle_ema:Default::default(),performance});}
    if ![0, 22, 132, 264].contains(&range) {
        return Err("Unbekannter V1-Zeitraum.".into());
    }
    if range > 0 && points.len() > range {
        points.drain(..points.len() - range);
    }
    let n = points.len();
    let (bucket, interval) = if n <= 45 || range == 22 {
        (1, "Daily")
    } else if n <= 180 || range == 132 {
        (3, "Weekly")
    } else if range == 0 && n > 756 {
        (126, "Yearly")
    } else {
        (10, "Monthly")
    };
    let mut candles = vec![];
    if n >= 2 {
        let mut previous = points[0].value;
        for part in points[usize::from(bucket == 1)..].chunks(bucket) {
            let close = part.last().unwrap().value;
            let (open, high, low) = if part.iter().any(|p| p.ohlc) {
                (
                    part[0].open,
                    part.iter()
                        .map(|p| p.high)
                        .fold(f64::NEG_INFINITY, f64::max),
                    part.iter().map(|p| p.low).fold(f64::INFINITY, f64::min),
                )
            } else {
                let high = part.iter().map(|p| p.value).fold(previous, f64::max);
                let low = part.iter().map(|p| p.value).fold(previous, f64::min);
                let wick = (high - low)
                    .max((close - previous).abs())
                    .max(close * 0.002)
                    * 0.35;
                (previous, high + wick, (low - wick).max(0.0))
            };
            candles.push(ChartPoint {
                date: part.last().unwrap().date.clone(),
                value: close,
                open,
                high,
                low,
                close,
                ohlc: true,
            });
            previous = close;
        }
    }
    let overlays = |p: &[ChartPoint]| {
        let values: Vec<_> = p.iter().map(|p| p.value).collect();
        [20, 50, 200]
            .into_iter()
            .map(|period| (period.to_string(), ema(&values, period.min(values.len()))))
            .collect()
    };
    let performance = points
        .first()
        .filter(|p| n >= 2 && p.value != 0.0)
        .map(|p| (points.last().unwrap().value / p.value - 1.0) * 100.0);
    Ok(ChartView {
        ema: overlays(&points),
        candle_ema: overlays(&candles),
        points,
        candles,
        interval: interval.into(),
        performance,
    })
}
