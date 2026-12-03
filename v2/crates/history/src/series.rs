//! Original V1 history_series resolution, dense tail and pixel budgeting.
#[cfg(test)]
#[path = "series_tests.rs"]
mod tests;
use crate::{
    duck::{Duck, literal},
    facts,
    store::{HistoryStore, ident},
};
use chrono::Duration;
use kocak_engine::history::{SemanticType, parse_date};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeriesRequest {
    pub table: String,
    pub key_column: String,
    pub key: String,
    pub value_column: String,
    pub semantic_type: SemanticType,
    #[serde(default)]
    pub from_date: Option<String>,
    #[serde(default)]
    pub to_date: Option<String>,
    #[serde(default)]
    pub pixel_budget: Option<usize>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SeriesPoint {
    pub date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    pub value: f64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub resolution: String,
}
fn number(v: &Value) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| "Ungültiger Historienwert.".into())
}
fn raw(rows: Vec<Vec<Value>>) -> Result<Vec<SeriesPoint>, String> {
    rows.into_iter()
        .filter(|r| !r[1].is_null())
        .map(|r| {
            let n = number(&r[1])?;
            Ok(SeriesPoint {
                date: r[0].as_str().ok_or("Ungültiges Datum.")?.into(),
                start: None,
                value: n,
                open: n,
                high: n,
                low: n,
                close: n,
                resolution: "raw".into(),
            })
        })
        .collect()
}
fn aggregated(rows: Vec<Vec<Value>>, resolution: &str) -> Result<Vec<SeriesPoint>, String> {
    rows.into_iter()
        .map(|r| {
            Ok(SeriesPoint {
                date: r[1].as_str().ok_or("Ungültiges Datum.")?.into(),
                start: Some(r[0].as_str().ok_or("Ungültiges Datum.")?.into()),
                open: number(&r[2])?,
                high: number(&r[3])?,
                low: number(&r[4])?,
                close: number(&r[5])?,
                value: number(&r[6])?,
                resolution: resolution.into(),
            })
        })
        .collect()
}
impl HistoryStore {
    pub fn series(&self, r: &SeriesRequest) -> Result<Vec<SeriesPoint>, String> {
        self.series_many(std::slice::from_ref(r))?
            .pop()
            .ok_or("Historienabfrage fehlt.".into())
    }
    // A page reads one immutable manifest/pending snapshot. No cross-request cache
    // or retained Duck handles: record/flush/restore are immediately visible.
    pub(crate) fn series_many(
        &self,
        requests: &[SeriesRequest],
    ) -> Result<Vec<Vec<SeriesPoint>>, String> {
        self.series_many_bounded(requests,self.display_floor()?)
    }
    pub(crate) fn series_many_bounded(&self, requests: &[SeriesRequest], floor: Option<chrono::NaiveDate>) -> Result<Vec<Vec<SeriesPoint>>,String> {
        self.series_many_data(requests,floor,&self.pending()?)
    }
    pub(crate) fn series_many_data(&self, requests: &[SeriesRequest], floor: Option<chrono::NaiveDate>, pending: &[crate::facts::Facts]) -> Result<Vec<Vec<SeriesPoint>>,String> {
        self.series_data(requests, floor, pending, None)
    }
    pub(crate) fn financial_tail_data(&self, request: &SeriesRequest, floor: chrono::NaiveDate, pending: &[crate::facts::Facts], range: usize) -> Result<Vec<SeriesPoint>, String> {
        self.series_data(std::slice::from_ref(request), Some(floor), pending, Some(range))?
            .pop().ok_or("Historienabfrage fehlt.".into())
    }
    pub(crate) fn financial_tails_data(&self, request:&SeriesRequest, floor:chrono::NaiveDate, pending:&[crate::facts::Facts], ranges:&[usize]) -> Result<std::collections::BTreeMap<usize,Result<std::sync::Arc<Vec<SeriesPoint>>,String>>,String> {
        if ranges.is_empty(){return Ok(Default::default());}
        let mut bounded=request.clone();
        let start=bounded.from_date.as_deref().map(parse_date).transpose()?;
        if start.is_none_or(|d|d<floor){bounded.from_date=Some(floor.to_string());}
        validate(&bounded)?;
        let minimum=*ranges.iter().min().unwrap();
        // A successful finite shortcut returns the entire same raw tail. Its
        // only range-dependent condition is tail.len() >= range. Preserve the
        // full-query fallback independently for wider windows that fail it.
        let shortcut=if [22,132,264].contains(&minimum){self.cached_financial_tail(&bounded,floor,pending,minimum)?.map(std::sync::Arc::new)}else{None};
        let mut full=None;
        let mut out=std::collections::BTreeMap::new();
        for &range in ranges{
            let value=if let Some(points)=shortcut.as_ref().filter(|p|p.len()>=range){Ok(points.clone())}else{
                full.get_or_insert_with(||self.series_data(std::slice::from_ref(request),Some(floor),pending,None).and_then(|mut v|v.pop().ok_or("Historienabfrage fehlt.".into())).map(std::sync::Arc::new)).clone()
            };
            out.insert(range,value);
        }
        Ok(out)
    }
    fn series_data(&self, requests: &[SeriesRequest], floor: Option<chrono::NaiveDate>, pending: &[crate::facts::Facts], tail: Option<usize>) -> Result<Vec<Vec<SeriesPoint>>,String> {
        if requests.is_empty() {
            return Ok(vec![]);
        }
        let mut bounded=Vec::with_capacity(requests.len());
        for r in requests {
            let mut r=r.clone();
            if let Some(floor)=floor {
                let start=r.from_date.as_deref().map(parse_date).transpose()?;
                if start.is_none_or(|d|d<floor) { r.from_date=Some(floor.to_string()); }
            }
            bounded.push(r);
        }
        let requests=bounded.as_slice();
        for r in requests { validate(r)?; }
        if let Some(range) = tail.filter(|n| [22,132,264].contains(n)) {
            if let Some(points) = self.cached_financial_tail(&requests[0], floor.unwrap_or(chrono::NaiveDate::MIN), pending, range)? {
                return Ok(vec![points]);
            }
        }
        let mut tables = std::collections::BTreeSet::new();
        for r in requests {
            tables.insert(r.table.as_str());
        }
        tables.insert("history_aggregate");
        let tables: Vec<_> = tables.into_iter().collect();
        let timer = crate::day_profile::begin();
        let duck = self.query_database_for_series(&self.manifest, pending, &tables, requests)?;
        crate::day_profile::end("series_sources", timer);
        let large_archive = self.manifest.parts.iter()
            .filter(|p| tables.contains(&p.table.as_str())).take(9).count() > 8;
        // A single long-lived archive also otherwise binds/scans the same
        // Parquet sources for bounds, resolution and materialization again.
        // Small raw-only requests retain their direct path.
        let materialized = requests.len() > 1 || large_archive;
        let timer = crate::day_profile::begin();
        if materialized {
            materialize(&duck, requests, &tables)?;
        }
        crate::day_profile::end("series_materialize", timer);

        let timer = crate::day_profile::begin();
        let result = requests
            .iter()
            .map(|r| {
                let mut points=series_from(&duck,r,materialized)?;
                if let Some(floor)=floor { let floor=floor.to_string(); points.retain(|p|p.start.as_deref().unwrap_or(&p.date)>=floor.as_str()); }
                Ok(points)
            })
            .collect();
        crate::day_profile::end("series_queries", timer);
        result
    }
}
// The full V1 series replaces every aggregate at/after end-519d with its
// genuine raw tail. If that tail has enough distinct dates and ALL aggregate
// rows plus raw tail fit the pixel budget, no prefix point can affect the
// final finite chart window. Count even unused/duplicate aggregates as a safe
// upper bound: no uniqueness assumption or changed resolution/rounding rule.
// Read only aggregate count/end metadata, not decades of discarded OHLC values.
#[cfg(test)]
fn financial_tail_from(duck: &Duck, r: &SeriesRequest, range: usize) -> Result<Option<Vec<SeriesPoint>>, String> {
    if !matches!(r.semantic_type, SemanticType::Price) || r.to_date.is_some() { return Ok(None); }
    let Some(start) = r.from_date.as_deref() else { return Ok(None); };
    let start = parse_date(start)?;
    let filter = raw_filter(r);
    let bounds = duck.query(&format!("SELECT max(date) FROM {} WHERE {filter}", ident(&r.table)))?;
    let metadata = duck.query(&format!("SELECT count(*)::BIGINT,max(bucket_end) FROM history_aggregate WHERE {}", aggregate_filter(r)))?;
    let end = [bounds[0][0].as_str(), metadata[0][1].as_str()].into_iter().flatten().max();
    let Some(end) = end else { return Ok(Some(vec![])); };
    let end = parse_date(end)?;
    // Short spans take the original raw-resolution path, including its own
    // pixel sampling. Keep that path unchanged instead of guessing its tail.
    if (end - start).num_days() + 1 <= 730 { return Ok(None); }
    let tail_start = start.max(end - Duration::days(519));
    let points = raw(duck.query(&format!("SELECT date,{} FROM {} WHERE {filter} AND date BETWEEN DATE {} AND DATE {} ORDER BY date", ident(&r.value_column),ident(&r.table),literal(&tail_start.to_string()),literal(&end.to_string())))?)?;
    let budget = r.pixel_budget.filter(|n| *n > 0).unwrap_or(1200).clamp(2, 2000);
    let aggregates = metadata[0][0].as_u64().ok_or("Ungültige Aggregatanzahl.")?;
    if points.len() < range || aggregates.saturating_add(points.len() as u64) > budget as u64 {
        return Ok(None);
    }
    // Duplicate raw dates would make last-write ordering relevant. Defer to
    // the complete original path in that unusual case as well.
    if points.windows(2).any(|p| p[0].date == p[1].date) { return Ok(None); }
    Ok(Some(points))
}
// Only repeated/multi-resolution work benefits from a materialized subset.
fn materialize(duck: &Duck, requests: &[SeriesRequest], tables: &[&str]) -> Result<(), String> {
    // Bind/scan Parquet once per requested source, rather than for every
    // bounds/resolution/prefix/tail query. Keep the original query semantics.
    for table in tables {
        let (columns, filters) = if *table == "history_aggregate" {
            (
                "*".into(),
                requests.iter().map(aggregate_filter).collect::<Vec<_>>(),
            )
        } else {
            let matching: Vec<_> = requests.iter().filter(|r| r.table == *table).collect();
            let mut columns = std::collections::BTreeSet::from(["date"]);
            for r in &matching {
                columns.insert(&r.key_column);
                columns.insert(&r.value_column);
            }
            (
                columns.into_iter().map(ident).collect::<Vec<_>>().join(","),
                matching.into_iter().map(raw_filter).collect(),
            )
        };
        let filters = filters
            .into_iter()
            .map(|s| format!("({s})"))
            .collect::<Vec<_>>()
            .join(" OR ");
        duck.exec(&format!("CREATE TEMP TABLE series_materialized AS SELECT {columns} FROM {} WHERE {filters}; DROP VIEW {}; ALTER TABLE series_materialized RENAME TO {}", ident(table), ident(table), ident(table)))?;
    }
    Ok(())
}
fn validate(r: &SeriesRequest) -> Result<(), String> {
    let columns = facts::schema()
        .tables
        .get(&r.table)
        .ok_or("Unbekannte Historientabelle.")?;
    if !columns.iter().any(|(n, _)| n == &r.key_column)
        || !columns.iter().any(|(n, t)| {
            n == &r.value_column && matches!(t.as_str(), "DOUBLE" | "BIGINT" | "INTEGER")
        })
        || !columns.iter().any(|(n, _)| n == "date")
    {
        return Err("Unbekannte Historienkennzahl.".into());
    }
    Ok(())
}
pub(crate) fn raw_filter(r: &SeriesRequest) -> String {
    if r.table == "portfolio_daily" && r.key == "WORLD" && r.key_column == "date" {
        "true".into()
    } else {
        let key = if r.table == "asset_daily" {
            r.key.split_once(':').map_or(r.key.as_str(), |(_, v)| v)
        } else {
            &r.key
        };
        format!("{}={}", ident(&r.key_column), literal(key))
    }
}
pub(crate) fn aggregate_filter(r: &SeriesRequest) -> String {
    let entity = if r.table == "asset_daily" && r.key_column == "ticker" && !r.key.contains(':') {
        format!("Stock:{}", r.key)
    } else {
        r.key.clone()
    };
    format!(
        "source_table={} AND entity={} AND field={}",
        literal(&r.table),
        literal(&entity),
        literal(&r.value_column)
    )
}
fn series_from(
    duck: &Duck,
    r: &SeriesRequest,
    materialized: bool,
) -> Result<Vec<SeriesPoint>, String> {
    let budget = r
        .pixel_budget
        .filter(|n| *n > 0)
        .unwrap_or(1200)
        .clamp(2, 2000);
    let semantic = serde_json::to_value(r.semantic_type)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    let filter = raw_filter(r);
    let bounds = duck.query(&format!(
        "SELECT min(date),max(date) FROM {} WHERE {filter}",
        ident(&r.table)
    ))?;
    let aggfilter = aggregate_filter(r);
    let aggbounds = duck.query(&format!(
        "SELECT min(bucket_start),max(bucket_end) FROM history_aggregate WHERE {aggfilter}"
    ))?;
    let starts: Vec<_> = [&bounds[0][0], &aggbounds[0][0]]
        .into_iter()
        .filter_map(Value::as_str)
        .collect();
    let ends: Vec<_> = [&bounds[0][1], &aggbounds[0][1]]
        .into_iter()
        .filter_map(Value::as_str)
        .collect();
    if starts.is_empty() || ends.is_empty() {
        return Ok(vec![]);
    }
    let start = parse_date(
        r.from_date
            .as_deref()
            .unwrap_or(starts.iter().min().unwrap()),
    )?;
    let end = parse_date(r.to_date.as_deref().unwrap_or(ends.iter().max().unwrap()))?;
    let span = (end - start).num_days().max(0) + 1;
    let mut resolution = if matches!(r.table.as_str(),"country_household_monthly"|"country_prices_monthly"|"country_property_monthly" | "country_energy_monthly"|"country_resource_monthly"|"bank_monthly"|"company_quarterly"|"publication_event") || span <= budget as i64 && span <= 730 {
        "raw"
    } else if span <= budget as i64 * 31 {
        "monthly"
    } else {
        "yearly"
    };
    if resolution != "raw" && !materialized {
        materialize(
            duck,
            std::slice::from_ref(r),
            &[r.table.as_str(), "history_aggregate"],
        )?;
    }
    let specific = format!("{aggfilter} AND semantic_type={}", literal(&semantic));
    if resolution=="monthly"&&duck.query(&format!("SELECT count(*)::BIGINT FROM history_aggregate WHERE {specific} AND resolution='monthly'"))?[0][0].as_i64()==Some(0){resolution="yearly";}
    let mut result = if resolution == "raw" {
        let mut points = raw(duck.query(&format!("SELECT date,{} FROM {} WHERE {filter} AND date BETWEEN DATE {} AND DATE {} ORDER BY date",ident(&r.value_column),ident(&r.table),literal(&start.to_string()),literal(&end.to_string())))?)?;
        // A sparse aggregate prefix can precede the first live observation
        // even when the requested window is small enough for raw data.
        if aggbounds[0][1].as_str().is_some_and(|d| d >= start.to_string().as_str()) {
            let before = points.first().map_or_else(|| end.succ_opt().unwrap().to_string(), |p| p.date.clone());
            let field = match r.semantic_type { SemanticType::Flow=>"sum_value", SemanticType::Rate=>"mean_value", _=>"close_value" };
            let sql = |resolution: &str| format!(
                "SELECT bucket_start,bucket_end,open_value,high_value,low_value,close_value,{field} FROM history_aggregate WHERE {specific} AND resolution={} AND bucket_end>=DATE {} AND bucket_end<DATE {} ORDER BY bucket_start",
                literal(resolution), literal(&start.to_string()), literal(&before)
            );
            let mut prefix = aggregated(duck.query(&sql("yearly"))?, "yearly")?;
            let monthly = aggregated(duck.query(&sql("monthly"))?, "monthly")?;
            if let Some(first) = monthly.first() { prefix.retain(|p| p.date < *first.start.as_ref().unwrap()); }
            prefix.extend(monthly);
            prefix.append(&mut points);
            points = prefix;
        }
        points
    } else {
        let field = match r.semantic_type {
            SemanticType::Flow => "sum_value",
            SemanticType::Rate => "mean_value",
            _ => "close_value",
        };
        let sql = format!(
            "SELECT bucket_start,bucket_end,open_value,high_value,low_value,close_value,{field} FROM history_aggregate WHERE {specific} AND resolution={} AND bucket_end>=DATE {} AND bucket_start<=DATE {} ORDER BY bucket_start",
            literal(resolution),
            literal(&start.to_string()),
            literal(&end.to_string())
        );
        let mut points = aggregated(duck.query(&sql)?, resolution)?;
        if resolution == "monthly" {
            if let Some(first) = points.first() {
                let before = first.start.as_ref().unwrap();
                let mut prefix=aggregated(duck.query(&format!("SELECT bucket_start,bucket_end,open_value,high_value,low_value,close_value,{field} FROM history_aggregate WHERE {specific} AND resolution='yearly' AND bucket_end>=DATE {} AND bucket_end<DATE {} ORDER BY bucket_start",literal(&start.to_string()),literal(before)))?,"yearly")?;
                prefix.extend(points);
                points = prefix;
            }
        }
        let tail_start = start.max(end - Duration::days(519));
        let tail=raw(duck.query(&format!("SELECT date,{} FROM {} WHERE {filter} AND date BETWEEN DATE {} AND DATE {} ORDER BY date",ident(&r.value_column),ident(&r.table),literal(&tail_start.to_string()),literal(&end.to_string())))?)?;
        if let Some(first) = tail.first() {
            points.retain(|p| p.date < first.date);
        }
        points.extend(tail);
        points
    };
    if result.len() > budget {
        let scale = (result.len() - 1) as f64 / (budget - 1) as f64;
        let indexes: std::collections::BTreeSet<usize> = (0..budget)
            .map(|i| (i as f64 * scale).round_ties_even() as usize)
            .collect();
        result = indexes.into_iter().map(|i| result[i].clone()).collect();
    }
    Ok(result)
}
