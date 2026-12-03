//! Existing V1 GlobalMacroView display calculations and economic calendar DTOs.
use crate::{
    calendar::EconomicCalendarItem,
    finance_chart::{self, ChartPoint, ChartView},
    world_start::GenesisWorld,
};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use chrono::{Datelike, Months, NaiveDate};

pub const GOVERNMENT_YIELD_KEYS: [&str; 3] = ["avg_3y_yield", "avg_5y_yield", "avg_10y_yield"];
pub const YIELD_CURVE_KEY: &str = "yield_curve_3y10y";
pub const MARKET_REGIME_KEY: &str = "market_regime";
pub const VOLATILITY_AND_REGIME_KEYS: [&str; 6] = [
    "vix",
    "regime_risk_score",
    "regime_inflation_score",
    "regime_growth_score",
    "regime_liquidity_score",
    "regime_credit_stress",
];

// Stable codes for the regime closing observation in the numeric archive.
const MARKET_REGIMES: [&str; 6] = [
    "Balanced", "Credit Stress", "Stagflation", "Deflation Risk", "Risk-On", "Inflation Pressure",
];

pub fn market_regime_code(label: &str) -> Option<f64> {
    MARKET_REGIMES.iter().position(|name| *name == label).map(|i| i as f64)
}

pub fn market_regime_label(code: f64) -> Option<&'static str> {
    MARKET_REGIMES.iter().enumerate().find_map(|(i, name)| (i as f64 == code).then_some(*name))
}

/// A line and its point-to-point differences must have one comparison basis.
/// Keep archived facts, but never plot the first annual value against an old
/// monthly value. The release floor is deterministic; no extra saved cache.
pub fn growth_floor(w:&GenesisWorld,key:&str)->Option<NaiveDate>{
    if key!="global_gdp_growth" || !crate::stable_markets::enabled(w){return None;}
    let serial=crate::stable_markets::global_growth_serial(w)?;
    if serial<2{return None;}
    w.finance.opening.countries.iter().filter_map(|c|{
        let s=crate::aggregate_activity::state(&c.values)?;
        let start=NaiveDate::parse_from_str(&s.start,"%Y-%m-%d").ok()?.with_day(1)?;
        let nominal=start.checked_add_months(Months::new(if serial>=13{13}else{2}))?.with_day(15)?;
        Some(crate::releases::due(nominal,&c.country).date())
    }).max()
}

pub fn history_semantic(key: &str) -> crate::history::SemanticType {
    use crate::history::SemanticType::{Level, Rate};
    match key {
        "global_m2" | "central_bank_balance_sheets" | "rrp" | "tga" | "net_liquidity" | "vix" | MARKET_REGIME_KEY => Level,
        _ => Rate,
    }
}

#[derive(Deserialize)]
pub struct MetricDefinition {
    pub key: String,
    pub label: String,
    pub impact: String,
    pub percent: bool,
    pub yield_value: bool,
}
pub fn definitions() -> &'static [MetricDefinition] {
    static C: OnceLock<Vec<MetricDefinition>> = OnceLock::new();
    C.get_or_init(|| {
        serde_json::from_str(include_str!("../data/v1-global-display.json"))
            .expect("V1 global display catalog")
    })
}
pub fn definition(key: &str) -> Result<&'static MetricDefinition, String> {
    definitions()
        .iter()
        .find(|m| m.key == key)
        .ok_or_else(|| "Unbekannte globale Kennzahl.".into())
}
pub fn change(history: &[f64], lookback: usize, key: &str) -> Result<f64, String> {
    let m = definition(key)?;
    if history.len() <= lookback {
        return Ok(0.0);
    }
    let current = history[history.len() - 1];
    let previous = history[history.len() - 1 - lookback];
    Ok(if m.percent || key == "vix" {
        (current - previous) * if m.percent { 100.0 } else { 1.0 }
    } else if previous != 0.0 {
        (current - previous) / previous * 100.0
    } else {
        0.0
    })
}
fn compact(v: f64) -> String {
    let (scale, suffix) = if v.abs() >= 1e9 {
        (1e9, "B")
    } else if v.abs() >= 1e6 {
        (1e6, "M")
    } else if v.abs() >= 1e3 {
        (1e3, "K")
    } else {
        (1.0, "")
    };
    format!("{:.2}{suffix}", v / scale)
}
pub fn format_value(key: &str, value: f64) -> Result<String, String> {
    let m = definition(key)?;
    Ok(if m.yield_value {
        format!("{:+.3}%", value * 100.0)
    } else if m.percent {
        format!("{:+.2}%", value * 100.0)
    } else if key == "vix" {
        format!("{value:.2}")
    } else {
        compact(value)
    })
}
fn format_change(key: &str, value: f64) -> Result<String, String> {
    let m = definition(key)?;
    Ok(if m.yield_value || key == "yield_curve_3y10y" {
        format!("{value:+.3} pp")
    } else if m.percent {
        format!("{value:+.2} pp")
    } else if key == "vix" {
        format!("{value:+.2}")
    } else {
        format!("{value:+.2}%")
    })
}
#[derive(Debug, Clone, Serialize)]
pub struct GlobalRow {
    pub key: String,
    pub label: String,
    pub current: f64,
    pub daily: f64,
    pub monthly: f64,
    pub display_value: String,
    pub daily_text: String,
    pub monthly_text: String,
    pub impact: String,
}
#[derive(Serialize)]
pub struct GlobalOverview {
    pub rows: Vec<GlobalRow>,
    pub kpis: Vec<GlobalRow>,
}
pub fn overview(w: &GenesisWorld) -> GlobalOverview {
    let rows: Vec<_> = definitions()
        .iter()
        .map(|m| {
            let floor=growth_floor(w,&m.key);
            let h: Vec<_> = w
                .finance
                .opening
                .global_macro_history
                .get(&m.key)
                .into_iter()
                .flatten()
                .filter(|p|floor.is_none_or(|f|crate::history::parse_date(&p.1).is_ok_and(|d|d>=f)))
                .rev()
                .take(520)
                .map(|p| p.0)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let current = w
                .finance
                .opening
                .global_macro
                .get(&m.key)
                .copied()
                .unwrap_or_else(|| h.last().copied().unwrap_or(0.0));
            let daily = change(&h, 1, &m.key).unwrap();
            let monthly = change(&h, 30, &m.key).unwrap();
            GlobalRow {
                key: m.key.clone(),
                label: m.label.clone(),
                current,
                daily,
                monthly,
                display_value: if m.key=="global_gdp_growth" && crate::stable_markets::enabled(w){crate::stable_markets::global_growth(w).map_or("Noch kein Vergleich".into(),|v|format!("{} · {}",format_value(&m.key,v).unwrap(),crate::stable_markets::global_basis(w)))}else{format_value(&m.key,current).unwrap()},
                daily_text: if m.key=="global_gdp_growth"&&crate::stable_markets::enabled(w)&&h.len()<2{"Noch kein Vergleich".into()}else{format_change(&m.key,daily).unwrap()},
                monthly_text: if m.key=="global_gdp_growth"&&crate::stable_markets::enabled(w)&&h.len()<=30{"Noch kein Vergleich".into()}else{format_change(&m.key,monthly).unwrap()},
                impact: m.impact.clone(),
            }
        })
        .collect();
    let kpis = [
        "global_m2",
        "net_liquidity",
        "avg_3y_yield",
        "avg_10y_yield",
        "global_cpi",
        "vix",
    ]
    .iter()
    .filter_map(|k| rows.iter().find(|r| r.key == *k).cloned())
    .collect();
    GlobalOverview { rows, kpis }
}
#[derive(Serialize)]
pub struct GlobalDetail {
    pub key: String,
    pub name: String,
    pub current: f64,
    pub display_value: String,
    pub daily: f64,
    pub daily_text: String,
    pub curve: bool,
    pub fallback: bool,
    pub chart: ChartView,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub curve_history: Vec<YieldCurveSnapshot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub regime_history: Vec<MarketRegimeSnapshot>,
}
#[derive(Serialize)]
pub struct MarketRegimeSnapshot {
    pub date: String,
    pub regime: &'static str,
    pub modelled: bool,
}
#[derive(Serialize)]
pub struct YieldCurveSnapshot {
    pub date: String,
    pub yields: [f64; 3],
    pub modelled: bool,
}
pub fn detail(
    w: &GenesisWorld,
    key: &str,
    range: usize,
    provider: Option<Vec<ChartPoint>>,
) -> Result<GlobalDetail, String> {
    if ![0, 22, 132, 264].contains(&range) {
        return Err("Unbekannter V1-Zeitraum.".into());
    }
    let m = definition(key)?;
    let floor=growth_floor(w,key);
    let current = w
        .finance
        .opening
        .global_macro
        .get(key)
        .copied()
        .unwrap_or(0.0);
    let recent: Vec<_> = w
        .finance
        .opening
        .global_macro_history
        .get(key)
        .into_iter()
        .flatten()
        .filter(|p|floor.is_none_or(|f|crate::history::parse_date(&p.1).is_ok_and(|d|d>=f)))
        .rev()
        .take(520)
        .map(|p| p.0)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let daily = change(&recent, 1, key)?;
    let curve = key == YIELD_CURVE_KEY;
    let mut points = if curve {
        ["3Y", "5Y", "10Y"]
            .into_iter()
            .zip(GOVERNMENT_YIELD_KEYS)
            .map(|(date, k)| {
                let v = w
                    .finance
                    .opening
                    .global_macro
                    .get(k)
                    .copied()
                    .unwrap_or(0.0)
                    * 100.0;
                ChartPoint {
                    date: date.into(),
                    value: v,
                    open: v,
                    high: v,
                    low: v,
                    close: v,
                    ohlc: false,
                }
            })
            .collect()
    } else {
        provider.unwrap_or_else(|| {
            let source = serde_json::to_value(w.finance.opening.global_macro_history.get(key))
                .unwrap_or_default();
            finance_chart::points(&source)
        })
    };
    if !curve && m.percent {
        for p in &mut points {
            p.value *= 100.0;
            p.open *= 100.0;
            p.high *= 100.0;
            p.low *= 100.0;
            p.close *= 100.0;
        }
    }
    if let Some(f)=floor {points.retain(|p|crate::history::parse_date(&p.date).is_ok_and(|d|d>=f));}
    let growth_chart=key=="global_gdp_growth"&&crate::stable_markets::enabled(w);
    if growth_chart&&crate::stable_markets::global_growth(w).is_some(){
        let date=crate::daily::today(w).to_string();let value=current*100.;
        let current=ChartPoint{date,value,open:value,high:value,low:value,close:value,ohlc:false};
        if let Some(last)=points.last_mut().filter(|p|crate::history::parse_date(&p.date).ok()==Some(crate::daily::today(w))){*last=current;}else{points.push(current);}
    }
    let fallback = !curve && points.len() < 2;
    if fallback && !growth_chart {
        let value = current * if m.percent { 100.0 } else { 1.0 };
        points = vec![
            ChartPoint {
                date: String::new(),
                value,
                open: value,
                high: value,
                low: value,
                close: value,
                ohlc: false
            };
            2
        ];
    }
    if key=="global_gdp_growth" && crate::stable_markets::enabled(w) && crate::stable_markets::global_growth(w).is_none(){points.clear();}
    let mut chart = finance_chart::chart(points, if curve { 0 } else { range })?;
    chart.ema.clear();
    chart.candle_ema.clear();
    if curve {
        chart.performance = None;
    }
    Ok(GlobalDetail {
        key: key.into(),
        name: m.label.clone(),
        current,
        display_value: if key=="global_gdp_growth" && crate::stable_markets::enabled(w){crate::stable_markets::global_growth(w).map_or("Noch kein Vergleich".into(),|v|format!("{} · {}",format_value(key,v).unwrap(),crate::stable_markets::global_basis(w)))}else{format_value(key,current)?},
        daily,
        daily_text: if growth_chart&&recent.len()<2{"Noch kein Vergleich".into()}else{format_change(key,daily)?},
        curve,
        fallback,
        chart,
        curve_history: vec![],
        regime_history: vec![],
    })
}
pub fn calendar(w: &GenesisWorld) -> Result<Vec<EconomicCalendarItem>, String> {
    if crate::releases::enabled(w){return Ok(crate::releases::calendar(w));}
    let mut rows = w.finance.opening.economic_calendar()?;
    for item in &mut rows {
        item.history.clear();
    } // List is small; fetch only the selected history separately.
    Ok(rows)
}
pub fn calendar_detail(
    w: &GenesisWorld,
    history_key: &str,
) -> Result<EconomicCalendarItem, String> {
    if crate::releases::enabled(w){
        let mut row=crate::releases::detail(w,history_key)?;
        if let Some(serial)=gdp_calendar_serial(w,&row){
            let key=format!("macro:{}:{}",row.country,row.indicator);
            let m=&w.finance.opening.countries.iter().find(|c|c.country==row.country).unwrap().values;
            row.history=w.daily.releases.as_ref().unwrap().records.get(&key).into_iter().flatten().filter(|n|crate::aggregate_activity::period_serial(m,&n.period).is_some_and(|n|n>=2 && if serial>=13{n>=13}else{n<=12})).map(|n|n.actual).collect();
            if serial<2{row.history.clear();}
        }
        return Ok(row);
    }
    w.finance
        .opening
        .economic_calendar()?
        .into_iter()
        .find(|r| r.history_key == history_key)
        .ok_or_else(|| "Dieser Kalendertermin ist nicht mehr vorhanden.".into())
}
pub fn gdp_calendar_serial(w:&GenesisWorld,item:&EconomicCalendarItem)->Option<u64>{
    if item.indicator!="BIP-Wachstum"{return None;}
    let m=&w.finance.opening.countries.iter().find(|c|c.country==item.country)?.values;
    crate::aggregate_activity::period_serial(m,&item.period)
}
pub fn gdp_calendar_bounds(w:&GenesisWorld,item:&EconomicCalendarItem)->Option<(String,Option<String>)>{
    let serial=gdp_calendar_serial(w,item)?;if serial<2{return None;}
    let m=&w.finance.opening.countries.iter().find(|c|c.country==item.country)?.values;
    let start=NaiveDate::parse_from_str(&crate::aggregate_activity::state(m)?.start,"%Y-%m-%d").ok()?.with_day(1)?;
    let due=|n|Some(crate::releases::due(start.checked_add_months(Months::new(n))?.with_day(15)?,&item.country).date());
    Some((due(if serial>=13{13}else{2})?.to_string(),if serial>=13{None}else{Some(due(13)?.pred_opt()?.to_string())}))
}
