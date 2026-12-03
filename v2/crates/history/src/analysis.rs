//! Prepared read-only analysis. Capture under the session lock, execute after unlocking.
use crate::{
    read::HistoryReadSnapshot, runtime::ApplicationSession, series::SeriesRequest,
    store::history_floor,
};
use kocak_engine::{
    country_view::{self, CountryChart, PlotPoint},
    finance_chart::{self, ChartPoint, ChartView},
    global_view::{self, GlobalDetail},
    history::{SemanticType, parse_date},
    supply_view::{self, CountryShareInputs, SupplyDetail},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub struct AnalysisEpoch(AtomicBool);
impl AnalysisEpoch {
    pub fn check(&self) -> Result<(), String> {
        if self.0.load(Ordering::Acquire) {
            Err("Diese Analyse gehört zu einem inzwischen ersetzten Weltstand.".into())
        } else {
            Ok(())
        }
    }
}
pub struct Stamp {
    pub world_id: String,
    pub day: u64,
    pub date: String,
    epoch: Arc<AnalysisEpoch>,
}
impl Stamp {
    pub fn check(&self) -> Result<(), String> {
        self.epoch.check()
    }
}
/// This is also the boundary exercised by concurrent read/mutation tests.
pub fn execute_shared<P, T>(
    session: &std::sync::Mutex<ApplicationSession>,
    epoch: &Arc<AnalysisEpoch>,
    capture: impl FnOnce(&mut ApplicationSession) -> Result<P, String>,
    execute: impl FnOnce(P) -> Result<T, String>,
) -> Result<T, String> {
    epoch.check()?;
    let prepared = {
        let mut session = session
            .lock()
            .map_err(|_| "Die Welt ist momentan nicht verfügbar.".to_owned())?;
        if !Arc::ptr_eq(epoch, &session.analysis_epoch) {
            return Err("Diese Analyse gehört zu einem inzwischen ersetzten Weltstand.".into());
        }
        capture(&mut session)?
    };
    let value = execute(prepared)?;
    epoch.check()?;
    Ok(value)
}
pub struct PreparedHistory {
    pub stamp: Stamp,
    read: HistoryReadSnapshot,
    requests: Vec<SeriesRequest>,
    floor: chrono::NaiveDate,
}
impl PreparedHistory {
    pub fn execute(self) -> Result<Vec<Vec<crate::series::SeriesPoint>>, String> {
        self.stamp.check()?;
        let result = self.read.series(&self.requests, self.floor)?;
        self.stamp.check()?;
        Ok(result)
    }
    pub fn packed_bytes(&self) -> usize {
        self.read.packed_bytes()
    }
}
pub struct PreparedFinancial {
    pub stamp: Stamp,
    read: Option<HistoryReadSnapshot>,
    request: Option<SeriesRequest>,
    recent: Vec<ChartPoint>,
    range: usize,
    floor: Option<String>,
    prehistory: Option<chrono::NaiveDate>,
    cross: Option<[SeriesRequest; 2]>,
}
impl PreparedFinancial {
    fn into_points(self) -> Result<(Stamp, Vec<ChartPoint>), String> {
        self.stamp.check()?;
        let points = if let (Some(read), Some(request), Some(floor)) = (
            self.read.as_ref(),
            self.request.as_ref(),
            self.floor.as_ref(),
        ) {
            let floor_date = parse_date(floor)?;
            let older = if let Some(pair) = self.cross.as_ref() {
                let mut series = read.series(&[pair[0].clone(),pair[1].clone(),request.clone()], floor_date)?;
                let direct = series.pop().unwrap();
                let denominator = series.pop().unwrap();
                let numerator: std::collections::BTreeMap<_,_> =
                    series.pop().unwrap().into_iter().map(|p|(p.date,p.value)).collect();
                let mut values: Vec<_> = denominator.into_iter().filter_map(|mut p| {
                    let a = *numerator.get(&p.date)?;
                    let value = a / p.value;
                    p.value = value; p.open = value; p.high = value; p.low = value; p.close = value;
                    Some(p)
                }).collect();
                values.extend(direct);
                values
            } else {
                read.financial_tail(request, floor_date, if self.prehistory.is_some() {0} else {self.range})?
            }
                .into_iter()
                .map(|p| ChartPoint {
                    date: p.date,
                    value: p.value,
                    open: p.open,
                    high: p.high,
                    low: p.low,
                    close: p.close,
                    ohlc: p.resolution != "raw",
                })
                .collect();
            finance_chart::merge(older, self.recent)
                .into_iter()
                .filter(|p| p.date >= *floor)
                .collect()
        } else {
            self.recent
        };
        Ok((self.stamp, points))
    }
    pub fn execute(self) -> Result<ChartView, String> {
        let range=self.range;
        let prehistory=self.prehistory;
        let (stamp,points)=self.into_points()?;
        let result=render_financial(points,range,prehistory,&stamp.date)?;
        stamp.check()?; Ok(result)
    }
    // Share immutable source work; preserve each window's original choice
    // between a proven raw-tail shortcut and the complete sampled query.
    pub(crate) fn execute_ranges(self,ranges:&[usize])->Result<std::collections::BTreeMap<usize,Result<serde_json::Value,String>>,String>{
        self.stamp.check()?;
        if self.prehistory.is_some() {
            let prehistory = self.prehistory;
            let (stamp, points) = self.into_points()?;
            let result = ranges.iter().map(|&range| {
                let value = render_financial(points.clone(),range,prehistory,&stamp.date)
                    .and_then(|v|serde_json::to_value(v).map_err(|e|e.to_string()));
                (range,value)
            }).collect();
            stamp.check()?;
            return Ok(result);
        }
        let mut sources=std::collections::BTreeMap::new();
        if let (Some(read),Some(request),Some(floor))=(&self.read,&self.request,&self.floor){
            let older=read.financial_tails(request,parse_date(floor)?,ranges)?;
            let mut merged:Vec<(std::sync::Arc<Vec<crate::series::SeriesPoint>>,std::sync::Arc<Vec<ChartPoint>>)>=vec![];
            for (range,result)in older{
                let points=result.map(|old|{
                    if let Some((_,points))=merged.iter().find(|(key,_)|std::sync::Arc::ptr_eq(key,&old)){return points.clone();}
                    let values=old.iter().map(|p|ChartPoint{date:p.date.clone(),value:p.value,open:p.open,high:p.high,low:p.low,close:p.close,ohlc:p.resolution!="raw"}).collect();
                    let points=std::sync::Arc::new(finance_chart::merge(values,self.recent.clone()).into_iter().filter(|p|p.date>=*floor).collect::<Vec<_>>());
                    merged.push((old,points.clone()));points
                });
                sources.insert(range,points);
            }
        }else{
            let points=std::sync::Arc::new(self.recent);
            for &range in ranges{sources.insert(range,Ok(points.clone()));}
        }
        let mut out=std::collections::BTreeMap::new();
        for (range,points)in sources{
            out.insert(range,points.and_then(|p|finance_chart::chart((*p).clone(),range)).and_then(|v|serde_json::to_value(v).map_err(|e|e.to_string())));
        }
        self.stamp.check()?;Ok(out)
    }
}

fn render_financial(
    mut points: Vec<ChartPoint>, range: usize, prehistory: Option<chrono::NaiveDate>, date: &str,
) -> Result<ChartView,String> {
    let Some(live) = prehistory else { return finance_chart::chart(points,range); };
    let months = match range {22=>1,132=>6,264=>12,_=>0};
    if months > 0 {
        let cutoff = parse_date(date)?.checked_sub_months(chrono::Months::new(months))
            .ok_or("Invalid chart period.")?.to_string();
        points.retain(|p| p.date >= cutoff);
    }
    let live = live.to_string();
    let includes_history = points.first().is_some_and(|p| p.date < live);
    let mut result = finance_chart::chart(points,0)?;
    if includes_history {
        // Keep the modelled close line and expose observed live OHLC separately.
        result.interval = "Aggregate history".into();
        result.candles = result.points.iter().filter(|p| p.date >= live && p.ohlc).cloned().collect();
        let closes: Vec<_> = result.candles.iter().map(|p| p.close).collect();
        for period in [20, 50, 200] {
            result.candle_ema.insert(period.to_string(), finance_chart::ema(&closes, period));
        }
    }
    Ok(result)
}

pub struct PreparedCountry {
    pub stamp: Stamp,
    read: HistoryReadSnapshot,
    requests: Vec<SeriesRequest>,
    charts: Vec<CountryChart>,
    floor: chrono::NaiveDate,
}
impl PreparedCountry {
    pub fn select_property(mut self,property:bool)->Self {
        let pairs=self.charts.into_iter().zip(self.requests).filter(|(c,_)|c.key.starts_with("property_")==property);
        (self.charts,self.requests)=pairs.unzip();self
    }
    pub fn execute(self) -> Result<Vec<CountryChart>, String> {
        self.stamp.check()?;
        let series = self.read.series(&self.requests, self.floor)?;
        let mut charts = self.charts;
        for (chart, points) in charts.iter_mut().zip(series) {
            if !points.is_empty() && chart.key.starts_with("property_") {
                let multiplier=if chart.key.ends_with("vacancy"){100.}else{1.};
                chart.points=points.into_iter().map(|p|PlotPoint{date:p.date,value:p.value*multiplier}).collect();chart.fallback=false;
            } else if points.len() >= 2 {
                let multiplier = country_view::CHARTS
                    .iter()
                    .find(|r| r.0 == chart.key)
                    .ok_or("Länderkennzahl fehlt.")?
                    .5;
                chart.points = points
                    .into_iter()
                    .map(|p| PlotPoint {
                        date: p.date,
                        value: p.value * multiplier,
                    })
                    .collect();
                chart.fallback = false;
            }
            chart
                .points
                .retain(|p| parse_date(&p.date).is_ok_and(|d| d >= self.floor));
        }
        self.stamp.check()?;
        Ok(charts)
    }
}
pub struct PreparedGlobal {
    pub stamp: Stamp,
    read: Option<HistoryReadSnapshot>,
    requests: Vec<SeriesRequest>,
    detail: GlobalDetail,
    percent: bool,
    keep_live_growth: bool,
    opening: Option<chrono::NaiveDate>,
    range: usize,
    floor: chrono::NaiveDate,
}
impl PreparedGlobal {
    pub fn execute(self) -> Result<GlobalDetail, String> {
        self.stamp.check()?;
        let mut detail = self.detail;
        if let Some(read) = self.read {
            let mut series = read.series(&self.requests, self.floor)?;
            let opening = self.opening.map(|date| date.to_string());
            if detail.curve {
                let today = parse_date(&self.stamp.date)?.to_string();
                let mut dated = std::collections::BTreeMap::<String, [Option<f64>; 3]>::new();
                for (term, points) in series.into_iter().enumerate() {
                    for p in points.into_iter().filter(|p| p.date < today) {
                        dated.entry(p.date).or_default()[term] = Some(p.value * 100.0);
                    }
                }
                detail.curve_history = dated.into_iter().filter_map(|(date, rates)| {
                    let [Some(a), Some(b), Some(c)] = rates else { return None; };
                    let modelled = opening.as_ref().is_some_and(|d| date < *d);
                    Some(global_view::YieldCurveSnapshot { date, yields: [a, b, c], modelled })
                }).collect();
                // Keep the recent daily comparison dates and a bounded set of
                // older snapshots. Read the full resolution first so the
                // prehistory's monthly observations survive a short archive.
                const RECENT: usize = 31;
                const OLDER: usize = 89;
                if detail.curve_history.len() > RECENT + OLDER {
                    let older = detail.curve_history.len() - RECENT;
                    let selected: std::collections::BTreeSet<_> = (0..OLDER)
                        .map(|i| i * (older - 1) / (OLDER - 1)).collect();
                    let mut i = 0;
                    detail.curve_history.retain(|_| {
                        let keep = i >= older || selected.contains(&i);
                        i += 1;
                        keep
                    });
                }
                self.stamp.check()?;
                return Ok(detail);
            }
            let regimes = if global_view::VOLATILITY_AND_REGIME_KEYS.contains(&detail.key.as_str()) {
                series.pop().unwrap_or_default()
            } else { vec![] };
            let factor = if self.percent { 100.0 } else { 1.0 };
            let mut points: Vec<_> = series.into_iter().flatten()
                .map(|p| ChartPoint { date: p.date, value: p.value * factor,
                    open: p.open * factor, high: p.high * factor, low: p.low * factor,
                    close: p.close * factor, ohlc: p.resolution != "raw" }).collect();
            if self.keep_live_growth && let Some(tail) = detail.chart.points.last() {
                points.retain(|p| p.date != tail.date);
                points.push(tail.clone());
            }
            if !self.keep_live_growth && detail.key == "global_gdp_growth"
                && let Some(last) = points.last().filter(|p| opening.as_ref().is_some_and(|d| p.date < *d)) {
                detail.current = last.value / factor;
                detail.display_value = format!("{} · Modelled year-over-year", global_view::format_value(&detail.key, detail.current)?);
                detail.daily_text = "Modelled annual history".into();
            }
            let mut range = self.range;
            if opening.as_ref().is_some_and(|date| points.first().is_some_and(|p| p.date < *date)) {
                let months = match range { 22 => 1, 132 => 6, 264 => 12, _ => 0 };
                if months != 0 {
                    let cutoff = parse_date(&self.stamp.date)?.checked_sub_months(chrono::Months::new(months))
                        .unwrap_or(self.floor).to_string();
                    points.retain(|p| p.date >= cutoff);
                }
                range = 0;
            }
            let has_modelled = opening.as_ref().is_some_and(|date| points.first().is_some_and(|p| p.date < *date));
            detail.fallback = points.is_empty() || (points.len() == 1 && detail.key != "global_gdp_growth");
            detail.chart = finance_chart::chart(points, range)?;
            if !regimes.is_empty() {
                let today = parse_date(&self.stamp.date)?.to_string();
                let dates: std::collections::BTreeSet<_> = detail.chart.points.iter().map(|p| p.date.as_str()).collect();
                detail.regime_history = regimes.into_iter().filter_map(|p| {
                    if p.date >= today || !dates.contains(p.date.as_str()) { return None; }
                    let regime = global_view::market_regime_label(p.close)?;
                    let modelled = opening.as_ref().is_some_and(|date| p.date < *date);
                    Some(global_view::MarketRegimeSnapshot { date: p.date, regime, modelled })
                }).collect();
            }
            if has_modelled {
                detail.chart.interval = "Aggregate history".into();
                detail.chart.candles.clear();
                detail.chart.candle_ema.clear();
                if detail.key == "global_gdp_growth" { detail.chart.performance = None; }
            }
        }
        self.stamp.check()?;
        Ok(detail)
    }
}
pub struct PreparedSupply {
    pub stamp: Stamp,
    read: HistoryReadSnapshot,
    requests: Vec<SeriesRequest>,
    row: supply_view::SupplyRow,
    shares: CountryShareInputs,
    floor: chrono::NaiveDate,
}
impl PreparedSupply {
    pub fn execute(self) -> Result<SupplyDetail, String> {
        self.stamp.check()?;
        let (mut series,outputs)=self.read.with_reader(|reader,pending|{
            let series=reader.series_many_data(&self.requests,Some(self.floor),pending)?;
            let db=reader.query_database_for(&reader.manifest,pending,Some(&["company_output_daily","company_daily"]))?;
            let rows=db.query(&format!("SELECT o.ticker,o.code,o.quantity,c.region,c.sector FROM company_output_daily o JOIN company_daily c ON c.ticker=o.ticker AND c.date=(SELECT max(date) FROM company_daily) WHERE o.date=(SELECT max(date) FROM company_output_daily) AND o.role='Produces' AND o.code={} ORDER BY o.ticker,o.code",crate::duck::literal(&self.row.code)))?;
            let outputs=rows.into_iter().map(|r|Ok(supply_view::CompanyOutput{ticker:r[0].as_str().ok_or("Unternehmenskennung fehlt.")?.into(),code:r[1].as_str().ok_or("Güterkennung fehlt.")?.into(),quantity:r[2].as_f64().ok_or("Produktionsmenge fehlt.")?,country:r[3].as_str().ok_or("Unternehmensland fehlt.")?.into(),sector:r[4].as_str().ok_or("Unternehmensbranche fehlt.")?.into()})).collect::<Result<Vec<_>,String>>()?;
            Ok((series,outputs))
        })?;
        let produced = supply_view::smooth(
            &series
                .remove(0)
                .into_iter()
                .map(|p| p.value)
                .collect::<Vec<_>>(),
        );
        let demanded = supply_view::smooth(
            &series
                .remove(0)
                .into_iter()
                .map(|p| p.value)
                .collect::<Vec<_>>(),
        );
        let hide_countries =
            self.row.r#type == "Service" && self.row.category.contains("Crypto Network");
        let result = SupplyDetail {
            produced_change: supply_view::monthly_change(&produced),
            demanded_change: supply_view::monthly_change(&demanded),
            countries: if hide_countries {
                vec![]
            } else {
                self.shares.shares(&outputs)
            },
            row: self.row,
            produced,
            demanded,
            hide_countries,
        };
        self.stamp.check()?;
        Ok(result)
    }
}
fn request(
    table: &str,
    column: &str,
    key: String,
    field: &str,
    semantic_type: SemanticType,
    pixels: usize,
) -> SeriesRequest {
    SeriesRequest {
        table: table.into(),
        key_column: column.into(),
        key,
        value_column: field.into(),
        semantic_type,
        from_date: None,
        to_date: None,
        pixel_budget: Some(pixels),
    }
}
impl ApplicationSession {
    pub(crate) fn replace_analysis_epoch(&mut self) {
        self.view_revision = self.view_revision.wrapping_add(1);
        self.analysis_epoch.0.store(true, Ordering::Release);
        self.analysis_epoch = Default::default();
    }
    pub fn analysis_epoch(&self) -> Arc<AnalysisEpoch> {
        self.analysis_epoch.clone()
    }
    pub(crate) fn stamp(&self, id: &str) -> Result<Stamp, String> {
        let w = self.investor_world(id)?;
        Ok(Stamp {
            world_id: id.into(),
            day: w.daily.trading_days,
            date: w.finance.opening.datum.clone(),
            epoch: self.analysis_epoch.clone(),
        })
    }
    fn snapshot(&self, tables: &[&str]) -> Result<HistoryReadSnapshot, String> {
        self.history
            .as_ref()
            .ok_or("Historie fehlt.")?
            .read_snapshot(tables)
    }
    pub fn prepare_history(
        &mut self,
        id: &str,
        requests: &[SeriesRequest],
    ) -> Result<PreparedHistory, String> {
        self.investor_world(id)?;
        self.sync()?;
        let stamp = self.stamp(id)?;
        let floor = history_floor(&stamp.date)?;
        let mut tables: Vec<_> = requests.iter().map(|r| r.table.as_str()).collect();
        tables.push("history_aggregate");
        tables.sort_unstable();
        tables.dedup();
        Ok(PreparedHistory {
            stamp,
            read: self.snapshot(&tables)?,
            requests: requests.to_vec(),
            floor,
        })
    }
    pub fn prepare_financial(
        &mut self,
        id: &str,
        kind: &str,
        ticker: &str,
        range: usize,
        quantity: Option<&str>,
    ) -> Result<PreparedFinancial, String> {
        if ![0, 22, 132, 264,168].contains(&range) {
            return Err("Unbekannter V1-Zeitraum.".into());
        }
        self.investor_world(id)?;
        self.sync()?;
        self.prepare_financial_captured(id, kind, ticker, range, quantity)
    }
    // Used only after the caller has synchronized the serial capture boundary.
    pub(crate) fn prepare_financial_captured(
        &mut self,
        id: &str,
        kind: &str,
        ticker: &str,
        range: usize,
        quantity: Option<&str>,
    ) -> Result<PreparedFinancial, String> {
        if ![0, 22, 132, 264,168].contains(&range) {
            return Err("Unbekannter V1-Zeitraum.".into());
        }
        self.investor_world(id)?;
        let stamp = self.stamp(id)?;
        if range==168&&quantity.is_none(){return Ok(PreparedFinancial{stamp,read:None,request:None,recent:kocak_engine::world_clock::chart(self.investor_world(id)?,kind,ticker),range,floor:None,prehistory:None,cross:None});}
        if let Some(key) = quantity {
            let row = kocak_engine::finance_view::detail(self.investor_world(id)?, kind, ticker)?
                .supply
                .into_iter()
                .find(|r| format!("{}:{}", r.role, r.code) == key)
                .ok_or("Mengenreihe fehlt.")?;
            let recent = row
                .history
                .into_iter()
                .enumerate()
                .map(|(i, v)| ChartPoint {
                    date: (i + 1).to_string(),
                    value: v,
                    open: v,
                    high: v,
                    low: v,
                    close: v,
                    ohlc: false,
                })
                .collect();
            return Ok(PreparedFinancial {
                stamp,
                read: None,
                request: None,
                recent,
                range,
                floor: None,
                prehistory: None,
                cross: None,
            });
        }
        let timer=crate::day_profile::begin();
        let recent =
            kocak_engine::finance_view::recent_history(self.investor_world(id)?, kind, ticker)?;
        crate::day_profile::end("display_capture_recent",timer);
        let (table, column, key, field) = match kind {
            "Forex" => ("forex_daily", "pair", ticker.into(), "rate"),
            "Bond" => ("bond_daily", "symbol", ticker.into(), "price"),
            "Stock" | "Commodity" | "Crypto" | "Fund" | "Index" | "Derivative" => {
                ("asset_daily", "ticker", format!("{kind}:{ticker}"), "price")
            }
            _ => return Err("Unbekannte Anlageklasse.".into()),
        };
        let archive_floor = history_floor(&stamp.date)?;
        let floor = Some(archive_floor.to_string());
        let timer=crate::day_profile::begin();
        let request = request(table, column, key, field, SemanticType::Price, 2000);
        let date = parse_date(&stamp.date)?;
        let months = match range {22=>1,132=>6,264=>12,_=>0};
        let start = if months == 0 { archive_floor } else {
            date.checked_sub_months(chrono::Months::new(months)).unwrap_or(archive_floor)
        };
        let prehistory = kocak_engine::prehistory::fast_live_date(self.investor_world(id)?)
            .filter(|live| start < *live);
        let cross = prehistory.filter(|_| kind == "Forex").and_then(|live| {
            let (base, quote) = ticker.split_once('/')?;
            if quote == "GD" {return None;}
            let end = (live - chrono::Duration::days(1)).to_string();
            Some([base, quote].map(|currency| SeriesRequest {
                key:format!("{currency}/GD"),to_date:Some(end.clone()),..request.clone()
            }))
        });
        let read = Some(if cross.is_some() {
            self.snapshot(&["forex_daily","history_aggregate"])?
        } else {
            // A multi-range display request must retain the complete source.
            self.history.as_ref().ok_or("Historie fehlt.")?
                .read_price_snapshot(&request, if prehistory.is_some() {0} else {range})?
        });
        crate::day_profile::end("display_capture_snapshot",timer);
        Ok(PreparedFinancial {
            stamp,
            read,
            request: Some(request),
            recent,
            range,
            floor,
            prehistory,
            cross,
        })
    }
    pub fn prepare_country(
        &mut self,
        id: &str,
        region: &str,
        range: usize,
    ) -> Result<PreparedCountry, String> {
        if ![0, 365, 1825].contains(&range) {
            return Err("Unbekannter V1-Länderzeitraum.".into());
        }
        self.investor_world(id)?;
        self.sync()?;
        let stamp = self.stamp(id)?;
        let floor = history_floor(&stamp.date)?;
        let w = self.investor_world(id)?;
        let mut charts = vec![];
        let mut requests = vec![];
        for (key, _, _, _, _, _) in country_view::CHARTS {
            charts.push(country_view::chart_with_provider(
                w,
                region,
                key,
                range,
                vec![],
            )?);
            let field = match key {
                "debt_gdp" => "debt_to_gdp",
                "credit" => "credit_growth",
                _ => key,
            };
            let semantic =
                if ["gdp", "population", "trade_balance", "balance_sheet"].contains(&field) {
                    SemanticType::Level
                } else {
                    SemanticType::Rate
                };
            let mut r = request(
                "country_daily",
                "region",
                region.into(),
                field,
                semantic,
                if range == 0 { 1200 } else { range },
            );
            if range > 0 {
                r.from_date = Some(
                    (parse_date(&stamp.date)? - chrono::Duration::days(range as i64)).to_string(),
                );
            }
            requests.push(r);
        }
        if w.finance.opening.property.is_some(){for (field,title) in [("housing_price","Wohnen · Kaufpreis"),("housing_rent","Wohnen · Miete"),("housing_vacancy","Wohnen · Leerstand"),("commercial_price","Gewerbe · Kaufpreis"),("commercial_rent","Gewerbe · Miete"),("commercial_vacancy","Gewerbe · Leerstand")] {
            charts.push(CountryChart{key:format!("property_{field}"),title:title.into(),color:"#8b5cf6".into(),unit:if field.ends_with("vacancy"){ "%" }else{"Landeswährung / Einheit"}.into(),points:vec![],fallback:false});
            let mut req=request("country_property_monthly","region",region.into(),field,SemanticType::Level,600);
            if range>0{req.from_date=Some((parse_date(&stamp.date)?-chrono::Duration::days(range as i64)).to_string());}requests.push(req);
        }}
        Ok(PreparedCountry {
            stamp,
            read: self.snapshot(&["country_daily", "country_property_monthly", "history_aggregate"])?,
            requests,
            charts,
            floor,
        })
    }
    pub fn prepare_global(
        &mut self,
        id: &str,
        key: &str,
        range: usize,
    ) -> Result<PreparedGlobal, String> {
        self.investor_world(id)?;
        self.sync()?;
        let stamp = self.stamp(id)?;
        let floor = history_floor(&stamp.date)?;
        let w=self.investor_world(id)?;
        let growth=key=="global_gdp_growth"&&kocak_engine::stable_markets::enabled(w);
        let opening = kocak_engine::prehistory::fast_live_date(w).filter(|d| *d > floor);
        let definition = global_view::definition(key)?;
        let detail = global_view::detail(w, key, range, Some(vec![]))?;
        let has_live_growth = growth && !detail.chart.points.is_empty();
        let annual = growth && kocak_engine::stable_markets::global_growth_serial(w).is_some_and(|n| n >= 13);
        // The All view retains the annual archive. Short ranges can show
        // live monthly growth during the first year on its own basis.
        let historical_growth = opening.filter(|_| growth && (!has_live_growth || annual || range == 0));
        let keep_live_growth = has_live_growth && (historical_growth.is_none() || annual);
        let mut requests = Vec::new();
        let source = || request("global_macro_daily", "metric", key.into(), "value",
            global_view::history_semantic(key), 1200);
        if let Some(end) = historical_growth.and_then(|date| date.pred_opt()) {
            requests.push(SeriesRequest { to_date: Some(end.to_string()), ..source() });
        }
        if detail.curve {
            requests.extend(global_view::GOVERNMENT_YIELD_KEYS.into_iter().map(|key|
                request("global_macro_daily", "metric", key.into(), "value", SemanticType::Rate, 1200)));
        } else if !growth || keep_live_growth {
            let mut range = source();
            if keep_live_growth {
                range.from_date = Some(global_view::growth_floor(w, key).unwrap_or(floor).max(floor).to_string());
            }
            requests.push(range);
        }
        if global_view::VOLATILITY_AND_REGIME_KEYS.contains(&key) {
            requests.push(request("global_macro_daily", "metric", global_view::MARKET_REGIME_KEY.into(),
                "value", SemanticType::Level, 1200));
        }
        let read = if requests.is_empty() { None } else { Some(self.snapshot(&["global_macro_daily", "history_aggregate"])?) };
        Ok(PreparedGlobal {
            stamp,
            read,
            requests,
            detail,
            percent: definition.percent,
            keep_live_growth,
            opening,
            range,
            floor,
        })
    }
    pub fn prepare_supply(&mut self, id: &str, code: &str) -> Result<PreparedSupply, String> {
        self.investor_world(id)?;
        self.sync()?;
        let stamp = self.stamp(id)?;
        let floor = history_floor(&stamp.date)?;
        let w = self.investor_world(id)?;
        let row = supply_view::rows(w)
            .into_iter()
            .find(|r| r.code == code)
            .ok_or("Unbekanntes Lieferkettengut.")?;
        let shares = CountryShareInputs::capture(w, code);
        let requests = ["produced", "demanded"]
            .into_iter()
            .map(|m| {
                request(
                    "product_daily",
                    "code",
                    code.into(),
                    m,
                    SemanticType::Level,
                    1200,
                )
            })
            .collect();
        Ok(PreparedSupply {
            stamp,
            read: self.snapshot(&[
                "product_daily",
                "company_daily",
                "company_output_daily",
                "history_aggregate",
            ])?,
            requests,
            row,
            shares,
            floor,
        })
    }
}

pub struct PreparedCalendar {
    item:kocak_engine::calendar::EconomicCalendarItem,
    history:Option<PreparedHistory>,
    current:Vec<(String,f64)>,
}
impl PreparedCalendar {
    pub fn execute(mut self)->Result<kocak_engine::calendar::EconomicCalendarItem,String>{
        if let Some(history)=self.history{let mut values=std::collections::BTreeMap::new();for p in history.execute()?.into_iter().flatten(){values.insert(p.date,p.value);}for(date,v)in self.current{values.insert(date,v);}self.item.history=values.into_values().collect();}Ok(self.item)
    }
}
impl ApplicationSession {
    pub fn prepare_calendar(&mut self,id:&str,key:&str)->Result<PreparedCalendar,String>{
        let w=self.investor_world(id)?;
        let item=global_view::calendar_detail(w,key)?;
        if key.starts_with("mna:")||!kocak_engine::releases::enabled(w)||global_view::gdp_calendar_serial(w,&item).is_some_and(|n|n<2){return Ok(PreparedCalendar{item,history:None,current:vec![]});}
        let kind=key.split(':').next().ok_or("Unbekannter Kalendertermin.")?;
        let series_key=format!("{kind}:{}:{}",item.country,item.indicator);
        let bounds=global_view::gdp_calendar_bounds(w,&item);
        let current=w.daily.releases.as_ref().unwrap().records.get(&series_key).into_iter().flatten().filter(|n|bounds.as_ref().is_none_or(|(from,to)|n.at[..10]>=from[..]&&to.as_ref().is_none_or(|to|n.at[..10]<=to[..]))).map(|n|(n.at[..10].to_string(),n.actual)).collect();
        let request=SeriesRequest{table:"publication_event".into(),key_column:"series_key".into(),key:series_key,value_column:"actual".into(),semantic_type:SemanticType::Level,from_date:bounds.as_ref().map(|b|b.0.clone()),to_date:bounds.and_then(|b|b.1),pixel_budget:Some(6000)};
        let history=Some(self.prepare_history(id,&[request])?);Ok(PreparedCalendar{item,history,current})
    }
}
