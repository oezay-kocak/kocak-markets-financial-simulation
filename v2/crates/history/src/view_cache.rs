//! Bounded derived data only. Immutable fragments are keyed by selector/file;
//! pending projections use the exact compressed content identity, never a date alone.
use crate::{
    duck::{Duck, path_literal},
    facts::Facts,
    series::{SeriesPoint, SeriesRequest, aggregate_filter, raw_filter},
    store::{HistoryStore, Part, ident},
};
use chrono::Duration;
use kocak_engine::history::{SemanticType, parse_date};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::{Arc, Mutex},
};

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Selector {
    table: String,
    key_column: String,
    key: String,
    value_column: String,
}
impl Selector {
    fn from_request(r: &SeriesRequest) -> Option<Self> {
        if r.key.len() > 256 || r.value_column.len() > 64 {
            return None;
        }
        let key = match r.table.as_str() {
            "asset_daily" => "ticker",
            "forex_daily" => "pair",
            "bond_daily" => "symbol",
            _ => return None,
        };
        if r.key_column != key
            || !matches!(r.semantic_type, SemanticType::Price)
            || r.to_date.is_some()
        {
            return None;
        }
        Some(Self {
            table: r.table.clone(),
            key_column: r.key_column.clone(),
            key: r.key.clone(),
            value_column: r.value_column.clone(),
        })
    }
    fn request(&self) -> SeriesRequest {
        SeriesRequest {
            table: self.table.clone(),
            key_column: self.key_column.clone(),
            key: self.key.clone(),
            value_column: self.value_column.clone(),
            semantic_type: SemanticType::Price,
            from_date: None,
            to_date: None,
            pixel_budget: Some(2000),
        }
    }
    fn bytes(&self) -> usize {
        self.table.capacity()
            + self.key_column.capacity()
            + self.key.capacity()
            + self.value_column.capacity()
    }
}
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Key {
    selector: Selector,
    file: String,
}
enum Fragment {
    Raw(Vec<(String, Option<f64>)>),
    Aggregate { count: u64, end: Option<String> },
    Pending(Facts),
}
impl Fragment {
    fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + match self {
                Self::Raw(r) => {
                    r.capacity() * std::mem::size_of::<(String, Option<f64>)>()
                        + r.iter().map(|p| p.0.capacity()).sum::<usize>()
                }
                Self::Aggregate { end, .. } => end.as_ref().map_or(0, String::capacity),
                Self::Pending(f) => {
                    f.date.capacity()
                        + f.tables
                            .iter()
                            .map(|(name, rows)| {
                                name.capacity()
                                    + 128
                                    + rows.capacity()
                                        * std::mem::size_of::<Vec<serde_json::Value>>()
                                    + rows
                                        .iter()
                                        .map(|r| {
                                            r.capacity() * std::mem::size_of::<serde_json::Value>()
                                                + r.iter()
                                                    .map(|v| match v {
                                                        serde_json::Value::String(s) => {
                                                            s.capacity()
                                                        }
                                                        _ => 0,
                                                    })
                                                    .sum::<usize>()
                                        })
                                        .sum::<usize>()
                            })
                            .sum::<usize>()
                }
            }
    }
}
struct Entry {
    data: Arc<Fragment>,
    bytes: usize,
    used: u64,
}
#[derive(Default)]
struct State {
    epoch: u64,
    clock: u64,
    bytes: usize,
    hits: u64,
    misses: u64,
    entries: HashMap<Key, Entry>,
    interests: VecDeque<Selector>,
}
#[derive(Default)]
pub struct ViewCache(Mutex<State>);
#[derive(Debug, Serialize)]
pub struct CacheStats {
    pub epoch: u64,
    pub entries: usize,
    pub bytes: usize,
    pub hits: u64,
    pub misses: u64,
}
impl ViewCache {
    /// A fresh borrowed SQLite blob may reuse an already validated projection.
    /// Never decode a miss under the world lock; the original reader does that.
    pub(crate) fn captured_pending_projection(
        &self,
        epoch: u64,
        bytes: &[u8],
        request: &SeriesRequest,
    ) -> Option<Facts> {
        let selector = Selector::from_request(request)?;
        let key = Self::pending_key(&selector, bytes);
        match self.get(epoch, &key)?.as_ref() {
            Fragment::Pending(facts) => Some(facts.clone()),
            _ => None,
        }
    }
    pub(crate) fn same_pending_selector(a: &SeriesRequest, b: &SeriesRequest) -> bool {
        matches!((Selector::from_request(a), Selector::from_request(b)), (Some(a), Some(b)) if a == b)
    }
    fn pending_key(selector: &Selector, bytes: &[u8]) -> Key {
        Key {
            selector: selector.clone(),
            file: format!("pending:{:x}", Sha256::digest(bytes)),
        }
    }
    pub(crate) fn pending_projection(
        &self,
        epoch: u64,
        bytes: &[u8],
        request: &SeriesRequest,
    ) -> Result<Option<Facts>, String> {
        let Some(selector) = Selector::from_request(request) else {
            return Ok(None);
        };
        self.interest(epoch, &selector);
        let key = Self::pending_key(&selector, bytes);
        if let Some(data) = self.get(epoch, &key) {
            if let Fragment::Pending(facts) = data.as_ref() {
                return Ok(Some(facts.clone()));
            }
        }
        let facts =
            crate::read::project(bytes, &[selector.table.clone(), "history_aggregate".into()])?;
        let Some(selected) = narrow_pending(&selector, &facts) else {
            return Ok(None);
        };
        self.insert(epoch, key, Arc::new(Fragment::Pending(selected.clone())));
        Ok(Some(selected))
    }
    /// Seed only current display interests from the exact payload being journalled.
    /// A cache miss or invalid/custom shape still uses the original reader.
    pub(crate) fn warm_pending(&self, bytes: &[u8], facts: &Facts) {
        let (epoch, selectors) = match self.0.lock() {
            Ok(s) => (s.epoch, s.interests.iter().cloned().collect::<Vec<_>>()),
            Err(_) => return,
        };
        // Every selector addresses the same immutable blob. Hash its complete
        // bytes at most once in this call, without retaining a new identity cache.
        let mut identity=None;
        for selector in selectors {
            if let Some(selected) = narrow_pending(&selector, facts) {
                self.insert(
                    epoch,
                    Key { selector, file: identity.get_or_insert_with(|| format!("pending:{:x}", Sha256::digest(bytes))).clone() },
                    Arc::new(Fragment::Pending(selected)),
                );
            }
        }
    }
    pub(crate) fn epoch(&self) -> u64 {
        self.0.lock().map_or(0, |s| s.epoch)
    }
    pub(crate) fn reset(&self) {
        if let Ok(mut s) = self.0.lock() {
            let epoch = s.epoch.wrapping_add(1);
            *s = State {
                epoch,
                ..Default::default()
            };
        }
    }
    pub fn stats(&self) -> CacheStats {
        self.0
            .lock()
            .map(|s| CacheStats {
                epoch: s.epoch,
                entries: s.entries.len(),
                bytes: s.bytes,
                hits: s.hits,
                misses: s.misses,
            })
            .unwrap_or(CacheStats {
                epoch: 0,
                entries: 0,
                bytes: 0,
                hits: 0,
                misses: 0,
            })
    }
    fn interest(&self, epoch: u64, selector: &Selector) {
        if let Ok(mut s) = self.0.lock() {
            if s.epoch != epoch {
                return;
            }
            s.interests.retain(|x| x != selector);
            s.interests.push_back(selector.clone());
            while s.interests.len() > 4 {
                s.interests.pop_front();
            }
        }
    }
    fn get(&self, epoch: u64, key: &Key) -> Option<Arc<Fragment>> {
        let mut s = self.0.lock().ok()?;
        if s.epoch != epoch {
            return None;
        }
        s.clock = s.clock.wrapping_add(1);
        let clock = s.clock;
        if let Some(e) = s.entries.get_mut(key) {
            e.used = clock;
            let data = e.data.clone();
            s.hits += 1;
            Some(data)
        } else {
            s.misses += 1;
            None
        }
    }
    fn insert(&self, epoch: u64, key: Key, data: Arc<Fragment>) {
        let bytes = data.bytes()
            + key.selector.bytes()
            + key.file.capacity()
            + std::mem::size_of::<(Key, Entry)>()
            + 64;
        if bytes > MAX_BYTES {
            return;
        }
        let Ok(mut s) = self.0.lock() else {
            return;
        };
        if s.epoch != epoch {
            return;
        }
        if let Some(old) = s.entries.remove(&key) {
            s.bytes -= old.bytes;
        }
        while s.bytes + bytes > MAX_BYTES || s.entries.len() >= MAX_ENTRIES {
            let Some(old) = s
                .entries
                .iter()
                .min_by_key(|(_, e)| e.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(e) = s.entries.remove(&old) {
                s.bytes -= e.bytes;
            }
        }
        s.clock = s.clock.wrapping_add(1);
        let used = s.clock;
        s.bytes += bytes;
        s.entries.insert(key, Entry { data, bytes, used });
    }
    /// Optional prewarming uses the publisher's already prepared SELECT. A
    /// failed disposable cache fill never changes publication/acknowledgement.
    pub(crate) fn warm(&self, duck: &Duck, part: &Part, select: &str) {
        let (epoch, selectors) = match self.0.lock() {
            Ok(s) => (s.epoch, s.interests.iter().cloned().collect::<Vec<_>>()),
            Err(_) => return,
        };
        for selector in selectors {
            if part.table != selector.table && part.table != "history_aggregate" {
                continue;
            }
            let request = selector.request();
            let source = format!("({select}) AS published_source");
            let data = if part.table == "history_aggregate" {
                duck.query(&format!(
                    "SELECT count(*)::BIGINT,max(bucket_end) FROM {source} WHERE {}",
                    aggregate_filter(&request)
                ))
                .and_then(|rows| {
                    Ok(Fragment::Aggregate {
                        count: rows[0][0].as_u64().ok_or("Ungültige Aggregatanzahl.")?,
                        end: rows[0][1].as_str().map(str::to_owned),
                    })
                })
            } else {
                duck.query(&format!(
                    "SELECT date,{} FROM {source} WHERE {} ORDER BY date",
                    ident(&selector.value_column),
                    raw_filter(&request)
                ))
                .and_then(raw_rows)
            };
            if let Ok(data) = data {
                self.insert(
                    epoch,
                    Key {
                        selector,
                        file: part.file.clone(),
                    },
                    Arc::new(data),
                );
            }
        }
    }
}
fn raw_rows(rows: Vec<Vec<serde_json::Value>>) -> Result<Fragment, String> {
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        if r[0].is_null() {
            continue;
        }
        let date = r[0].as_str().ok_or("Ungültiges Datum.")?.to_owned();
        let value = if r[1].is_null() {
            None
        } else {
            Some(r[1].as_f64().ok_or("Ungültiger Historienwert.")?)
        };
        out.push((date, value));
    }
    Ok(Fragment::Raw(out))
}
fn file_name(value: &serde_json::Value) -> Result<String, String> {
    Path::new(value.as_str().ok_or("Historienpfad fehlt.")?)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .ok_or("Ungültiger Historienpfad.".into())
}
impl HistoryStore {
    pub(crate) fn cached_financial_tail(
        &self,
        r: &SeriesRequest,
        floor: chrono::NaiveDate,
        pending: &[Facts],
        range: usize,
    ) -> Result<Option<Vec<SeriesPoint>>, String> {
        let Some(selector) = Selector::from_request(r) else {
            return Ok(None);
        };
        if ![22, 132, 264].contains(&range)
            || pending.iter().any(|f| {
                f.tables
                    .get("history_aggregate")
                    .is_some_and(|v| !v.is_empty())
            })
        {
            return Ok(None);
        }
        let parts: Vec<_> = self
            .manifest
            .parts
            .iter()
            .filter(|p| p.table == r.table || p.table == "history_aggregate")
            .collect();
        if parts.len() <= 8 {
            return Ok(None);
        }
        let epoch = self.view_epoch.unwrap_or_else(|| self.view_cache.epoch());
        self.view_cache.interest(epoch, &selector);
        let mut fragments = HashMap::new();
        let mut missing = vec![];
        for part in &parts {
            let key = Key {
                selector: selector.clone(),
                file: part.file.clone(),
            };
            if let Some(data) = self.view_cache.get(epoch, &key) {
                fragments.insert(part.file.clone(), data);
            } else {
                missing.push(*part);
            }
        }
        if !missing.is_empty() {
            let duck = Duck::open(&self.library)?;
            let temp = self
                .scratch
                .clone()
                .unwrap_or_else(|| self.root.join("duck-scratch"));
            std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
            duck.exec(&format!(
                "SET temp_directory={}; SET max_temp_directory_size='128MB';",
                path_literal(&temp)?
            ))?;
            for aggregate in [false, true] {
                let selected: Vec<_> = missing
                    .iter()
                    .filter(|p| (p.table == "history_aggregate") == aggregate)
                    .copied()
                    .collect();
                if selected.is_empty() {
                    continue;
                }
                let paths = selected
                    .iter()
                    .map(|p| path_literal(&self.root.join(&p.file)))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(",");
                let mut data: HashMap<String, Fragment> = selected
                    .iter()
                    .map(|p| {
                        (
                            p.file.clone(),
                            if aggregate {
                                Fragment::Aggregate {
                                    count: 0,
                                    end: None,
                                }
                            } else {
                                Fragment::Raw(vec![])
                            },
                        )
                    })
                    .collect();
                let sql = if aggregate {
                    format!(
                        "SELECT filename,count(*)::BIGINT,max(bucket_end) FROM read_parquet([{paths}],filename=true) WHERE {} GROUP BY filename",
                        aggregate_filter(r)
                    )
                } else {
                    format!(
                        "SELECT filename,date,{} FROM read_parquet([{paths}],filename=true) WHERE {} ORDER BY date",
                        ident(&r.value_column),
                        raw_filter(r)
                    )
                };
                for row in duck.query(&sql)? {
                    let file = file_name(&row[0])?;
                    let target = data.get_mut(&file).ok_or("Abweichender Historienpfad.")?;
                    if aggregate {
                        *target = Fragment::Aggregate {
                            count: row[1].as_u64().ok_or("Ungültige Aggregatanzahl.")?,
                            end: row[2].as_str().map(str::to_owned),
                        };
                    } else if let Fragment::Raw(raw) = target {
                        if let Fragment::Raw(mut one) = raw_rows(vec![row[1..].to_vec()])? {
                            raw.append(&mut one);
                        }
                    }
                }
                for (file, value) in data {
                    let value = Arc::new(value);
                    self.view_cache.insert(
                        epoch,
                        Key {
                            selector: selector.clone(),
                            file: file.clone(),
                        },
                        value.clone(),
                    );
                    fragments.insert(file, value);
                }
            }
        }
        let columns = crate::facts::schema()
            .tables
            .get(&r.table)
            .ok_or("Historientabelle fehlt.")?;
        let key_index = columns
            .iter()
            .position(|c| c.0 == r.key_column)
            .ok_or("Historienkennung fehlt.")?;
        let value_index = columns
            .iter()
            .position(|c| c.0 == r.value_column)
            .ok_or("Historienwert fehlt.")?;
        let key = if r.table == "asset_daily" {
            r.key.split_once(':').map_or(r.key.as_str(), |(_, v)| v)
        } else {
            r.key.as_str()
        };
        let mut replaced = HashSet::new();
        let mut current = vec![];
        let mut dates: HashMap<&str, String> = HashMap::new();
        for f in pending {
            if let Some(rows) = f.tables.get(&r.table) {
                for row in rows {
                    // Canonical projected facts use schema-typed scalars. Preserve the
                    // original DuckDB coercion/error behavior for unusual custom rows.
                    if row.len() != columns.len()
                        || row.iter().zip(columns).any(|(v, c)| {
                            !v.is_null()
                                && if c.1 == "VARCHAR" || c.1 == "DATE" {
                                    !v.is_string()
                                } else {
                                    !v.is_number()
                                }
                        })
                    {
                        return Ok(None);
                    }
                    let Some(date) = row.first().and_then(|v| v.as_str()) else {
                        return Ok(None);
                    };
                    let date = if let Some(parsed) = dates.get(date) {
                        parsed.clone()
                    } else {
                        let parsed = parse_date(date)?.to_string();
                        dates.insert(date, parsed.clone());
                        parsed
                    };
                    replaced.insert(date.clone());
                    if row.get(key_index).and_then(|v| v.as_str()) == Some(key) {
                        let v = row
                            .get(value_index)
                            .ok_or("Unvollständige Historienzeile.")?;
                        current.push((
                            date,
                            if v.is_null() {
                                None
                            } else {
                                Some(v.as_f64().ok_or("Ungültiger Historienwert.")?)
                            },
                        ));
                    }
                }
            }
        }
        let mut raw = vec![];
        let mut aggregate_count = 0u64;
        let mut end: Option<String> = None;
        for part in parts {
            match fragments
                .get(&part.file)
                .ok_or("Historienfragment fehlt.")?
                .as_ref()
            {
                Fragment::Raw(rows) => {
                    raw.extend(rows.iter().filter(|(d, _)| !replaced.contains(d)).cloned())
                }
                Fragment::Aggregate { count, end: date } => {
                    aggregate_count = aggregate_count.saturating_add(*count);
                    if date.as_ref() > end.as_ref() {
                        end = date.clone();
                    }
                }
                Fragment::Pending(_) => return Err("Abweichender Historienfragmenttyp.".into()),
            }
        }
        raw.extend(current);
        for (date, _) in &raw {
            if Some(date) > end.as_ref() {
                end = Some(date.clone());
            }
        }
        let Some(end) = end else {
            return Ok(Some(vec![]));
        };
        let end = parse_date(&end)?;
        let start = r
            .from_date
            .as_deref()
            .map(parse_date)
            .transpose()?
            .unwrap_or(floor)
            .max(floor);
        if (end - start).num_days() + 1 <= 730 {
            return Ok(None);
        }
        let tail = start.max(end - Duration::days(519)).to_string();
        let end = end.to_string();
        let mut points: Vec<_> = raw
            .into_iter()
            .filter(|(date, value)| date >= &tail && date <= &end && value.is_some())
            .map(|(date, value)| {
                let v = value.unwrap();
                SeriesPoint {
                    date,
                    start: None,
                    value: v,
                    open: v,
                    high: v,
                    low: v,
                    close: v,
                    resolution: "raw".into(),
                }
            })
            .collect();
        points.sort_by(|a, b| a.date.cmp(&b.date));
        let budget = r
            .pixel_budget
            .filter(|n| *n > 0)
            .unwrap_or(1200)
            .clamp(2, 2000);
        if points.len() < range
            || aggregate_count.saturating_add(points.len() as u64) > budget as u64
            || points.windows(2).any(|p| p[0].date == p[1].date)
        {
            return Ok(None);
        }
        Ok(Some(points))
    }
}

// Keep all selected rows and one nonmatching NULL-valued row per replaced date.
// The latter preserves the original full-date mask, including foreign-only days.
// Unusual/coercible shapes retain the complete DuckDB path and its errors.
fn narrow_pending(selector: &Selector, facts: &Facts) -> Option<Facts> {
    if facts
        .tables
        .get("history_aggregate")
        .is_some_and(|r| !r.is_empty())
    {
        return None;
    }
    let columns = crate::facts::schema().tables.get(&selector.table)?;
    let key_index = columns.iter().position(|c| c.0 == selector.key_column)?;
    let key = if selector.table == "asset_daily" {
        selector
            .key
            .split_once(':')
            .map_or(selector.key.as_str(), |(_, key)| key)
    } else {
        &selector.key
    };
    let mut rows = vec![];
    let mut replaced = HashSet::new();
    if let Some(source) = facts.tables.get(&selector.table) {
        for row in source {
            if row.len() != columns.len()
                || row.iter().zip(columns).any(|(v, c)| {
                    !v.is_null()
                        && if c.1 == "VARCHAR" || c.1 == "DATE" {
                            !v.is_string()
                        } else {
                            !v.is_number()
                        }
                })
            {
                return None;
            }
            let date = row.first()?.as_str()?;
            parse_date(date).ok()?;
            if replaced.insert(date) {
                let mut mask = vec![serde_json::Value::Null; columns.len()];
                mask[0] = serde_json::Value::String(date.to_owned());
                rows.push(mask);
            }
            if row[key_index].as_str() == Some(key) {
                rows.push(row.clone());
            }
        }
    }
    Some(Facts {
        date: facts.date.clone(),
        report: facts.report,
        tables: [(selector.table.clone(), rows)].into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p34_pending_content_identity_validation_and_foreign_date_mask() {
        use serde_json::json;
        use std::io::Write;
        let cache = ViewCache::default();
        let request = SeriesRequest {
            table: "asset_daily".into(),
            key_column: "ticker".into(),
            key: "Stock:A".into(),
            value_column: "price".into(),
            semantic_type: SemanticType::Price,
            from_date: None,
            to_date: None,
            pixel_budget: Some(2000),
        };
        let mut facts = Facts {
            date: "2020-01-01".into(),
            report: false,
            tables: [(
                "asset_daily".into(),
                vec![
                    vec![
                        json!("2020-01-01"),
                        json!("A"),
                        json!("Stock"),
                        json!("A Ω"),
                        json!("GD"),
                        json!("Test"),
                        json!(1.25),
                        json!(0.),
                        json!(1.),
                        json!(0.),
                        json!(0.),
                        json!("AAA"),
                    ],
                    vec![
                        json!("2020-01-02"),
                        json!("B"),
                        json!("Stock"),
                        json!("B"),
                        json!("GD"),
                        json!("Test"),
                        json!(2.),
                        json!(0.),
                        json!(1.),
                        json!(0.),
                        json!(0.),
                        json!("AAA"),
                    ],
                ],
            )]
            .into_iter()
            .collect(),
        };
        let pack = |f: &Facts| {
            let mut w = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
            serde_json::to_writer(&mut w, f).unwrap();
            w.flush().unwrap();
            w.finish().unwrap()
        };
        let old = pack(&facts);
        let projected = cache
            .pending_projection(0, &old, &request)
            .unwrap()
            .unwrap();
        let rows = &projected.tables["asset_daily"];
        assert_eq!(rows.len(), 3);
        assert!(
            rows.iter().any(|r| r[0] == "2020-01-02" && r[1].is_null()),
            "a foreign-only date must still mask the immutable old date"
        );
        let hits = cache.stats().hits;
        assert_eq!(
            cache
                .pending_projection(0, &old, &request)
                .unwrap()
                .unwrap()
                .tables,
            projected.tables
        );
        assert_eq!(cache.stats().hits, hits + 1);
        let selectors:Vec<_>=["Stock:A","Stock:B","Stock:C","Stock:D"].into_iter().map(|key| {
            let mut request=request.clone();request.key=key.into();Selector::from_request(&request).unwrap()
        }).collect();
        for selector in &selectors {cache.interest(0,selector);}
        cache.warm_pending(&old,&facts);
        for selector in &selectors {
            let key=ViewCache::pending_key(selector,&old);
            let fragment=cache.get(0,&key).expect("all warmed interests retain their complete content identity");
            let Fragment::Pending(warmed)=fragment.as_ref() else {panic!("wrong fragment");};
            assert_eq!(warmed.tables,narrow_pending(selector,&facts).unwrap().tables);
        }
        facts.tables.get_mut("asset_daily").unwrap()[0][1] = json!("B");
        let changed = pack(&facts);
        assert_ne!(old, changed);
        cache.warm_pending(&changed, &facts);
        assert!(
            cache
                .pending_projection(0, &changed, &request)
                .unwrap()
                .unwrap()
                .tables["asset_daily"]
                .iter()
                .all(|r| r[1].is_null()),
            "same date and payload size never identify mutable content"
        );
        assert_eq!(
            cache
                .pending_projection(0, &old, &request)
                .unwrap()
                .unwrap()
                .tables,
            projected.tables,
            "old captured content stays unchanged"
        );
        facts.tables.get_mut("asset_daily").unwrap()[0][6] = json!("1.25");
        assert!(
            cache
                .pending_projection(0, &pack(&facts), &request)
                .unwrap()
                .is_none(),
            "DuckDB coercion retains its complete path"
        );
        let mut corrupt = old.clone();
        let n = corrupt.len();
        corrupt[n - 1] ^= 1;
        assert!(cache.pending_projection(0, &corrupt, &request).is_err());
        cache.reset();
        assert!(
            cache
                .pending_projection(0, &old, &request)
                .unwrap()
                .is_some()
        );
        assert_eq!(
            cache.stats().entries,
            0,
            "old snapshot cannot repopulate a new generation"
        );
    }
    #[test]
    fn p33_cache_bounds_eviction_and_old_generation_rejection() {
        let cache = ViewCache::default();
        let selector = Selector {
            table: "asset_daily".into(),
            key_column: "ticker".into(),
            key: "Stock:A".into(),
            value_column: "price".into(),
        };
        let key = |i| Key {
            selector: selector.clone(),
            file: format!("file-{i}"),
        };
        for i in 0..MAX_ENTRIES {
            cache.insert(
                0,
                key(i),
                Arc::new(Fragment::Aggregate {
                    count: 1,
                    end: Some("2020-01-01".into()),
                }),
            );
        }
        assert!(cache.get(0, &key(0)).is_some());
        cache.insert(
            0,
            key(MAX_ENTRIES),
            Arc::new(Fragment::Aggregate {
                count: 1,
                end: None,
            }),
        );
        assert!(cache.get(0, &key(1)).is_none());
        assert!(cache.get(0, &key(0)).is_some());
        assert_eq!(cache.stats().entries, MAX_ENTRIES);
        assert!(cache.stats().bytes <= MAX_BYTES);
        cache.insert(
            0,
            key(9999),
            Arc::new(Fragment::Raw(vec![("x".repeat(MAX_BYTES), Some(1.))])),
        );
        assert!(cache.get(0, &key(9999)).is_none());
        cache.reset();
        cache.insert(
            0,
            key(1),
            Arc::new(Fragment::Aggregate {
                count: 1,
                end: None,
            }),
        );
        assert_eq!(cache.stats().entries, 0);
        assert_eq!(cache.stats().bytes, 0);
        assert_eq!(cache.stats().epoch, 1);
    }
}
