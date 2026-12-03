//! Immutable, pinned history inputs. No world clone or writer connection crosses threads.
use crate::{
    facts::{Facts, Tables},
    series::{SeriesPoint, SeriesRequest},
    store::{HistoryStore, Manifest},
};
use flate2::read::GzDecoder;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use std::{
    collections::HashMap,
    fmt,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Default)]
pub(crate) struct Pins(pub Mutex<HashMap<String, usize>>);
pub(crate) fn pins_for(root: &Path) -> Result<Arc<Pins>, String> {
    static REGISTRY: OnceLock<Mutex<HashMap<PathBuf, Weak<Pins>>>> = OnceLock::new();
    let key = root.canonicalize().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let key = PathBuf::from(key.to_string_lossy().to_lowercase());
    let mut registry = REGISTRY
        .get_or_init(Default::default)
        .lock()
        .map_err(|e| e.to_string())?;
    registry.retain(|_, v| v.strong_count() > 0);
    if let Some(p) = registry.get(&key).and_then(Weak::upgrade) {
        return Ok(p);
    }
    let pins = Arc::new(Pins::default());
    registry.insert(key, Arc::downgrade(&pins));
    Ok(pins)
}
struct PinGuard {
    registry: Arc<Pins>,
    files: Vec<String>,
}
impl Drop for PinGuard {
    fn drop(&mut self) {
        if let Ok(mut counts) = self.registry.0.lock() {
            for file in &self.files {
                if let Some(n) = counts.get_mut(file) {
                    *n -= 1;
                    if *n == 0 {
                        counts.remove(file);
                    }
                }
            }
        }
    }
}
enum PendingCapture {
    Packed(Vec<u8>),
    Price { facts: Facts, source_bytes: usize },
}
pub struct HistoryReadSnapshot {
    root: PathBuf,
    library: PathBuf,
    manifest: Manifest,
    packed: Vec<PendingCapture>,
    price_selector: Option<SeriesRequest>,
    tables: Vec<String>,
    view_cache: Arc<crate::view_cache::ViewCache>,
    view_epoch: u64,
    _pins: PinGuard,
}
impl HistoryStore {
    /// Called at the existing serial application boundary. Copies compressed
    /// pending bytes and references only; parsing and SQL happen after unlock.
    pub fn read_snapshot(&self, tables: &[&str]) -> Result<HistoryReadSnapshot, String> {
        self.capture_snapshot(tables, None)
    }
    pub(crate) fn read_price_snapshot(
        &self,
        request: &SeriesRequest,
        range: usize,
    ) -> Result<HistoryReadSnapshot, String> {
        static REFERENCE: OnceLock<bool> = OnceLock::new();
        let reference = *REFERENCE.get_or_init(|| std::env::var_os("KM_P47_REFERENCE").is_some());
        let selected = (!reference && [22, 132, 264].contains(&range)).then_some(request);
        self.capture_snapshot(&[&request.table, "history_aggregate"], selected)
    }
    fn capture_snapshot(
        &self,
        tables: &[&str],
        price_selector: Option<&SeriesRequest>,
    ) -> Result<HistoryReadSnapshot, String> {
        for table in tables {
            if !crate::facts::schema().tables.contains_key(*table) {
                return Err("Unbekannte Historientabelle.".into());
            }
        }
        // Clone only selected references, preserving their original order and
        // duplicate-file pin counts. Unrelated decades need no string copies.
        let source=&self.manifest;
        let manifest=Manifest {
            version:source.version, world_id:source.world_id.clone(), history_id:source.history_id.clone(),
            parts:source.parts.iter().filter(|p|tables.contains(&p.table.as_str())).cloned().collect(),
            last_monthly:source.last_monthly.clone(), last_yearly:source.last_yearly.clone(), latest:source.latest.clone(),
        };
        let files: Vec<_> = manifest.parts.iter().map(|p| p.file.clone()).collect();
        {
            let mut counts = self.pins.0.lock().map_err(|e| e.to_string())?;
            for file in &files {
                *counts.entry(file.clone()).or_default() += 1;
            }
        }
        let guard = PinGuard {
            registry: self.pins.clone(),
            files,
        };
        let mut q = self
            .db
            .prepare("SELECT payload FROM pending ORDER BY date")
            .map_err(|e| e.to_string())?;
        let view_epoch = self.view_cache.epoch();
        let packed = q
            .query_map([], |r| {
                let raw = r.get_ref(0)?;
                let rusqlite::types::ValueRef::Blob(bytes) = raw else {
                    return r.get::<_, Vec<u8>>(0).map(PendingCapture::Packed);
                };
                // Query every current payload, in date order. Hash its complete
                // borrowed contents; never identify mutable data by date/length.
                let selected = price_selector.and_then(|request| {
                    self.view_cache.captured_pending_projection(view_epoch, bytes, request)
                });
                Ok(match selected {
                    Some(facts) => PendingCapture::Price { facts, source_bytes: bytes.len() },
                    None => PendingCapture::Packed(bytes.to_vec()),
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        if crate::day_profile::begin().is_some() {
            let mut copied_bytes = 0;
            let mut reused_bytes = 0;
            let mut reused_dates = 0;
            for capture in &packed {
                match capture {
                    PendingCapture::Packed(bytes) => copied_bytes += bytes.len(),
                    PendingCapture::Price { source_bytes, .. } => {
                        reused_bytes += source_bytes;
                        reused_dates += 1;
                    }
                }
            }
            eprintln!("{}", serde_json::json!({"display_pending_capture":true,
                "copied_bytes":copied_bytes,"reused_source_bytes":reused_bytes,"reused_dates":reused_dates}));
        }
        // Uncacheable/custom selectors and complete misses retain the fully
        // general reader, including its original validation and errors.
        let price_selector = price_selector
            .filter(|_| packed.iter().any(|p| matches!(p, PendingCapture::Price { .. })))
            .cloned();
        Ok(HistoryReadSnapshot {
            root: self.root.clone(),
            library: self.library.clone(),
            manifest,
            packed,
            price_selector,
            tables: tables.iter().map(|s| s.to_string()).collect(),
            view_cache: self.view_cache.clone(),
            view_epoch,
            _pins: guard,
        })
    }
}
impl HistoryReadSnapshot {
    pub fn packed_bytes(&self) -> usize {
        self.packed.iter().map(|p| match p {
            PendingCapture::Packed(bytes) => bytes.len(),
            PendingCapture::Price { source_bytes, .. } => *source_bytes,
        }).sum()
    }
    pub fn part_count(&self) -> usize {
        self.manifest.parts.len()
    }
    pub fn series(
        &self,
        requests: &[SeriesRequest],
        floor: chrono::NaiveDate,
    ) -> Result<Vec<Vec<SeriesPoint>>, String> {
        self.with_reader(|reader, pending| reader.series_many_data(requests, Some(floor), pending))
    }
    pub(crate) fn financial_tail(
        &self,
        request: &SeriesRequest,
        floor: chrono::NaiveDate,
        range: usize,
    ) -> Result<Vec<SeriesPoint>, String> {
        if self.price_selector.as_ref().is_some_and(|selector| {
            !crate::view_cache::ViewCache::same_pending_selector(selector, request)
        }) {
            return Err("Abweichende Auswahl für vorbereitete Preisprojektion.".into());
        }
        let timer = crate::day_profile::begin();
        let pending = self
            .packed
            .iter()
            .map(|capture| {
                let bytes = match capture {
                    PendingCapture::Packed(bytes) => bytes,
                    PendingCapture::Price { facts, .. } => return Ok(facts.clone()),
                };
                if [22, 132, 264].contains(&range) {
                    if let Some(facts) =
                        self.view_cache
                            .pending_projection(self.view_epoch, bytes, request)?
                    {
                        return Ok(facts);
                    }
                }
                project(bytes, &self.tables)
            })
            .collect::<Result<Vec<_>, String>>()?;
        crate::day_profile::end("read_pending_projection", timer);
        self.with_pending(&pending, |reader, pending| {
            reader.financial_tail_data(request, floor, pending, range)
        })
    }
    pub(crate) fn financial_tails(&self,request:&SeriesRequest,floor:chrono::NaiveDate,ranges:&[usize])->Result<std::collections::BTreeMap<usize,Result<Arc<Vec<SeriesPoint>>,String>>,String>{
        if self.price_selector.as_ref().is_some_and(|s|!crate::view_cache::ViewCache::same_pending_selector(s,request)){
            return Err("Abweichende Auswahl für vorbereitete Preisprojektion.".into());
        }
        let finite=ranges.iter().all(|r|[22,132,264].contains(r));
        if !finite&&ranges!=[0]{return Err("Abweichender Zeitraum für gemeinsame Chartquelle.".into());}
        let timer=crate::day_profile::begin();
        let pending=self.packed.iter().map(|capture|{
            let bytes=match capture{PendingCapture::Packed(bytes)=>bytes,PendingCapture::Price{facts,..}=>return Ok(facts.clone())};
            if finite{if let Some(facts)=self.view_cache.pending_projection(self.view_epoch,bytes,request)?{return Ok(facts);}}
            project(bytes,&self.tables)
        }).collect::<Result<Vec<_>,String>>()?;
        crate::day_profile::end("read_pending_projection",timer);
        self.with_pending(&pending,|reader,pending|reader.financial_tails_data(request,floor,pending,ranges))
    }
    pub(crate) fn with_reader<T>(
        &self,
        run: impl FnOnce(&HistoryStore, &[Facts]) -> Result<T, String>,
    ) -> Result<T, String> {
        let timer = crate::day_profile::begin();
        let pending = self
            .packed
            .iter()
            .map(|b| match b {
                PendingCapture::Packed(bytes) => project(bytes, &self.tables),
                PendingCapture::Price { .. } => Err("Preisprojektion benötigt ihren vorbereiteten Preisleser.".into()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        crate::day_profile::end("read_pending_projection", timer);
        self.with_pending(&pending, run)
    }
    fn with_pending<T>(
        &self,
        pending: &[Facts],
        run: impl FnOnce(&HistoryStore, &[Facts]) -> Result<T, String>,
    ) -> Result<T, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let scratch = self.root.join(format!(
            "duck-read-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let db = rusqlite::Connection::open_in_memory().map_err(|e| e.to_string())?;
        std::fs::create_dir(&scratch).map_err(|e| e.to_string())?;
        let reader = HistoryStore {
            root: self.root.clone(),
            library: self.library.clone(),
            db,
            _lease: None,
            background: None,
            async_publication: false,
            manifest: self.manifest.clone(),
            save_path: PathBuf::new(),
            pins: self._pins.registry.clone(),
            scratch: Some(scratch),
            view_cache: self.view_cache.clone(),
            view_epoch: Some(self.view_epoch),
        };
        let timer = crate::day_profile::begin();
        let result = run(&reader, pending);
        crate::day_profile::end("read_series", timer);
        result
    }
}

// Skip unused JSON tables while decoding, instead of expanding all daily facts
// once for every independent chart. Row order and values of selected tables stay exact.
struct FactSeed<'a>(&'a [String]);
struct TableSeed<'a>(&'a [String]);
impl<'de> DeserializeSeed<'de> for TableSeed<'_> {
    type Value = Tables;
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Tables, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for TableSeed<'_> {
    type Value = Tables;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("history tables")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> Result<Tables, M::Error> {
        let mut out = Tables::new();
        while let Some(key) = m.next_key::<String>()? {
            if self.0.contains(&key) {
                out.insert(key, m.next_value()?);
            } else {
                m.next_value::<IgnoredAny>()?;
            }
        }
        Ok(out)
    }
}
impl<'de> DeserializeSeed<'de> for FactSeed<'_> {
    type Value = Facts;
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Facts, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for FactSeed<'_> {
    type Value = Facts;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("history facts")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> Result<Facts, M::Error> {
        let (mut date, mut report, mut tables) = (None, None, None);
        while let Some(key) = m.next_key::<String>()? {
            match key.as_str() {
                "date" => date = Some(m.next_value()?),
                "report" => report = Some(m.next_value()?),
                "tables" => tables = Some(m.next_value_seed(TableSeed(self.0))?),
                _ => {
                    m.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(Facts {
            date: date.ok_or_else(|| de::Error::missing_field("date"))?,
            report: report.ok_or_else(|| de::Error::missing_field("report"))?,
            tables: tables.ok_or_else(|| de::Error::missing_field("tables"))?,
        })
    }
}
pub(crate) fn project(bytes: &[u8], tables: &[String]) -> Result<Facts, String> {
    // Slice parsing can skip unused JSON tables in blocks instead of visiting
    // every byte through the streaming deserializer. Keep the exact existing
    // per-date decompression limit, including an extra byte to detect overflow.
    // Only one raw date buffer lives at a time; no cross-request cache.
    let mut raw = Vec::new();
    GzDecoder::new(bytes)
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    if raw.len() > 64 * 1024 * 1024 {
        return Err("Historienpuffer zu groß.".into());
    }
    let mut decoder = serde_json::Deserializer::from_slice(&raw);
    let facts = FactSeed(tables)
        .deserialize(&mut decoder)
        .map_err(|e| e.to_string())?;
    decoder.end().map_err(|e| e.to_string())?;
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }
    #[test]
    fn p47_captured_price_hit_matches_original_and_mutable_sql_keeps_freshness() {
        use kocak_engine::history::{SemanticType, parse_date};
        use serde_json::json;
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let plan = workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
        let root = plan.parent().unwrap().join(format!("checks/p47-captured-price-{}", std::process::id()));
        let library = workspace.join(".cache/duckdb/1.4.4/duckdb.dll");
        let mut store = HistoryStore::open(&root, &library, &root.join("unused.sqlite")).unwrap();
        store.manifest = Manifest { version: 1, world_id: "p47".into(), history_id: "p47".into(),
            parts: vec![], last_monthly: None, last_yearly: None, latest: None };
        let request = SeriesRequest {
            table: "asset_daily".into(), key_column: "ticker".into(), key: "Stock:A".into(),
            value_column: "price".into(), semantic_type: SemanticType::Price,
            from_date: None, to_date: None, pixel_budget: Some(2000),
        };
        let row = |date: &str, ticker: &str, price: f64| vec![
            json!(date), json!(ticker), json!("Stock"), json!(ticker), json!("GD"), json!("Test"),
            json!(price), json!(0.), json!(1.), json!(0.), json!(0.), json!("AAA"),
        ];
        let mut facts = Facts { date: "2020-01-02".into(), report: false,
            tables: [("asset_daily".into(), vec![row("2020-01-01", "A", 1.), row("2020-01-02", "B", 2.)])].into_iter().collect() };
        let archived = Facts { date: "2020-01-02".into(), report: false,
            tables: [("asset_daily".into(), vec![row("2020-01-02", "A", 5.)])].into_iter().collect() };
        store.record(&archived).unwrap();
        store.flush().unwrap();
        let blob = gzip(&serde_json::to_vec(&facts).unwrap());
        store.db.execute("INSERT INTO pending VALUES(?1,?2)", rusqlite::params![facts.date, blob]).unwrap();
        let epoch = store.view_cache.epoch();
        store.view_cache.pending_projection(epoch, &blob, &request).unwrap().unwrap();
        let tables = ["asset_daily", "history_aggregate"];
        let raw = store.read_snapshot(&tables).unwrap();
        let captured = store.capture_snapshot(&tables, Some(&request)).unwrap();
        assert!(!store.pins.0.lock().unwrap().is_empty());
        assert_eq!(raw.packed_bytes(), captured.packed_bytes());
        let PendingCapture::Price { facts: selected, .. } = &captured.packed[0] else { panic!("not a cached hit"); };
        assert!(selected.tables["asset_daily"].iter().any(|r| r[0] == "2020-01-02" && r[1].is_null()));
        let floor = parse_date("1970-01-01").unwrap();
        for range in [22, 132, 264] {
            assert_eq!(raw.financial_tail(&request, floor, range).unwrap(), captured.financial_tail(&request, floor, range).unwrap());
        }
        let mut other = request.clone(); other.key = "Stock:B".into();
        assert!(captured.financial_tail(&other, floor, 22).unwrap_err().contains("Abweichende Auswahl"));
        let mut uncacheable = request.clone(); uncacheable.key = "x".repeat(257);
        let fallback = store.capture_snapshot(&tables, Some(&uncacheable)).unwrap();
        assert!(fallback.price_selector.is_none());
        assert!(fallback.financial_tail(&uncacheable, floor, 22).unwrap().is_empty());
        drop(fallback);
        assert!(store.read_price_snapshot(&request, 0).unwrap().packed.iter().all(|p| matches!(p, PendingCapture::Packed(_))));
        facts.tables.get_mut("asset_daily").unwrap()[0][6] = json!(9.);
        let replacement = gzip(&serde_json::to_vec(&facts).unwrap());
        store.db.execute("UPDATE pending SET payload=?1", [&replacement]).unwrap();
        let fresh = store.capture_snapshot(&tables, Some(&request)).unwrap();
        assert!(matches!(&fresh.packed[0], PendingCapture::Packed(_)), "mutable SQL must miss the old content identity");
        assert_eq!(fresh.financial_tail(&request, floor, 22).unwrap()[0].value, 9.);
        store.flush().unwrap();
        assert_eq!(captured.financial_tail(&request, floor, 22).unwrap().len(), 1, "foreign-date mask still suppresses the archived A quote after publication");
        store.view_cache.reset();
        assert_eq!(captured.financial_tail(&request, floor, 22).unwrap()[0].value, 1., "a captured read remains immutable after replacement/eviction");
        let invalid = gzip(b"not JSON");
        store.db.execute("INSERT OR REPLACE INTO pending VALUES(?1,?2)", rusqlite::params![facts.date, invalid]).unwrap();
        let deferred_error = store.capture_snapshot(&tables, Some(&request)).unwrap();
        assert!(matches!(&deferred_error.packed[0], PendingCapture::Packed(_)));
        assert!(deferred_error.financial_tail(&request, floor, 22).is_err(), "miss decoding/errors remain outside capture");
        drop((raw, captured, fresh, deferred_error));
        assert!(store.pins.0.lock().unwrap().is_empty());
    }
    #[test]
    fn p31_project_preserves_selected_json_and_exact_decompression_boundary() {
        let selected = vec!["asset_daily".to_owned()];
        let raw = br#"{"date":"1990-01-01","report":false,"tables":{"asset_daily":[["x\u0000\u03a9",0.010000000000000002,null]],"unused":[[1,2,3]]}}"#;
        let result = project(&gzip(raw), &selected).unwrap();
        let full: Facts = serde_json::from_slice(raw).unwrap();
        assert_eq!(result.tables["asset_daily"], full.tables["asset_daily"]);
        assert!(!result.tables.contains_key("unused"));
        let mut invalid = raw.to_vec();
        invalid.extend_from_slice(b" false");
        assert!(project(&gzip(&invalid), &selected).is_err());
        let mut corrupt = gzip(raw);
        let last = corrupt.len() - 1;
        corrupt[last] ^= 1;
        assert!(project(&corrupt, &selected).is_err());
        // JSON whitespace is valid but still counts against the unchanged cap.
        let mut boundary = raw.to_vec();
        boundary.resize(64 * 1024 * 1024, b' ');
        assert_eq!(
            project(&gzip(&boundary), &selected).unwrap().tables,
            result.tables
        );
        boundary.push(b' ');
        assert!(
            project(&gzip(&boundary), &selected)
                .unwrap_err()
                .contains("zu groß")
        );
    }
}
