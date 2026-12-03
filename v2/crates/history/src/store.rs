use crate::{
    duck::{Duck, literal, path_literal},
    facts::{self, Facts},
};
use chrono::{Datelike, Duration, Months, NaiveDate};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashSet},
    fs,
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::Duration as Wait,
};
fn error(e: impl std::fmt::Display) -> String {
    format!("Historie: {e}")
}
const MAX_COARSE_HOUSEHOLDS:usize=193*13;
const OPERATING_JOURNAL_LIMIT: i64 = 2 * 1024 * 1024;

pub(crate) struct PrehistoryWriter {
    duck: Duck,
    types: Vec<String>,
    ends: std::collections::BTreeMap<(&'static str, i32), NaiveDate>,
}

impl PrehistoryWriter {
    pub(crate) fn append(
        &mut self,
        bucket: &kocak_engine::prehistory::Bucket,
        values: Vec<kocak_engine::prehistory::AggregateValue>,
    ) -> Result<(), String> {
        let start = bucket.start.to_string();
        let end = bucket.end.to_string();
        let rows: Vec<_> = values.into_iter().map(|(table, entity, field, kind, value)| {
            use serde_json::json;
            [json!(table),json!(entity),json!(field),json!(kind),json!(bucket.resolution),
             json!(start),json!(end),json!(value),json!(value),json!(value),json!(value),json!(value),json!(0.),json!(1)]
        }).collect();
        self.duck.append_publisher_rows("buffer_history_aggregate", &self.types, rows.iter().map(|r| r.as_slice()))?;
        self.ends.insert((bucket.resolution, bucket.start.year()), bucket.end);
        Ok(())
    }
}
#[cfg(test)]
#[path = "sqlite_tests.rs"]
mod sqlite_tests;
fn configure_operating(db: &Connection) -> Result<(), String> {
    // Keep the rollback journal inode instead of deleting/recreating it for
    // every date. EXTRA, SQL transaction boundaries and crash recovery stay in
    // force. The limit applies after commit, never to a live/hot journal.
    let mode: String = db.query_row("PRAGMA journal_mode=PERSIST", [], |r| r.get(0)).map_err(error)?;
    if mode != "persist" { return Err("Historienjournal konnte nicht eingerichtet werden.".into()); }
    db.pragma_update(None, "synchronous", "EXTRA").map_err(error)?;
    db.pragma_update(None, "journal_size_limit", OPERATING_JOURNAL_LIMIT).map_err(error)?;
    Ok(())
}
fn publish_rename(from: &Path, to: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        }
        // Rust's filesystem operations accept extended Windows paths; the
        // direct Win32 rename must receive the same form for nested app-data
        // directories and content-addressed history filenames above MAX_PATH.
        let source = from.canonicalize().map_err(error)?;
        let target = to
            .parent()
            .ok_or("Historienpfad fehlt.")?
            .canonicalize()
            .map_err(error)?
            .join(to.file_name().ok_or("Historiendatei fehlt.")?);
        let a: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
        let b: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: valid NUL-terminated paths, synchronous call, no replacement
        // of an existing destination. WRITE_THROUGH completes the file move.
        if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 8) } == 0 {
            return Err(error(std::io::Error::last_os_error()));
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to).map_err(error)?;
        fs::File::open(to.parent().ok_or("Historienpfad fehlt.")?)
            .map_err(error)?
            .sync_all()
            .map_err(error)?;
    }
    Ok(())
}
pub(crate) fn ident(s: &str) -> String {
    format!("\"{s}\"")
}
fn sql_columns(table: &str) -> Result<String, String> {
    let cols = facts::schema()
        .tables
        .get(table)
        .ok_or("Unbekannte Historientabelle.")?;
    Ok(cols
        .iter()
        .map(|(n, t)| format!("{} {t}", ident(n)))
        .collect::<Vec<_>>()
        .join(","))
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub table: String,
    pub bucket: String,
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub world_id: String,
    pub history_id: String,
    pub parts: Vec<Part>,
    pub last_monthly: Option<String>,
    pub last_yearly: Option<String>,
    pub latest: Option<String>,
}
pub struct HistoryStore {
    pub(crate) root: PathBuf,
    pub(crate) library: PathBuf,
    pub(crate) db: Connection,
    pub(crate) _lease: Option<Connection>,
    pub(crate) background: Option<std::thread::JoinHandle<Result<PreparedBatch, String>>>,
    pub(crate) async_publication: bool,
    pub manifest: Manifest,
    pub(crate) save_path: PathBuf,
    pub(crate) pins: std::sync::Arc<crate::read::Pins>,
    pub(crate) scratch: Option<PathBuf>,
    pub(crate) view_cache: std::sync::Arc<crate::view_cache::ViewCache>,
    pub(crate) view_epoch: Option<u64>,
}
pub(crate) struct PreparedBatch { base: Manifest, manifest: Manifest, captured: Vec<(String, Vec<u8>)> }
/// Calendar boundary shared by archive maintenance and all display series.
pub(crate) fn history_floor(date: &str) -> Result<NaiveDate, String> {
    Ok(kocak_engine::history::parse_date(date)?.checked_sub_months(Months::new(600)).unwrap_or(NaiveDate::MIN))
}
impl Drop for HistoryStore {
    fn drop(&mut self) {
        // Keep the directory's writer lease until its own publisher has stopped.
        // Uncommitted products stay registered; the durable pending prefix remains.
        self.discard_background();
        if let Some(scratch)=self.scratch.take() { let _=fs::remove_dir(scratch); }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PublishPhase {
    FileSynced,
    HeadCommitted,
}
impl HistoryStore {
    pub fn open(root: &Path, library: &Path, save_path: &Path) -> Result<Self, String> {
        fs::create_dir_all(root).map_err(error)?;
        // One writer per application data directory. Keep this separate from
        // the operating database so file ownership reservations can be committed
        // before COPY/rename and recovered after a killed process.
        let lease = Connection::open(root.join("writer-lock.sqlite")).map_err(error)?;
        lease.busy_timeout(Wait::from_millis(250)).map_err(error)?;
        lease
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS writer_lock (id INTEGER PRIMARY KEY); BEGIN EXCLUSIVE;",
            )
            .map_err(|_| {
                "Die Historie wird bereits von einer anderen Anwendung verwendet.".to_owned()
            })?;
        let db = Connection::open(root.join("operating.sqlite")).map_err(error)?;
        db.busy_timeout(Wait::from_secs(2)).map_err(error)?;
        let app: i32 = db
            .pragma_query_value(None, "application_id", |r| r.get(0))
            .map_err(error)?;
        let tables: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table'",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        if app != 0x4b4d4831 && !(app == 0 && tables == 0) {
            return Err("Unbekanntes Historienverzeichnis.".into());
        }
        configure_operating(&db)?;
        db.execute_batch("PRAGMA application_id=1263355953; CREATE TABLE IF NOT EXISTS head (id INTEGER PRIMARY KEY CHECK(id=1), manifest TEXT NOT NULL); CREATE TABLE IF NOT EXISTS pending (date TEXT PRIMARY KEY,payload BLOB NOT NULL); CREATE TABLE IF NOT EXISTS owned (file TEXT PRIMARY KEY);").map_err(error)?;
        let text: Option<String> = db
            .query_row("SELECT manifest FROM head WHERE id=1", [], |r| r.get(0))
            .optional()
            .map_err(error)?;
        let manifest = if let Some(t) = text {
            serde_json::from_str(&t).map_err(error)?
        } else {
            Manifest {
                version: 1,
                world_id: String::new(),
                history_id: String::new(),
                parts: vec![],
                last_monthly: None,
                last_yearly: None,
                latest: None,
            }
        };
        Ok(Self {
            root: root.to_owned(),
            library: library.to_owned(),
            db,
            _lease: Some(lease),
            background: None,
            async_publication: false,
            pins: crate::read::pins_for(root)?,
            scratch: None,
            view_cache: Default::default(),
            view_epoch: None,
            manifest,
            save_path: save_path.to_owned(),
        })
    }
    pub fn start(&mut self, world: &kocak_engine::world_start::GenesisWorld) -> Result<(), String> {
        self.discard_background();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(error)?
            .as_nanos();
        let manifest = Manifest {
            version: 1,
            world_id: world.config.world_id.clone(),
            history_id: format!("history-{}-{stamp}", std::process::id()),
            parts: vec![],
            last_monthly: None,
            last_yearly: None,
            latest: None,
        };
        let facts = facts::project(world, true)?;
        let blob = pack(&facts)?;
        let tx = self.db.transaction().map_err(error)?;
        tx.execute("DELETE FROM pending", []).map_err(error)?;
        tx.execute(
            "INSERT OR REPLACE INTO pending VALUES(?1,?2)",
            params![facts.date, blob],
        )
        .map_err(error)?;
        tx.execute(
            "INSERT OR REPLACE INTO head VALUES(1,?1)",
            [serde_json::to_string(&manifest).map_err(error)?],
        )
        .map_err(error)?;
        tx.commit().map_err(error)?;
        self.manifest = manifest;
        self.view_cache.reset();
        Ok(())
    }
    /// Only already public pending dates may be exported while the next hour is private.
    pub(crate) fn prepare_hour_headroom(&mut self, incoming: Option<&PackedFacts>) -> Result<bool,String> {
        self.enable_background(); self.poll_background()?;
        let (count,bytes):(i64,i64)=self.db.query_row("SELECT count(*),coalesce(sum(length(payload)),0) FROM pending",[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(error)?;
        let reserve=incoming.map_or(0,|p|p.blob.len()as i64);
        if self.background.is_none() && count>0 && (bytes>=8*1024*1024 || bytes+reserve>=16*1024*1024 || count>=8) {self.start_background_with_hook(|_|())?;}
        self.poll_background()?;
        Ok(self.background.is_none())
    }
    pub(crate) fn record_packed(&mut self, packed: &PackedFacts) -> Result<(), String> {
        self.poll_background()?;
        let exists: bool = self.db.query_row("SELECT EXISTS(SELECT 1 FROM pending WHERE date=?1)", [&packed.facts.date], |r|r.get(0)).map_err(error)?;
        if exists { return self.record(&packed.facts); }
        self.insert_record(&packed.facts, &packed.facts, packed.blob.clone(), packed.raw_bytes)
    }
    pub fn record(&mut self, facts: &Facts) -> Result<(), String> {
        self.record_mode(facts,true)
    }
    pub(crate) fn record_daily(&mut self, facts: &facts::DailyFacts<'_>) -> Result<(), String> {
        self.record_input(&facts.base, true, Some(facts))
    }
    fn record_mode(&mut self, facts: &Facts, overlap: bool) -> Result<(), String> {
        self.record_input(facts, overlap, None)
    }
    fn record_input(&mut self, facts: &Facts, overlap: bool, deferred: Option<&facts::DailyFacts<'_>>) -> Result<(), String> {
        let timer=crate::day_profile::begin();
        let ready=overlap && self.background.as_ref().is_some_and(|job|job.is_finished());
        let absent=if ready {
            match self.db.query_row("SELECT EXISTS(SELECT 1 FROM pending WHERE date=?1)",[&facts.date],|r|r.get::<_,bool>(0)) {
                Ok(exists)=>!exists,
                Err(e)=>{self.poll_background()?;return Err(error(e));}
            }
        } else {false};
        let (merged,(blob,raw_bytes))=if absent {
            crate::day_profile::end("record_prepare",timer);
            let timer=crate::day_profile::begin();
            // An absent current date cannot acquire a prior payload from head
            // confirmation, which only removes captured pending bytes. The
            // pure pack may therefore overlap that confirmation. Its SQL must
            // still succeed BEFORE the new date is inserted or a frame escapes.
            let attempt=std::thread::scope(|scope| {
                let worker=std::thread::Builder::new().name("history-head-confirm".into())
                    .spawn_scoped(scope,||self.poll_background());
                match worker {
                    Ok(worker)=>{
                        let packed=pack_input(facts, deferred);
                        let confirmed=worker.join().unwrap_or_else(|panic|std::panic::resume_unwind(panic));
                        Some((confirmed,packed))
                    }
                    Err(_)=>None,
                }
            });
            let did_overlap=attempt.is_some();
            let packed=match attempt {
                Some((confirmed,packed))=>{confirmed?;packed?}
                None=>{self.poll_background()?;pack_input(facts, deferred)?}
            };
            crate::day_profile::end(if did_overlap {"record_pack_confirm_overlap"}else{"record_pack_confirm_serial_fallback"},timer);
            (Cow::Borrowed(facts),packed)
        } else {
            // Same-date/political merges keep the original poll-before-read
            // order, including captured replacements and their byte comparison.
            self.poll_background()?;
            let prior: Option<Vec<u8>> = self
                .db
                .query_row(
                    "SELECT payload FROM pending WHERE date=?1",
                    [&facts.date],
                    |r| r.get(0),
                )
                .optional()
                .map_err(error)?;
            let merged = if let Some(prior) = prior {
                let mut merged = deferred.map_or_else(|| facts.clone(), |d| d.materialize());
                let mut prior = unpack(&prior)?;
                for table in ["politics_events", "country_politics_monthly", "country_prices_monthly", "country_property_monthly", "country_energy_monthly", "country_resource_monthly", "publication_event", "company_quarterly", "bank_monthly"] {
                    let mut rows = prior.tables.remove(table).unwrap_or_default();
                    rows.extend(merged.tables.remove(table).unwrap_or_default());
                    merged.tables.insert(table.into(), rows);
                }
                Cow::Owned(merged)
            } else { Cow::Borrowed(facts) };
            crate::day_profile::end("record_prepare",timer);
            let packed=if matches!(&merged,Cow::Borrowed(_)) { pack_input(facts,deferred)? } else { pack_sized(&merged)? };
            (merged,packed)
        };
        self.insert_record(facts, &merged, blob, raw_bytes)
    }
    fn insert_record(&mut self, facts: &Facts, merged: &Facts, blob: Vec<u8>, raw_bytes: usize) -> Result<(), String> {
        let timer=crate::day_profile::begin();
        let sqlite_timer=timer;
        {
            let mut insert=self.db.prepare_cached("INSERT OR REPLACE INTO pending VALUES(?1,?2)").map_err(error)?;
            crate::day_profile::end("record_sqlite_prepare",timer);
            let step=crate::day_profile::begin();
            insert.execute(params![facts.date, blob]).map_err(error)?;
            crate::day_profile::end("record_sqlite_step",step);
        }
        crate::day_profile::end("record_sqlite_insert",timer);
        let timer=crate::day_profile::begin();
        // A warm projection must not bypass the reader's exact 64-MiB cap.
        // Deferred tables are only company/report allocations. All three
        // supported price selectors and their full date masks remain in base.
        if raw_bytes <= 64 * 1024 * 1024 { self.view_cache.warm_pending(&blob, &merged); }
        crate::day_profile::end("record_cache_warm",timer);
        let timer=crate::day_profile::begin();
        // Only this store commits/removes pending dates; the detached publisher
        // writes owned-file registrations, never pending/head. One fresh query
        // therefore supplies both limits until finish_background changes them.
        let (count,bytes): (i64,i64) = if self.async_publication {
            self.db.query_row("SELECT count(*),coalesce(sum(length(payload)),0) FROM pending",[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(error)?
        } else {
            (self.db.query_row("SELECT count(*) FROM pending",[],|r|r.get(0)).map_err(error)?,0)
        };
        crate::day_profile::end("record_pending_count",timer);
        crate::day_profile::end("record_sqlite",sqlite_timer);
        let timer=crate::day_profile::begin();
        if self.async_publication {
            // One publisher, at most two ordinary ten-date batches in the journal.
            // Backpressure is explicit; no unbounded queue and no dropped dates.
            let remaining=if count >= 20 || bytes >= 16 * 1024 * 1024 {
                if self.background.is_none() { self.start_background_with_hook(|_| ())?; }
                self.finish_background()?;
                self.db.query_row("SELECT count(*) FROM pending", [], |r| r.get::<_,i64>(0)).map_err(error)?
            } else {count};
            // Start calendar maintenance as soon as its first fact arrives,
            // rather than spending another ten simulation days waiting to
            // begin the more expensive month/year closure. Queue limits and
            // the exact captured-prefix confirmation remain unchanged.
            let date = kocak_engine::history::parse_date(&facts.date)?;
            let completed = date.with_day(1).unwrap().pred_opt().ok_or("Ungültige Historiengrenze.")?.to_string();
            let calendar_due = self.manifest.last_monthly.as_deref().is_some_and(|m| m < completed.as_str());
            // Leave two additional dates of scheduling room; captured prefixes
            // still hold at most ten dates and backpressure remains at twenty.
            if (remaining >= 8 || calendar_due) && self.background.is_none() { self.start_background_with_hook(|_| ())?; }
        } else if count >= 10 { self.flush()?; }
        crate::day_profile::end("record_publication",timer);
        Ok(())
    }
    /// Bounded monthly household records from a single coarse generator block.
    /// Use the ordinary owned-file/manifest commit, without daily facts or archives.
    pub fn seed_household_months(&mut self,months:&[(String,kocak_engine::households::Month)])->Result<(),String>{
        if months.len()>MAX_COARSE_HOUSEHOLDS{return Err("Zu großer Haushaltsblock.".into());}
        let rows=months.iter().map(|(region,m)|facts::household_row(region,m)).collect::<Vec<_>>();
        self.seed_monthly_table("country_household_monthly",&rows)
    }
    pub fn seed_bank_months(&mut self,months:&[kocak_engine::banking::BankMonth])->Result<(),String>{
        let rows=months.iter().flat_map(|m|m.banks.iter().map(|b|facts::bank_row(&m.date,&m.region,b))).collect::<Vec<_>>();
        if rows.len()>250_000{return Err("Zu großer Bankblock.".into());}
        self.seed_monthly_table("bank_monthly",&rows)
    }
    fn seed_monthly_table(&mut self,table:&str,rows:&[Vec<serde_json::Value>])->Result<(),String>{
        if rows.is_empty(){return Ok(());}
        self.finish_background()?;
        let mut groups=std::collections::BTreeMap::<String,Vec<Vec<serde_json::Value>>>::new();
        for row in rows {let date=row[0].as_str().ok_or("Fehlendes Monatsdatum.")?;kocak_engine::history::parse_date(date)?;
            groups.entry(date[..7].into()).or_default().push(row.clone());}
        // This seed exports only the incoming months. Binding every older
        // monthly Parquet part adds work without contributing any output row.
        let mut input=self.manifest.clone();
        input.parts.retain(|p|p.table==table && groups.contains_key(&p.bucket));
        let duck=self.query_database_for(&input,&self.pending()?,Some(&[table]))?;
        let types:Vec<_>=facts::schema().tables[table].iter().map(|r|r.1.clone()).collect();
        let mut exports=vec![];
        for (month,rows) in groups {duck.append_publisher_rows(&format!("buffer_{table}"),&types,rows.iter().map(Vec::as_slice))?;
            exports.push((month.clone(),format!("SELECT * FROM {} WHERE strftime(date,'%Y-%m')={} ORDER BY ALL",ident(table),literal(&month))));}
        let requests:Vec<_>=exports.iter().map(|(m,s)|(table,m.as_str(),s.as_str())).collect();
        let parts=self.publish_many(&duck,&requests,&mut |_|())?;
        let mut next=self.manifest.clone();
        for part in parts {next.parts.retain(|p|p.table!=part.table||p.bucket!=part.bucket);next.parts.push(part);}
        next.parts.sort_by(|a,b|(&a.table,&a.bucket).cmp(&(&b.table,&b.bucket)));
        let tx=self.db.transaction().map_err(error)?;
        tx.execute("INSERT OR REPLACE INTO head VALUES(1,?1)",[serde_json::to_string(&next).map_err(error)?]).map_err(error)?;
        tx.commit().map_err(error)?;self.manifest=next;Ok(())
    }
    /// Seed one V1 coarse year without replaying it as synthetic daily facts.
    pub fn seed_aggregate_chunk(
        &mut self,
        resolution: &str,
        year: i32,
        rows: &[Vec<serde_json::Value>],
    ) -> Result<(), String> {
        self.finish_background()?;
        if !["yearly", "monthly"].contains(&resolution) || rows.is_empty() {
            return Err("Ungültiger Vorgeschichtsblock.".into());
        }
        for r in rows {
            if r.len() != 14
                || r[4].as_str() != Some(resolution)
                || r[5]
                    .as_str()
                    .and_then(|s| kocak_engine::history::parse_date(s).ok())
                    .is_none_or(|d| d.year() != year)
            {
                return Err("Abweichender Vorgeschichtsblock.".into());
            }
        }
        // Initial pending facts contain firms, holdings and trade, none of
        // which is part of this coarse aggregate export. Preserve aggregate
        // pending rows and the same-year prior part only; retain the full
        // manifest for the existing atomic publication/commit below.
        let bucket = format!("{resolution}:{year:04}");
        let mut input = self.manifest.clone();
        input.parts.retain(|p|p.table=="history_aggregate" && p.bucket==bucket);
        let duck = self.query_database_for(&input, &self.pending()?, Some(&["history_aggregate"]))?;
        let types: Vec<_> = facts::schema().tables["history_aggregate"]
            .iter()
            .map(|r| r.1.clone())
            .collect();
        if rows.len()>100_000 {duck.exec("SET threads=1; SET memory_limit='256MB'; SET max_temp_directory_size='512MB';")?;}
        duck.append_publisher_rows("buffer_history_aggregate", &types, rows.iter().map(Vec::as_slice))?;
        let part = self.publish(
            &duck,
            "history_aggregate",
            &bucket,
            &format!(
                "SELECT * FROM history_aggregate WHERE resolution={} AND year(bucket_start)={year}",
                literal(resolution)
            ),
            &mut |_| (),
        )?;
        let mut next = self.manifest.clone();
        next.parts
            .retain(|p| p.table != "history_aggregate" || p.bucket != bucket);
        next.parts.push(part);
        next.parts
            .sort_by(|a, b| (&a.table, &a.bucket).cmp(&(&b.table, &b.bucket)));
        let end = rows
            .iter()
            .filter_map(|r| r[6].as_str())
            .max()
            .ok_or("Leere Vorgeschichte.")?
            .to_owned();
        if resolution == "yearly" {
            next.last_yearly = Some(end);
        } else {
            next.last_monthly = Some(end);
        }
        let tx = self.db.transaction().map_err(error)?;
        tx.execute(
            "INSERT OR REPLACE INTO head VALUES(1,?1)",
            [serde_json::to_string(&next).map_err(error)?],
        )
        .map_err(error)?;
        tx.commit().map_err(error)?;
        self.manifest = next;
        Ok(())
    }

    pub(crate) fn prehistory_writer(&self) -> Result<PrehistoryWriter, String> {
        let duck = self.query_database_for(&self.manifest, &[], Some(&["history_aggregate"]))?;
        duck.exec("SET threads=1; SET memory_limit='128MB'; SET max_temp_directory_size='128MB';")?;
        let types = facts::schema().tables["history_aggregate"].iter().map(|r| r.1.clone()).collect();
        Ok(PrehistoryWriter { duck, types, ends: Default::default() })
    }

    pub(crate) fn publish_prehistory(&mut self, writer: PrehistoryWriter) -> Result<(), String> {
        let mut next = self.manifest.clone();
        let mut queries = vec![];
        for ((resolution, year), end) in writer.ends {
            let marker = if resolution == "yearly" { &mut next.last_yearly } else { &mut next.last_monthly };
            *marker = Some(end.to_string());
            queries.push((format!("{resolution}:{year:04}"),
                format!("SELECT * FROM history_aggregate WHERE resolution={} AND year(bucket_start)={year}", literal(resolution))));
        }
        let exports: Vec<_> = queries.iter().map(|(k, q)| ("history_aggregate", k.as_str(), q.as_str())).collect();
        next.parts.extend(self.publish_many(&writer.duck, &exports, &mut |_| ())?);
        next.parts.sort_by(|a,b| (&a.table,&a.bucket).cmp(&(&b.table,&b.bucket)));
        // Record the newly published prefix without clearing the pending opening facts.
        let tx = self.db.transaction().map_err(error)?;
        tx.execute("INSERT OR REPLACE INTO head VALUES(1,?1)", [serde_json::to_string(&next).map_err(error)?]).map_err(error)?;
        tx.commit().map_err(error)?;
        self.manifest = next;
        Ok(())
    }
    pub(crate) fn display_floor(&self) -> Result<Option<NaiveDate>,String> {
        let pending: Option<String> = self.db.query_row("SELECT max(date) FROM pending", [], |r| r.get(0)).map_err(error)?;
        pending.as_deref().into_iter().chain(self.manifest.latest.as_deref()).max().map(history_floor).transpose()
    }
    pub fn pending(&self) -> Result<Vec<Facts>, String> {
        let mut query = self
            .db
            .prepare("SELECT payload FROM pending ORDER BY date")
            .map_err(error)?;
        query
            .query_map([], |r| r.get::<_, Vec<u8>>(0))
            .map_err(error)?
            .map(|r| unpack(&r.map_err(error)?))
            .collect()
    }
    pub(crate) fn query_database(
        &self,
        manifest: &Manifest,
        pending: &[Facts],
    ) -> Result<Duck, String> {
        self.query_database_for(manifest, pending, None)
    }
    pub(crate) fn query_database_for(
        &self,
        manifest: &Manifest,
        pending: &[Facts],
        selected: Option<&[&str]>,
    ) -> Result<Duck, String> {
        self.query_database_selected(manifest, pending, selected, None)
    }
    pub(crate) fn query_database_for_series(
        &self, manifest: &Manifest, pending: &[Facts], selected: &[&str], requests: &[crate::series::SeriesRequest],
    ) -> Result<Duck, String> {
        self.query_database_selected(manifest, pending, Some(selected), Some(requests))
    }
    fn query_database_selected(
        &self, manifest: &Manifest, pending: &[Facts], selected: Option<&[&str]>, requests: Option<&[crate::series::SeriesRequest]>,
    ) -> Result<Duck, String> {
        let duck = Duck::open(&self.library)?;
        let temp = self.scratch.clone().unwrap_or_else(||self.root.join(if self._lease.is_none() { "duck-worker" } else { "duck-scratch" }));
        fs::create_dir_all(&temp).map_err(error)?;
        duck.exec(&format!(
            "SET temp_directory={}; SET max_temp_directory_size='512MB';",
            path_literal(&temp)?
        ))?;
        if self._lease.is_none() { duck.exec("SET threads=2; SET memory_limit='128MB'; SET max_temp_directory_size='128MB';")?; }
        // UN193 payloads exceed the V1 writer working set during a complete
        // monthly COPY/sort. Bound this larger job, retaining ORDER BY ALL,
        // durability and the existing per-reader/publisher concurrency limits.
        if pending.iter().any(|f|f.tables.get("country_daily").is_some_and(|rows|rows.len()>20)
            ||f.tables.get("forex_daily").is_some_and(|rows|rows.len()>420))
            ||manifest.parts.iter().any(|p|p.table=="forex_daily"&&p.bytes>1024*1024) {
            duck.exec("SET threads=1; SET memory_limit='256MB'; SET max_temp_directory_size='512MB';")?;
        }
        for (table, columns) in &facts::schema().tables {
            if selected.is_some_and(|tables| !tables.contains(&table.as_str())) { continue; }
            let buffer = format!("buffer_{table}");
            duck.exec(&format!(
                "CREATE TABLE {} ({})",
                ident(&buffer),
                sql_columns(table)?
            ))?;
            let mut rows = vec![];
            let political = matches!(table.as_str(), "politics_events" | "country_politics_monthly"
                    | "country_household_monthly" | "country_prices_monthly" | "country_property_monthly" | "country_energy_monthly" | "country_resource_monthly"
                    | "bank_monthly" | "company_quarterly" | "publication_event" | "structural_event" | "country_politics_snapshot");
            let borrowed = !political && requests.is_none_or(|r| !r.iter().any(|r| r.table == *table));
            let had_rows = pending.iter().any(|f| f.tables.get(table).is_some_and(|rows| !rows.is_empty()));
            if !borrowed { for f in pending {
                if let Some(r) = f.tables.get(table) {
                    rows.extend(r.iter().cloned());
                }
            } }
            // Original politics history upserts event IDs / region-date keys.
            if matches!(
                table.as_str(),
                "politics_events"
                    | "country_politics_monthly"
                    | "country_household_monthly" | "country_prices_monthly" | "country_property_monthly" | "country_energy_monthly" | "country_resource_monthly"
                    | "bank_monthly" | "company_quarterly" | "publication_event"
                    | "structural_event"
                    | "country_politics_snapshot"
            ) {
                let mut seen = HashSet::new();
                rows.reverse();
                rows.retain(|r| {
                    seen.insert(
                        if table == "politics_events" || table == "country_politics_snapshot" {
                            format!("{}", r[1])
                        } else if table == "country_resource_monthly" {
                            format!("{}:{}",r[0],r[10])
                        } else if table == "structural_event" {
                            format!("{}", r[0])
                        } else {
                            format!("{}:{}",r[0],if table=="bank_monthly"{&r[2]}else{&r[1]})
                        },
                    )
                });
                rows.reverse();
            }
            // A price chart needs one instrument, not every pending instrument
            // through thousands of scalar appender calls. Preserve ALL replaced
            // dates before filtering: a date containing only another instrument
            // must still suppress this instrument's older archived row.
            let key = match table.as_str() {
                "asset_daily" => Some("ticker"), "forex_daily" => Some("pair"), "bond_daily" => Some("symbol"), _ => None,
            };
            let matching: Vec<_> = requests.into_iter().flatten().filter(|r| r.table == *table).collect();
            let mut replaced_dates = None;
            if let Some(key) = key.filter(|key| !matching.is_empty() && matching.iter().all(|r| r.key_column == *key)) {
                let mut dates = BTreeSet::new();
                for row in &rows {
                    dates.insert(if row[0].is_null() { "NULL".to_owned() } else {
                        format!("DATE {}", literal(&kocak_engine::history::parse_date(row[0].as_str().ok_or("Ungültiges Historiendatum.")?)?.to_string()))
                    });
                }
                let index = columns.iter().position(|c| c.0 == key).ok_or("Historienkennung fehlt.")?;
                rows.retain(|row| matching.iter().any(|r| {
                    let key = if table == "asset_daily" { r.key.split_once(':').map_or(r.key.as_str(), |(_,v)|v) } else { &r.key };
                    row[index].as_str() == Some(key)
                }));
                replaced_dates = Some(dates.into_iter().collect::<Vec<_>>().join(","));
            }
            let types: Vec<_> = columns.iter().map(|c| c.1.clone()).collect();
            if borrowed {
                duck.append_publisher_rows(&buffer, &types, pending.iter().filter_map(|f| f.tables.get(table)).flatten().map(Vec::as_slice))?;
            } else { duck.append(
                &buffer,
                &types,
                &rows,
            )?; }
            let parts: Vec<_> = manifest
                .parts
                .iter()
                .filter(|p| p.table == *table)
                .map(|p| path_literal(&self.root.join(&p.file)))
                .collect::<Result<_, _>>()?;
            let old = if parts.is_empty() {
                format!("SELECT * FROM {} WHERE false", ident(&buffer))
            } else {
                let exclude = if !had_rows {
                    String::new()
                } else if let Some(dates) = &replaced_dates {
                    format!(" WHERE date NOT IN ({dates})")
                } else if table == "country_politics_snapshot" {
                    format!(
                        " WHERE region NOT IN (SELECT region FROM {})",
                        ident(&buffer)
                    )
                } else if table == "politics_events" {
                    format!(
                        " WHERE event_id NOT IN (SELECT event_id FROM {})",
                        ident(&buffer)
                    )
                } else if table == "structural_event" {
                    format!(
                        " WHERE event_id NOT IN (SELECT event_id FROM {})",
                        ident(&buffer)
                    )
                } else if table=="publication_event" {
                    format!(" WHERE (date,event_id) NOT IN (SELECT date,event_id FROM {})",ident(&buffer))
                } else if matches!(table.as_str(),"bank_monthly"|"company_quarterly") {
                    format!(" WHERE (date,ticker) NOT IN (SELECT date,ticker FROM {})",ident(&buffer))
                } else if table=="country_resource_monthly" {
                    format!(" WHERE (date,entity) NOT IN (SELECT date,entity FROM {})",ident(&buffer))
                } else if matches!(table.as_str(),"country_politics_monthly"|"country_household_monthly" | "country_prices_monthly" | "country_property_monthly" | "country_energy_monthly" | "country_resource_monthly") {
                    format!(
                        " WHERE (date,region) NOT IN (SELECT date,region FROM {})",
                        ident(&buffer)
                    )
                } else {
                    format!(" WHERE date NOT IN (SELECT date FROM {})", ident(&buffer))
                };
                format!("SELECT * FROM read_parquet([{}]){exclude}", parts.join(","))
            };
            duck.exec(&format!(
                "CREATE VIEW {} AS {old} UNION ALL SELECT * FROM {}",
                ident(table),
                ident(&buffer)
            ))?;
        }
        Ok(duck)
    }
    fn publish(
        &self,
        duck: &Duck,
        table: &str,
        bucket: &str,
        select: &str,
        hook: &mut impl FnMut(PublishPhase),
    ) -> Result<Part, String> {
        self.publish_many(duck, &[(table, bucket, select)], hook)?
            .pop()
            .ok_or("Leere Veröffentlichung.".into())
    }
    fn publish_many(
        &self,
        duck: &Duck,
        requests: &[(&str, &str, &str)],
        hook: &mut impl FnMut(PublishPhase),
    ) -> Result<Vec<Part>, String> {
        if requests.is_empty() {
            return Ok(vec![]);
        }
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(error)?
            .as_nanos();
        let temporary: Vec<_> = requests
            .iter()
            .map(|_| {
                format!(
                    "export-{}-{stamp}-{}.tmp",
                    std::process::id(),
                    SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                )
            })
            .collect();
        // Register every possible temporary before any export is created.
        // Transactions contain registration only, never COPY/fsync/rename I/O.
        let tx = self.db.unchecked_transaction().map_err(error)?;
        {
            let mut insert=tx.prepare("INSERT INTO owned VALUES(?1)").map_err(error)?;
            for tmp in &temporary { insert.execute([tmp]).map_err(error)?; }
        }
        tx.commit().map_err(error)?;
        // COPY stays on its original DuckDB connection. A single scoped I/O
        // helper may sync/hash one completed file while the next COPY runs.
        // The channel holds one completed pathname; no file contents are queued.
        // Every helper joins before final-name registration or publication.
        let ready = std::thread::scope(|scope| -> Result<Vec<(Part, bool)>, String> {
            let (send, recv) = std::sync::mpsc::sync_channel::<usize>(1);
            let root = &self.root;
            let temporary = &temporary;
            // Opt-in diagnostic uses the same serial fallback for paired checks.
            static SERIAL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            let serial = *SERIAL.get_or_init(|| std::env::var_os("KM_HISTORY_SERIAL_EXPORT").is_some());
            let worker = if requests.len() > 1 && !serial { std::thread::Builder::new().name("history-file-sync".into())
                .spawn_scoped(scope, move || {
                    let mut ready = Vec::with_capacity(requests.len());
                    for index in recv {
                        let (table, bucket, _) = requests[index];
                        ready.push(sync_export(root, table, bucket, &temporary[index])?);
                    }
                    Ok::<_, String>(ready)
                }).ok() } else { None };
            let copy = |index: usize| {
                let timer = crate::day_profile::begin();
                let path = root.join(&temporary[index]);
                // Parallelize only the two dense raw price tables, never a
                // floating aggregate. Restore the original thread count before
                // later aggregation; a failed attempt retries the serial path.
                let parallel=!w04_reference() && matches!(requests[index].0,"forex_daily"|"asset_daily");
                let sql=format!("COPY ({}) TO {} (FORMAT PARQUET, COMPRESSION ZSTD)",requests[index].2,path_literal(&path)?);
                let result=if parallel {
                    duck.exec("SET threads=2;")?;
                    let attempt=duck.exec(&sql);
                    duck.exec("SET threads=1;")?;
                    attempt.or_else(|_|duck.exec(&sql))
                }else{duck.exec(&sql)};
                crate::day_profile::end("publisher_copy", timer);
                result
            };
            let Some(worker) = worker else {
                let mut ready = Vec::with_capacity(requests.len());
                for (index, (table, bucket, _)) in requests.iter().enumerate() {
                    copy(index)?;
                    ready.push(sync_export(root, table, bucket, &temporary[index])?);
                }
                return Ok(ready);
            };
            let produced = (|| {
                for index in 0..requests.len() {
                    copy(index)?;
                    if send.send(index).is_err() { break; }
                }
                Ok::<_, String>(())
            })();
            drop(send);
            let completed = worker.join().map_err(|_| "Historien-Dateiprüfung wurde unerwartet beendet.".to_owned())?;
            produced?;
            let ready = completed?;
            if ready.len() != requests.len() { return Err("Unvollständiger Historienexport.".into()); }
            Ok(ready)
        })?;
        // Register all new content names durably before the first final rename.
        let tx = self.db.unchecked_transaction().map_err(error)?;
        {
            let mut insert=tx.prepare("INSERT OR IGNORE INTO owned VALUES(?1)").map_err(error)?;
            for (part, existing) in &ready {
                if !existing { insert.execute([&part.file]).map_err(error)?; }
            }
        }
        tx.commit().map_err(error)?;
        let mut result = Vec::with_capacity(ready.len());
        for (((part, existing), tmp), (_, _, select)) in
            ready.into_iter().zip(&temporary).zip(requests)
        {
            let path = self.root.join(tmp);
            if existing {
                fs::remove_file(&path).map_err(error)?;
            } else {
                publish_rename(&path, &self.root.join(&part.file))?;
            }
            hook(PublishPhase::FileSynced);
            self.view_cache.warm(duck, &part, select);
            result.push(part);
        }
        Ok(result)
    }
    pub fn flush(&mut self) -> Result<(), String> {
        self.flush_with_hook(|_| ())
    }
    /// Interactive sessions enable this; standalone generation keeps its synchronous API.
    pub fn enable_background(&mut self) { self.async_publication = true; }
    fn discard_background(&mut self) {
        if let Some(job)=self.background.take() { let _=job.join(); }
    }
    pub fn poll_background(&mut self) -> Result<(), String> {
        if self.background.as_ref().is_some_and(|j| j.is_finished()) { self.finish_background()?; }
        Ok(())
    }
    pub fn finish_background(&mut self) -> Result<(), String> { self.finish_background_with_hook(|_| ()) }
    pub fn finish_background_with_hook(&mut self, mut hook: impl FnMut(PublishPhase)) -> Result<(), String> {
        let Some(job) = self.background.take() else { return Ok(()); };
        let timer=crate::day_profile::begin();
        let prepared = job.join();
        crate::day_profile::end("publication_wait_worker",timer);
        let prepared = prepared.map_err(|_| "Historienverarbeitung wurde unerwartet beendet.".to_owned())??;
        if prepared.base != self.manifest {
            return Err("Veralteter Historienauftrag.".into());
        }
        let timer=crate::day_profile::begin();
        // Serialize the immutable candidate before acquiring SQLite's writer
        // transaction; no file I/O or unbounded work inside that transaction.
        let manifest=serde_json::to_string(&prepared.manifest).map_err(error)?;
        crate::day_profile::end("publication_head_prepare",timer);
        let timer=crate::day_profile::begin();
        let tx = self.db.transaction().map_err(error)?;
        tx.execute("INSERT OR REPLACE INTO head VALUES(1,?1)", [&manifest]).map_err(error)?;
        crate::day_profile::end("publication_head_write",timer);
        let deletes=crate::day_profile::begin();
        // A save/report can replace the last captured date while publishing.
        // Delete only precisely the captured bytes, never a newer replacement.
        {
            let mut delete=tx.prepare("DELETE FROM pending WHERE date=?1 AND payload=?2").map_err(error)?;
            for (date, payload) in &prepared.captured {
                delete.execute(params![date, payload]).map_err(error)?;
            }
        }
        crate::day_profile::end("publication_pending_delete",deletes);
        let commit=crate::day_profile::begin();
        tx.commit().map_err(error)?;
        crate::day_profile::end("publication_sql_commit",commit);
        crate::day_profile::end("publication_commit_head",timer);
        self.manifest = prepared.manifest;
        hook(PublishPhase::HeadCommitted);
        Ok(())
    }
    /// Same publication hook as synchronous flush, also used for real process-kill checks.
    pub fn start_background_with_hook(&mut self, mut hook: impl FnMut(PublishPhase) + Send + 'static) -> Result<(), String> {
        if self.background.is_some() { return Ok(()); }
        let timer=crate::day_profile::begin();
        let mut q = self.db.prepare("SELECT date,payload FROM pending ORDER BY date LIMIT 10").map_err(error)?;
        let mut captured: Vec<(String, Vec<u8>)> = q.query_map([], |r| Ok((r.get(0)?,r.get(1)?))).map_err(error)?.collect::<Result<_,_>>().map_err(error)?;
        if captured.is_empty() { return Ok(()); }
        let root=self.root.clone(); let library=self.library.clone(); let save_path=self.save_path.clone(); let manifest=self.manifest.clone(); let pins=self.pins.clone(); let view_cache=self.view_cache.clone();
        self.background=Some(std::thread::Builder::new().name("history-publisher".into()).spawn(move || {
            let db=Connection::open(root.join("operating.sqlite")).map_err(error)?;
            db.busy_timeout(Wait::from_secs(2)).map_err(error)?;
            configure_operating(&db)?;
            let worker=HistoryStore {root,library,db,_lease:None,background:None,async_publication:false,manifest,save_path,pins,scratch:None,view_cache,view_epoch:None};
            // Only this directory's unreachable owned files; confirmed save remains pinned.
            worker.collect_garbage()?;
            let timer=crate::day_profile::begin();
            let pending=unpack_prefix(&mut captured,64*1024*1024)?;
            crate::day_profile::end("publisher_unpack",timer);
            let manifest=worker.prepare_flush(&pending,&mut hook)?;
            Ok(PreparedBatch {base:worker.manifest.clone(),manifest,captured})
        }).map_err(error)?);
        crate::day_profile::end("publication_start_capture",timer);
        Ok(())
    }
    pub fn flush_with_hook(&mut self, mut hook: impl FnMut(PublishPhase)) -> Result<(), String> {
        self.finish_background_with_hook(&mut hook)?;
        let pending = self.pending()?;
        if pending.is_empty() { return Ok(()); }
        let next=self.prepare_flush(&pending,&mut hook)?;
        let tx=self.db.transaction().map_err(error)?;
        tx.execute("INSERT OR REPLACE INTO head VALUES(1,?1)", [serde_json::to_string(&next).map_err(error)?]).map_err(error)?;
        tx.execute("DELETE FROM pending", []).map_err(error)?;
        tx.commit().map_err(error)?;
        self.manifest=next; hook(PublishPhase::HeadCommitted);
        self.collect_garbage()?;
        Ok(())
    }
    fn prepare_flush(&self, pending: &[Facts], mut hook: impl FnMut(PublishPhase)) -> Result<Manifest,String> {
        let input_timer=crate::day_profile::begin();
        // Each replacement reads only its original monthly partition plus the
        // captured pending prefix. Untouched partitions stay in `next`; binding
        // decades of unrelated Parquet here adds work to every ten-day batch.
        let mut touched = std::collections::BTreeMap::new();
        for table in facts::schema()
            .tables
            .keys()
            .filter(|t| t.as_str() != "history_aggregate")
        {
            let mut buckets = BTreeSet::new();
            // At most 32 borrowed date values; repeated rows need no reparse.
            let mut checked_dates = Vec::with_capacity(32);
            for f in pending {
                if let Some(rows) = f.tables.get(table) {
                    for r in rows {
                        if table == "country_politics_snapshot" {
                            buckets.insert("current".to_owned());
                            continue;
                        }
                        let index = if table == "structural_event" { 1 } else { 0 };
                        if let Some(s) = r[index].as_str() {
                            if checked_dates.contains(&s) { continue; }
                            buckets.insert(
                                kocak_engine::history::parse_date(s)?
                                    .format("%Y-%m")
                                    .to_string(),
                            );
                            if checked_dates.len() < 32 { checked_dates.push(s); }
                        }
                    }
                }
            }
            if !buckets.is_empty() { touched.insert(table.as_str(), buckets); }
        }
        let mut input = self.manifest.clone();
        input.parts.retain(|p| touched.get(p.table.as_str()).is_some_and(|b| b.contains(&p.bucket)));
        let tables: Vec<_> = touched.keys().copied().collect();
        let duck = self.query_database_for(&input, pending, Some(&tables))?;
        crate::day_profile::end("publisher_inputs",input_timer);
        let export_timer=crate::day_profile::begin();
        let mut next = self.manifest.clone();
        let mut exports = vec![];
        for (table, buckets) in touched {
            for bucket in buckets {
                let filter = if bucket == "current" {
                    "true".into()
                } else {
                    format!("strftime(date,'%Y-%m')={}", literal(&bucket))
                };
                exports.push((table, bucket, format!("SELECT * FROM {} WHERE {filter} ORDER BY ALL", ident(table))));
            }
        }
        let requests: Vec<_> = exports.iter().map(|(table, bucket, sql)| (*table, bucket.as_str(), sql.as_str())).collect();
        for part in self.publish_many(&duck, &requests, &mut hook)? {
                next.parts
                    .retain(|p| p.table != part.table || p.bucket != part.bucket);
                next.parts.push(part);
        }
        crate::day_profile::end("publisher_raw_exports",export_timer);
        let latest = pending
            .iter()
            .map(|f| f.date.as_str())
            .chain(next.latest.as_deref())
            .max()
            .ok_or("Leere Historie.")?
            .to_owned();
        next.latest = Some(latest.clone());
        let compact_timer=crate::day_profile::begin();
        self.compact(&mut next, &latest, &mut hook)?;
        crate::day_profile::end("publisher_compact",compact_timer);
        next.parts
            .sort_by(|a, b| (&a.table, &a.bucket).cmp(&(&b.table, &b.bucket)));
        Ok(next)
    }
    fn compact(
        &self,
        next: &mut Manifest,
        latest: &str,
        hook: &mut impl FnMut(PublishPhase),
    ) -> Result<(), String> {
        let reference = kocak_engine::history::parse_date(latest)?;
        let completed_month = reference.with_day(1).unwrap().pred_opt().unwrap();
        let completed_year = NaiveDate::from_ymd_opt(reference.year() - 1, 12, 31)
            .ok_or("Ungültiges Historienjahr.")?;
        for (resolution, completed) in [("monthly", completed_month), ("yearly", completed_year)] {
            let marker = if resolution == "monthly" {
                next.last_monthly.clone()
            } else {
                next.last_yearly.clone()
            };
            if marker.as_ref().is_some_and(|m| m >= &completed.to_string()) {
                continue;
            }
            let since = marker.unwrap_or("0001-01-01".into());
            let mut specs = facts::schema().specs.clone();
            if resolution == "yearly" {
                specs.extend(facts::schema().yearly_only_specs.clone());
            }
            // Aggregation needs only the newly completed calendar range and
            // existing aggregate partitions for those years. No cached rows or
            // altered numerical aggregation/order are introduced.
            let sources: HashSet<_> = specs.iter().map(|s| s.0.as_str()).collect();
            let start = kocak_engine::history::parse_date(&since)?;
            let start_month = start.format("%Y-%m").to_string();
            let end_month = completed.format("%Y-%m").to_string();
            let mut input = next.clone();
            input.parts.retain(|p| {
                if p.table == "history_aggregate" {
                    p.bucket.strip_prefix(&format!("{resolution}:"))
                        .and_then(|y| y.parse::<i32>().ok())
                        .is_some_and(|y| y >= start.year() && y <= completed.year())
                } else {
                    sources.contains(p.table.as_str()) && p.bucket >= start_month && p.bucket <= end_month
                }
            });
            let mut tables: Vec<_> = sources.into_iter().collect();
            tables.push("history_aggregate");
            let timer = crate::day_profile::begin();
            let duck = self.query_database_for(&input, &[], Some(&tables))?;
            crate::day_profile::end("publisher_aggregate_inputs", timer);
            let timer = crate::day_profile::begin();
            // At an ordinary month boundary several metrics read the same
            // source partition. Decode that bounded month once, with only its
            // required columns. Longer catch-up/yearly ranges keep the direct
            // path instead of retaining a large raw table in DuckDB memory.
            let mut materialized = std::collections::BTreeMap::new();
            if resolution == "monthly" && (completed - start).num_days() <= 32 {
                let mut groups = std::collections::BTreeMap::<_, BTreeSet<_>>::new();
                for (table, entity, field, _) in &specs {
                    groups.entry((table.as_str(), entity.as_str())).or_default().insert(field.as_str());
                }
                for ((table, entity), fields) in groups {
                    if fields.len() < 2 { continue; }
                    let name = format!("aggregate_input_{}", materialized.len());
                    let columns = fields.into_iter().map(ident).collect::<Vec<_>>().join(",");
                    duck.exec(&format!("CREATE TEMP TABLE {} AS SELECT date,CAST({entity} AS VARCHAR) AS source_entity,{columns} FROM {} WHERE date>DATE {} AND date<=DATE {}",ident(&name),ident(table),literal(&since),literal(&completed.to_string())))?;
                    materialized.insert((table, entity), name);
                }
            }
            crate::day_profile::end("publisher_aggregate_materialize", timer);
            let timer = crate::day_profile::begin();
            duck.exec(&format!(
                "CREATE TABLE delta AS {}",
                crate::aggregation::delta_query(&specs,&materialized,resolution,&since,&completed.to_string())
            ))?;
            crate::day_profile::end("publisher_aggregate_delta", timer);
            let timer = crate::day_profile::begin();
            for year in
                duck.query("SELECT DISTINCT year(bucket_start)::INTEGER FROM delta ORDER BY 1")?
            {
                let year = year[0].as_i64().ok_or("Ungültiges Aggregatjahr.")?;
                let bucket = format!("{resolution}:{year:04}");
                let part=self.publish(&duck,"history_aggregate",&bucket,&format!("SELECT * FROM history_aggregate WHERE resolution={} AND year(bucket_start)={year} UNION ALL SELECT * FROM delta WHERE year(bucket_start)={year}",literal(resolution)),hook)?;
                next.parts
                    .retain(|p| p.table != "history_aggregate" || p.bucket != bucket);
                next.parts.push(part);
            }
            crate::day_profile::end("publisher_aggregate_export", timer);
            if resolution == "monthly" {
                next.last_monthly = Some(completed.to_string());
            } else {
                next.last_yearly = Some(completed.to_string());
            }
        }
        let cutoff = reference - Duration::days(730);
        let month = cutoff.format("%Y-%m").to_string();
        let oldest=history_floor(latest)?;
        let oldest_month=oldest.format("%Y-%m").to_string();
        let raw: HashSet<_> = facts::schema()
            .specs
            .iter()
            .chain(&facts::schema().yearly_only_specs)
            .map(|s| s.0.as_str())
            .chain([
                "company_output_daily",
                "fund_allocation_daily",
                "news_events",
                "event_log",
                "phase_metric_daily",
            ])
            .collect();
        let old = next.clone();
        next.parts.retain(|p| {
            if p.table == "history_aggregate" {
                if let Some(year)=p.bucket.strip_prefix("monthly:") { return year.parse::<i32>().unwrap_or(0)>=(reference.year()-20).max(1); }
                if let Some(year)=p.bucket.strip_prefix("yearly:").and_then(|y|y.parse::<i32>().ok()) {
                    // Keep complete original buckets; never invent a truncated year's OHLC/flows.
                    return NaiveDate::from_ymd_opt(year,1,1).is_some_and(|d|d>=oldest);
                }
                false
            } else if raw.contains(p.table.as_str()) { p.bucket>=month }
            else { p.bucket=="current" || p.bucket>=oldest_month }
        });
        // All boundary partitions share one short-lived reader. Each table
        // still sees exactly its original boundary file, before any replacement.
        let boundary: Vec<_> = old.parts.iter().filter(|p|
            p.table != "history_aggregate" &&
            if raw.contains(p.table.as_str()) { p.bucket == month } else { p.bucket == oldest_month }
        ).collect();
        if !boundary.is_empty() {
            let timer = crate::day_profile::begin();
            let mut input = old.clone();
            input.parts.retain(|p| boundary.iter().any(|b| b.table == p.table && b.bucket == p.bucket));
            let tables: Vec<_> = boundary.iter().map(|p| p.table.as_str()).collect();
            let duck = self.query_database_for(&input, &[], Some(&tables))?;
            for part in boundary {
                let (cutoff, month) = if raw.contains(part.table.as_str()) { (cutoff, &month) } else { (oldest, &oldest_month) };
                if !self.needs_boundary_trim(&duck, part, cutoff)? { continue; }
                let replacement = self.publish(&duck, &part.table, &part.bucket, &format!(
                    "SELECT * FROM {} WHERE date>=DATE {} AND strftime(date,'%Y-%m')={} ORDER BY ALL",
                    ident(&part.table), literal(&cutoff.to_string()), literal(month)
                ), hook)?;
                next.parts.retain(|p| p.table != part.table || p.bucket != part.bucket);
                next.parts.push(replacement);
            }
            crate::day_profile::end("publisher_boundary", timer);
        }
        Ok(())
    }
    // Existing owned raw publications were written with ORDER BY ALL. Keeping
    // such a file is equivalent to filtering/sorting it again if no row would
    // be removed. Imported/unowned files still take the original canonical path.
    fn needs_boundary_trim(&self, duck: &Duck, part: &Part, cutoff: NaiveDate) -> Result<bool, String> {
        let owned: bool = self.db.query_row("SELECT EXISTS(SELECT 1 FROM owned WHERE file=?1)", [&part.file], |r|r.get(0)).map_err(error)?;
        if !owned { return Ok(true); }
        let rows = duck.query(&format!("SELECT count(*)::BIGINT FROM {} WHERE date IS NULL OR date<DATE {}",ident(&part.table),literal(&cutoff.to_string())))?;
        Ok(rows[0][0].as_i64() != Some(0))
    }
    pub fn validate_manifest(&self, m: &Manifest, world_id: &str) -> Result<(), String> {
        if m.version != 1 || m.world_id != world_id || m.history_id.is_empty() {
            return Err("Historie und Weltstand passen nicht zusammen.".into());
        }
        let latest = m
            .latest
            .as_deref()
            .map(kocak_engine::history::parse_date)
            .transpose()?;
        for marker in [&m.last_monthly, &m.last_yearly] {
            if let Some(marker) = marker {
                let d = kocak_engine::history::parse_date(marker)?;
                if latest.is_some_and(|l| d > l) {
                    return Err("Ungültige Historiengrenze.".into());
                }
            }
        }
        let mut seen = HashSet::new();
        for p in &m.parts {
            if !facts::schema().tables.contains_key(&p.table)
                || p.file != format!("{}-{}.parquet", p.table, p.sha256)
                || p.sha256.len() != 64
                || !p.sha256.bytes().all(|c| c.is_ascii_hexdigit())
                || !seen.insert((&p.table, &p.bucket))
            {
                return Err("Ungültiger Parquet-Verweis.".into());
            }
            let bytes = fs::read(self.root.join(&p.file)).map_err(error)?;
            if bytes.len() as u64 != p.bytes || format!("{:x}", Sha256::digest(&bytes)) != p.sha256
            {
                return Err("Beschädigte Parquet-Historie.".into());
            }
        }
        Ok(())
    }
    pub fn restore(&mut self, m: Manifest, world_id: &str) -> Result<(), String> {
        self.discard_background();
        self.validate_manifest(&m, world_id)?;
        let tx = self.db.transaction().map_err(error)?;
        tx.execute("DELETE FROM pending", []).map_err(error)?;
        tx.execute(
            "INSERT OR REPLACE INTO head VALUES(1,?1)",
            [serde_json::to_string(&m).map_err(error)?],
        )
        .map_err(error)?;
        tx.commit().map_err(error)?;
        self.manifest = m;
        self.view_cache.reset();
        Ok(())
    }
    pub fn collect_garbage(&self) -> Result<(), String> {
        let timer=crate::day_profile::begin();
        let mut keep: HashSet<String> =
            self.manifest.parts.iter().map(|p| p.file.clone()).collect();
        keep.extend(self.pins.0.lock().map_err(error)?.keys().cloned());
        // Unknown/corrupt saves must not trigger removal of possibly referenced
        // history. Only files registered by this writer are eligible at all.
        if self.save_path.exists() {
            let saved = kocak_engine::checkpoint::read_history_metadata(&self.save_path)?;
            if let Some(mut saved) = saved {
                saved
                    .as_object_mut()
                    .ok_or("Ungültige Historienbindung.")?
                    .remove("directory");
                let m: Manifest = serde_json::from_value(saved).map_err(error)?;
                keep.extend(m.parts.into_iter().map(|p| p.file));
            }
        }
        let mut q = self.db.prepare("SELECT file FROM owned").map_err(error)?;
        let files = q
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(error)?;
        drop(q);
        let mut removed=vec![];
        for name in files {
            if keep.contains(&name) {
                continue;
            }
            if name.contains('/') || name.contains('\\') || name == ".." {
                return Err("Ungültige interne Dateiregistrierung.".into());
            }
            let p = self.root.join(&name);
            if p.exists() {
                if name.ends_with(".parquet") {
                    let bytes = fs::read(&p).map_err(error)?;
                    let hash = format!("{:x}", Sha256::digest(&bytes));
                    if !name.ends_with(&format!("-{hash}.parquet")) {
                        return Err(
                            "Veränderte Historien-Datei wurde nicht automatisch entfernt.".into(),
                        );
                    }
                }
                fs::remove_file(&p).map_err(error)?;
            }
            removed.push(name);
        }
        // Unlink outside a database transaction: file hashing/removal must not
        // hold the writer lock against daily facts. Missing owned files are
        // harmless on recovery if the process stops before this one commit.
        if !removed.is_empty() {
            let tx=self.db.unchecked_transaction().map_err(error)?;
            {
                let mut delete=tx.prepare("DELETE FROM owned WHERE file=?1").map_err(error)?;
                for name in removed {delete.execute([name]).map_err(error)?;}
            }
            tx.commit().map_err(error)?;
        }
        crate::day_profile::end("publication_gc",timer);
        Ok(())
    }
    pub fn row_count(&self, table: &str) -> Result<u64, String> {
        if !facts::schema().tables.contains_key(table) {
            return Err("Unbekannte Historientabelle.".into());
        }
        self.query_database(&self.manifest, &self.pending()?)?
            .query(&format!("SELECT count(*)::BIGINT FROM {}", ident(table)))?[0][0]
            .as_u64()
            .ok_or("Ungültige Zeilenanzahl.".into())
    }
}
// The temporary was durably registered before COPY. No database connection
// crosses to this helper; failed or interrupted files remain owned for recovery.
fn sync_export(root: &Path, table: &str, bucket: &str, temporary: &str) -> Result<(Part, bool), String> {
    let timer = crate::day_profile::begin();
    let path = root.join(temporary);
    let file = fs::OpenOptions::new().read(true).write(true).open(&path).map_err(error)?;
    file.sync_all().map_err(error)?;
    drop(file);
    let bytes = fs::read(&path).map_err(error)?;
    let sha = format!("{:x}", Sha256::digest(&bytes));
    let name = format!("{table}-{sha}.parquet");
    let final_path = root.join(&name);
    let existing = final_path.exists();
    if existing && fs::read(&final_path).map_err(error)? != bytes {
        return Err("Abweichende vorhandene Parquet-Datei.".into());
    }
    let part = Part { table: table.into(), bucket: bucket.into(), file: name, sha256: sha, bytes: bytes.len() as u64 };
    crate::day_profile::end("publisher_file_sync", timer);
    Ok((part, existing))
}
fn pack(f: &Facts) -> Result<Vec<u8>, String> {
    pack_sized(f).map(|(bytes, _)| bytes)
}
struct CountWrites<W> { writer: W, bytes: usize }
impl<W: Write> Write for CountWrites<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let written = self.writer.write(bytes)?;
        self.bytes += written;
        Ok(written)
    }
    fn flush(&mut self) -> std::io::Result<()> { self.writer.flush() }
}
pub(crate) struct PackedFacts {
    pub(crate) facts: Facts,
    blob: Vec<u8>,
    raw_bytes: usize,
}
impl PackedFacts {
    pub(crate) fn new(facts: Facts) -> Result<Self,String> {
        let (blob,raw_bytes)=pack_sized(&facts)?;
        Ok(Self{facts,blob,raw_bytes})
    }
}
fn pack_input(f: &Facts, deferred: Option<&facts::DailyFacts<'_>>) -> Result<(Vec<u8>, usize), String> {
    if let Some(f)=deferred { pack_value_sized(f,f.row_count()) } else { pack_sized(f) }
}
fn pack_sized(f: &Facts) -> Result<(Vec<u8>, usize), String> {
    pack_value_sized(f,f.tables.values().map(Vec::len).sum())
}
fn pack_value_sized<T: Serialize + Sync>(f: &T, rows: usize) -> Result<(Vec<u8>, usize), String> {
    let timer=crate::day_profile::begin();
    static REFERENCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let threshold = if *REFERENCE.get_or_init(|| std::env::var_os("KM_P47_REFERENCE").is_some()) { 8192 } else { 4096 };
    let result=if rows < threshold { pack_serial_sized(f) } else { pack_pipelined_sized(f) };
    crate::day_profile::end("facts_pack",timer);
    result
}
#[cfg(test)]
#[test]
fn p47_real_day_pack_probe_preserves_exact_gzip_bytes() {
    use kocak_engine::{daily, world_start::initialize_genesis};
    let mut world = initialize_genesis(Default::default()).unwrap();
    let mut measurements = Vec::new();
    for report in [false, true] {
        if report { world.finance.opening.datum = "1990-01-15T00:00:00".into(); }
        daily::step(&mut world).unwrap();
        let facts = facts::project(&world, false).unwrap();
        let expected = pack_serial_sized(&facts).unwrap();
        let mut serial = Vec::new();
        let mut pipeline = Vec::new();
        for reverse in [false, true, true, false, false, true] {
            for threaded in [reverse, !reverse] {
                let start = std::time::Instant::now();
                let packed = if threaded { pack_pipelined_sized(&facts) } else { pack_serial_sized(&facts) }.unwrap();
                let elapsed = start.elapsed().as_secs_f64() * 1000.;
                assert_eq!(packed, expected, "complete gzip bytes and raw length");
                if threaded { pipeline.push(elapsed); } else { serial.push(elapsed); }
            }
        }
        assert_eq!(pack_sized(&facts).unwrap(), expected, "normal/report activation keeps the exact format");
        measurements.push(serde_json::json!({"report":facts.report,"rows":facts.tables.values().map(Vec::len).sum::<usize>(),"raw_bytes":expected.1,"serial_ms":serial,"pipeline_ms":pipeline}));
    }
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let plan = workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
    std::fs::write(plan.parent().unwrap().join("PACK_PROBE.json"), serde_json::to_vec(&measurements).unwrap()).unwrap();
}
fn pack_pipelined_sized<T: Serialize + Sync>(f: &T) -> Result<(Vec<u8>, usize), String> {
    let result = std::thread::scope(|scope| {
        let (sender, receiver) = std::sync::mpsc::sync_channel::<Vec<u8>>(2);
        let (recycle, returned) = std::sync::mpsc::sync_channel::<Vec<u8>>(1);
        let worker = std::thread::Builder::new().name("history-compressor".into()).spawn_scoped(scope, move || {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
            let mut work = std::time::Duration::ZERO;
            for mut block in receiver {
                let started = crate::day_profile::begin();
                encoder.write_all(&block).map_err(error)?;
                if let Some(started) = started { work += started.elapsed(); }
                block.clear();
                let _=recycle.try_send(block);
            }
            let started = crate::day_profile::begin();
            let result = encoder.finish().map_err(error);
            if let Some(started) = started {
                work += started.elapsed();
                eprintln!("{}", serde_json::json!({"daily_stage":"facts_compress_work","ms":work.as_secs_f64()*1000.}));
            }
            result
        });
        let Ok(worker) = worker else { return pack_serial_sized(f); };
        let mut writer = PackBlocks { sender, returned, buffer:Vec::with_capacity(64*1024), bytes:0, oversized:false };
        let serialized = serde_json::to_writer(&mut writer, f).map_err(error)
            .and_then(|_| writer.flush().map_err(error));
        // Never retry an oversized/failed buffered write while dropping it.
        let raw_bytes = writer.bytes;
        let oversized = writer.oversized;
        drop(writer); // close the channel before joining the compressor
        let packed = worker.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        // Large single writes use the exact previous path, without copying the
        // large source string or changing the compressor's input boundaries.
        if oversized { return pack_serial_sized(f); }
        serialized?;
        Ok((packed?, raw_bytes))
    });
    result
}
struct PackBlocks {
    sender: std::sync::mpsc::SyncSender<Vec<u8>>,
    returned: std::sync::mpsc::Receiver<Vec<u8>>,
    buffer: Vec<u8>,
    bytes: usize,
    oversized: bool,
}
impl PackBlocks {
    fn send_buffer(&mut self) -> std::io::Result<()> {
        if self.buffer.is_empty(){return Ok(());}
        let block=std::mem::take(&mut self.buffer);
        let size=block.len();
        self.sender.send(block).map_err(|_|std::io::Error::other("Kompression wurde beendet."))?;
        self.bytes+=size;
        self.buffer=self.returned.try_recv().unwrap_or_else(|_|Vec::with_capacity(64*1024));
        Ok(())
    }
}
impl Write for PackBlocks {
    fn write_all(&mut self, bytes:&[u8])->std::io::Result<()> {
        if bytes.len()<64*1024-self.buffer.len() {
            self.buffer.extend_from_slice(bytes);
            return Ok(());
        }
        self.write(bytes).map(|_|())
    }
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > 64*1024 {
            self.oversized = true;
            return Err(std::io::Error::other("Serieller Packpfad erforderlich."));
        }
        // Preserve BufWriter's original boundaries: flush BEFORE a fragment
        // that does not fit; a whole-capacity write bypasses buffering. Move
        // owned blocks instead of copying the buffer into another allocation.
        if self.buffer.len()+bytes.len()>64*1024 {self.send_buffer()?;}
        self.buffer.extend_from_slice(bytes);
        if bytes.len()==64*1024 {self.send_buffer()?;}
        Ok(bytes.len())
    }
    // BufWriter flushes its bytes here; deflate itself must not receive a new
    // flush marker, which would change the existing gzip bytes.
    fn flush(&mut self) -> std::io::Result<()> { self.send_buffer() }
}
fn pack_serial_sized<T: Serialize>(f: &T) -> Result<(Vec<u8>, usize), String> {
    // Bound the raw serialization buffer; no complete uncompressed JSON copy.
    // Buffer small serde writes before feeding the same existing gzip format.
    let mut writer=BufWriter::with_capacity(64*1024,CountWrites { writer:GzEncoder::new(vec![],Compression::fast()), bytes:0 });
    serde_json::to_writer(&mut writer,f).map_err(error)?;
    let counted=writer.into_inner().map_err(error)?;
    let result=counted.writer.finish().map(|bytes| (bytes, counted.bytes)).map_err(error);
    result
}
fn unpack(bytes: &[u8]) -> Result<Facts, String> {
    let mut out = vec![];
    GzDecoder::new(bytes)
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut out)
        .map_err(error)?;
    if out.len() > 64 * 1024 * 1024 {
        return Err("Historienpuffer zu groß.".into());
    }
    serde_json::from_slice(&out).map_err(error)
}


fn unpack_prefix(captured: &mut Vec<(String,Vec<u8>)>, limit: usize) -> Result<Vec<Facts>,String> {
    let parallel=captured.len()>1 && captured.iter().map(|(_,b)|b.len()).sum::<usize>()>=128*1024;
    unpack_prefix_mode(captured,limit,parallel)
}
fn inflate_buffer(bytes:&[u8],remaining:usize)->Vec<u8>{
    // ISIZE is only a bounded allocation hint, never trusted for validation.
    let hint=bytes.get(bytes.len().saturating_sub(4)..).and_then(|v|<[u8;4]>::try_from(v).ok()).map(u32::from_le_bytes).unwrap_or(0) as usize;
    let capacity=if !w04_reference() && hint<=remaining.saturating_add(1) && hint<=bytes.len().saturating_mul(64){hint}else{0};
    Vec::with_capacity(capacity)
}
fn w04_reference()->bool{
    static VALUE:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    *VALUE.get_or_init(||std::env::var_os("KM_W04_REFERENCE").is_some())
}
fn unpack_prefix_mode(captured: &mut Vec<(String,Vec<u8>)>, limit: usize, parallel: bool) -> Result<Vec<Facts>,String> {
    if !parallel {return unpack_prefix_serial(captured,limit);}
    std::thread::scope(|scope| {
        // Original bounded single JSON lane; the full accepted prefix, raw
        // buffers and one-byte lookahead retain their original byte limit.
        let (send,recv)=std::sync::mpsc::sync_channel::<Vec<u8>>(1);
        let worker=std::thread::Builder::new().name("history-json-prefix".into()).spawn_scoped(scope,move || {
            let mut facts=Vec::new();
            let profile=crate::day_profile::begin().is_some();
            let mut work=std::time::Duration::ZERO;
            for raw in recv {
                let started=crate::day_profile::begin();
                let parsed=serde_json::from_slice(&raw).map_err(error);
                if let Some(started)=started {work+=started.elapsed();}
                facts.push(parsed?);
            }
            if profile {eprintln!("{}",serde_json::json!({"daily_stage":"publisher_json_work","ms":work.as_secs_f64()*1000.}));}
            Ok::<Vec<Facts>,String>(facts)
        });
        let Ok(worker)=worker else {return unpack_prefix_serial(captured,limit);};
        let mut remaining=limit;
        let mut accepted=0;
        let mut inflate_error=None;
        let mut work=std::time::Duration::ZERO;
        let profile=crate::day_profile::begin().is_some();
        for (_,bytes) in captured.iter() {
            let started=crate::day_profile::begin();
            let mut raw=inflate_buffer(bytes,remaining);
            let inflated=GzDecoder::new(bytes.as_slice()).take(remaining as u64+1).read_to_end(&mut raw);
            if let Some(started)=started {work+=started.elapsed();}
            if let Err(e)=inflated {inflate_error=Some(error(e));break;}
            if raw.len()>remaining {
                if accepted==0 {inflate_error=Some("Ein einzelner Historienstand überschreitet das Rohdatenbudget.".into());}
                break;
            }
            remaining-=raw.len();
            if send.send(raw).is_err(){break;}
            accepted+=1;
        }
        drop(send);
        let facts=worker.join().unwrap_or_else(|panic|std::panic::resume_unwind(panic))?;
        if let Some(e)=inflate_error {return Err(e);}
        if facts.len()!=accepted {return Err("Unvollständiges Entpacken des Historienpräfixes.".into());}
        if profile {eprintln!("{}",serde_json::json!({"daily_stage":"publisher_inflate_work","ms":work.as_secs_f64()*1000.}));}
        captured.truncate(facts.len());
        Ok(facts)
    })
}

fn unpack_prefix_serial(captured: &mut Vec<(String,Vec<u8>)>, limit: usize) -> Result<Vec<Facts>,String> {
    let mut pending=Vec::new();let mut remaining=limit;
    for (_,bytes) in captured.iter() {
        let mut out=inflate_buffer(bytes,remaining);GzDecoder::new(bytes.as_slice()).take(remaining as u64+1).read_to_end(&mut out).map_err(error)?;
        if out.len()>remaining {
            if pending.is_empty() {return Err("Ein einzelner Historienstand überschreitet das Rohdatenbudget.".into());}
            break; // Dense days form smaller batches; the uncaptured suffix stays durable.
        }
        remaining-=out.len();pending.push(serde_json::from_slice(&out).map_err(error)?);
    }
    captured.truncate(pending.len());
    Ok(pending)
}
#[cfg(test)]
mod publication_budget_tests {
    use super::*;
    #[test]
    fn p44_focused_report_projection_and_pack_comparison() {
        let Ok(source)=std::env::var("KM_P44_MATURE_SOURCE") else {return;};
        let mut w=kocak_engine::checkpoint::load(Path::new(&source)).unwrap();
        // Use the actual mature instruments and production relationships.
        // Only select report projection; do not run or change economic rules.
        w.daily.last_completed=Some("2040-03-15T00:00:00".into());
        let mut old=vec![];let mut new=vec![];let mut reference=None;
        for pair in 0..8 {
            for streamed in if pair%2==0 {[false,true]} else {[true,false]} {
                let start=std::time::Instant::now();
                let packed=if streamed {
                    let f=facts::DailyFacts::new(&w).unwrap();pack_input(&f.base,Some(&f)).unwrap()
                } else {let f=facts::project(&w,false).unwrap();pack_sized(&f).unwrap()};
                let ms=start.elapsed().as_secs_f64()*1000.;
                if let Some(expected)=&reference {assert_eq!(&packed,expected);} else {reference=Some(packed);}
                if streamed {new.push(ms);} else {old.push(ms);}
            }
        }
        let workspace=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let plan=workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
        let result=serde_json::json!({"reference_ms":old,"streamed_ms":new,"exact_gzip_and_raw_length":true,"pairs":8,"scope":"Same in-memory mature report; projection, pack and destruction included. Alternating order. SQLite and UI excluded; not a complete-day benchmark."});
        std::fs::write(plan.parent().unwrap().join("FOCUSED_REPORT_BENCH.json"),serde_json::to_vec_pretty(&result).unwrap()).unwrap();
        println!("{result}");
    }
    #[test]
    fn p44_report_stream_preserves_exact_json_gzip_rows_and_replacement() {
        let mut w=kocak_engine::world_start::initialize_genesis(Default::default()).unwrap();
        let rng=serde_json::to_vec(&w.rng).unwrap();
        for (i,r) in w.finance.funds.iter_mut().enumerate() {
            r.asset.holdings.entries=(0..40).map(|j|kocak_engine::fund_opening::FundHolding {
                ticker:format!("A Ω\0 {}",j%3),asset_type:"Stock".into(),
                weight:match j {0=>-0.0,1=>f64::NAN,2=>f64::INFINITY,_=>0.010000000000000002+(i+j) as f64/1000.},
            }).collect();
        }
        for (i,r) in w.finance.market.companies.iter_mut().enumerate() {
            r.asset.production.output_mix.0=if i%3==0 {vec![("".into(),4.),("Ω".into(),-1.)]} else {
                vec![("Ω".into(),0.010000000000000002),("DUP".into(),1.),("DUP".into(),2.),("negative".into(),-2.)]
            };
            r.asset.production.production_capacity=if i%3==0 {-1.} else {0.010000000000000002};
        }
        for reversed in [false,true] {
            if reversed {
                w.finance.funds.reverse();w.finance.market.companies.reverse();
                for r in &mut w.finance.funds {r.asset.holdings.entries.reverse();}
            }
            for date in ["1990-01-14","1990-01-15"] {
                w.finance.opening.datum=format!("{date}T00:00:00");
                let expected=facts::project(&w,false).unwrap();
                let daily=facts::DailyFacts::new(&w).unwrap();
                assert_eq!(daily.row_count(),expected.tables.values().map(Vec::len).sum::<usize>());
                let bytes=serde_json::to_vec(&expected).unwrap();
                assert_eq!(serde_json::to_vec(&daily).unwrap(),bytes,"ordered JSON including nonfinite/null: {date}");
                assert_eq!(serde_json::to_vec(&daily.materialize()).unwrap(),bytes);
                assert_eq!(pack_input(&daily.base,Some(&daily)).unwrap(),pack_sized(&expected).unwrap(),"gzip bytes and raw length");
            }
        }
        assert_eq!(serde_json::to_vec(&w.rng).unwrap(),rng);
        let workspace=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let plan=workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
        let folder=plan.parent().unwrap().join(format!("checks/p44-replace-{}",std::process::id()));
        let library=workspace.join(".cache/duckdb/1.4.4/duckdb.dll");
        let mut store=HistoryStore::open(&folder,&library,&folder.join("unused.sqlite")).unwrap();
        let first=facts::project(&w,false).unwrap();store.record(&first).unwrap();
        w.finance.funds[0].asset.holdings.entries[0].weight=0.317;
        let daily=facts::DailyFacts::new(&w).unwrap();
        store.record_daily(&daily).unwrap();
        let mut expected=daily.materialize();
        for table in ["politics_events","country_politics_monthly"] {
            let mut rows=first.tables[table].clone();rows.extend(expected.tables.remove(table).unwrap());
            expected.tables.insert(table.into(),rows);
        }
        let actual:Vec<u8>=store.db.query_row("SELECT payload FROM pending WHERE date=?1",[&daily.base.date],|r|r.get(0)).unwrap();
        assert_eq!(actual,pack_sized(&expected).unwrap().0,"same date must materialize and retain political merge order");
    }
    #[test]
    fn p41_finished_confirmation_and_pack_keep_bytes_replacements_and_error_priority() {
        use serde_json::json;
        let workspace=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let plan=workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
        let base=plan.parent().unwrap().join(format!("checks/p41-overlap-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let library=workspace.join(".cache/duckdb/1.4.4/duckdb.dll");
        let make=|date:&str,price:f64,count:usize|Facts {date:date.into(),report:count>1,tables:[("asset_daily".into(),(0..count).map(|i|vec![json!(date),json!(format!("AΩ{i}")),json!("Stock"),json!("Name"),json!("Ameron"),json!("Industry"),json!(price+i as f64/31.),json!(0.010000000000000002),json!(1000.),json!(200.),json!(10.),json!("AA")]).collect())].into_iter().collect()};
        for case in 0..5 {
            let mut results=Vec::new();
            for overlap in [false,true] {
                let folder=base.join(format!("{case}-{overlap}"));
                let mut store=HistoryStore::open(&folder,&library,&folder.join("unused.sqlite")).unwrap();
                store.record_mode(&make("2040-01-01",1.,1),false).unwrap();
                let (ready,seen)=std::sync::mpsc::channel();let (release,hold)=std::sync::mpsc::channel();let mut first=true;
                store.start_background_with_hook(move |phase| {if phase==PublishPhase::FileSynced && first {first=false;ready.send(()).unwrap();hold.recv().unwrap();}}).unwrap();
                seen.recv_timeout(Wait::from_secs(15)).unwrap();
                if case==4 {store.record_mode(&make("2040-01-01",20.,1),false).unwrap();}
                release.send(()).unwrap();
                let start=std::time::Instant::now();
                while !store.background.as_ref().unwrap().is_finished(){assert!(start.elapsed()<Wait::from_secs(15));std::thread::sleep(Wait::from_millis(1));}
                let incoming=if case<3 {make("2040-01-02",3.,8192*(1<<case))}else{make("2040-01-01",30.,1)};
                let start=std::time::Instant::now();store.record_mode(&incoming,overlap).unwrap();let ms=start.elapsed().as_secs_f64()*1000.;
                let rows:Vec<(String,Vec<u8>)>=store.db.prepare("SELECT date,payload FROM pending ORDER BY date").unwrap().query_map([],|r|Ok((r.get(0)?,r.get(1)?))).unwrap().collect::<Result<_,_>>().unwrap();
                results.push((store.manifest.clone(),rows));
                println!("{}",json!({"p41_case":case,"overlap":overlap,"ms":ms,"rows":incoming.tables["asset_daily"].len()}));
            }
            assert_eq!(results[0],results[1],"head and compressed pending bytes: case {case}");
        }
        for corrupt_pending in [false,true] {
            let mut errors=Vec::new();
            for overlap in [false,true] {
                let folder=base.join(format!("error-{corrupt_pending}-{overlap}"));
                let mut store=HistoryStore::open(&folder,&library,&folder.join("unused.sqlite")).unwrap();
                store.background=Some(std::thread::spawn(||Err("controlled publisher failure".to_string())));
                while !store.background.as_ref().unwrap().is_finished(){std::thread::yield_now();}
                if corrupt_pending {store.db.execute("DROP TABLE pending",[]).unwrap();}
                errors.push(store.record_mode(&make("2040-01-02",3.,8192),overlap).unwrap_err());
                assert!(store.manifest.latest.is_none());
                if !corrupt_pending {assert!(store.pending().unwrap().is_empty());}
            }
            assert_eq!(errors,vec!["controlled publisher failure";2]);
        }
        let mut errors=Vec::new();
        for overlap in [false,true] {
            let folder=base.join(format!("head-error-{overlap}"));
            let mut store=HistoryStore::open(&folder,&library,&folder.join("unused.sqlite")).unwrap();
            store.record_mode(&make("2040-01-01",1.,1),false).unwrap();
            store.start_background_with_hook(|_|()).unwrap();
            let start=std::time::Instant::now();
            while !store.background.as_ref().unwrap().is_finished(){assert!(start.elapsed()<Wait::from_secs(15));std::thread::sleep(Wait::from_millis(1));}
            store.db.execute("DROP TABLE head",[]).unwrap();
            errors.push(store.record_mode(&make("2040-01-02",3.,8192),overlap).unwrap_err());
            assert!(store.manifest.latest.is_none());
            assert_eq!(serde_json::to_vec(&store.pending().unwrap()).unwrap(),serde_json::to_vec(&vec![make("2040-01-01",1.,1)]).unwrap());
        }
        assert_eq!(errors[0],errors[1]);assert!(errors[0].contains("head"));
    }
    #[test]
    fn p40_decode_overlap_preserves_order_limits_errors_and_scaled_facts() {
        use serde_json::json;
        let encode=|raw:&[u8]| {let mut w=GzEncoder::new(Vec::new(),Compression::fast());w.write_all(raw).unwrap();w.finish().unwrap()};
        let mut compared=0;
        for factor in [1,2,4] {
            let mut raw=Vec::new();let mut original=Vec::new();
            for day in 1..=4 {
                let f=Facts {date:format!("2040-01-{day:02}"),report:day==2,tables:[("rows".into(),(0..2048*factor).map(|i|vec![json!(i),json!(format!("Ω\0 {:016x}",(i as u64).wrapping_mul(0x9e3779b97f4a7c15))),json!(0.010000000000000002+i as f64/31.),json!(null),json!({"nested":[day,i,true]})]).collect())].into_iter().collect()};
                let bytes=serde_json::to_vec(&f).unwrap();original.push((f.date.clone(),encode(&bytes)));raw.push(bytes.len());
            }
            let mut serial=original.clone();let start=std::time::Instant::now();let expected=unpack_prefix_serial(&mut serial,64*1024*1024).unwrap();let old=start.elapsed().as_secs_f64()*1000.;
            let mut parallel=original.clone();let start=std::time::Instant::now();let actual=unpack_prefix_mode(&mut parallel,64*1024*1024,true).unwrap();let new=start.elapsed().as_secs_f64()*1000.;
            assert_eq!(serde_json::to_vec(&actual).unwrap(),serde_json::to_vec(&expected).unwrap());assert_eq!(serial,parallel);
            let mut dispatched=original.clone();assert_eq!(serde_json::to_vec(&unpack_prefix(&mut dispatched,64*1024*1024).unwrap()).unwrap(),serde_json::to_vec(&expected).unwrap());
            println!("{}",json!({"p40_decode_factor":factor,"rows":2048*factor*4,"raw_bytes":raw.iter().sum::<usize>(),"serial_ms":old,"overlapped_ms":new,"exact":true}));
            for limit in [0,raw[0]-1,raw[0],raw[0]+raw[1]+raw[2]/2,raw.iter().sum()] {
                let mut a=original.clone();let mut b=original.clone();
                let a_result=unpack_prefix_serial(&mut a,limit).map(|v|serde_json::to_vec(&v).unwrap());
                let b_result=unpack_prefix_mode(&mut b,limit,true).map(|v|serde_json::to_vec(&v).unwrap());
                assert_eq!(a_result,b_result,"factor={factor}, limit={limit}");assert_eq!(a,b);compared+=1;
            }
        }
        let invalid=encode(b"{");let valid=encode(br#"{"date":"2040-01-01","report":false,"tables":{}}"#);
        let mut bad_crc=valid.clone();let last=bad_crc.len()-1;bad_crc[last]^=1;
        for payloads in [vec![invalid.clone(),b"bad gzip".to_vec()],vec![valid.clone(),bad_crc],vec![valid.clone(),invalid],vec![vec![],valid]] {
            let original:Vec<_>=payloads.into_iter().enumerate().map(|(i,b)|(i.to_string(),b)).collect();
            let mut a=original.clone();let mut b=original.clone();
            let expected=unpack_prefix_serial(&mut a,1024*1024).map(|v|serde_json::to_vec(&v).unwrap());
            let actual=unpack_prefix_mode(&mut b,1024*1024,true).map(|v|serde_json::to_vec(&v).unwrap());
            assert!(expected.is_err());assert_eq!(actual,expected);assert_eq!(a,original);assert_eq!(b,original);compared+=1;
        }
        assert_eq!(compared,19);
        // Exercise the actual publication cap as well as the scaled limits.
        // Only compressed fixtures persist; large strings/raw buffers are scoped.
        {
            let f=Facts {date:"2040-01-01".into(),report:true,tables:[("rows".into(),vec![vec![json!("x".repeat(33*1024*1024))]])].into_iter().collect()};
            let packed=pack_serial_sized(&f).unwrap().0;
            let original=vec![("a".into(),packed.clone()),("b".into(),packed)];
            let mut a=original.clone();let mut b=original.clone();
            let expected=unpack_prefix_serial(&mut a,64*1024*1024).unwrap();
            let actual=unpack_prefix_mode(&mut b,64*1024*1024,true).unwrap();
            assert_eq!(actual.len(),1);assert_eq!(a,b);assert_eq!(a,original[..1]);
            assert_eq!(serde_json::to_vec(&actual).unwrap(),serde_json::to_vec(&expected).unwrap());
        }
        {
            let f=Facts {date:"2040-01-01".into(),report:true,tables:[("rows".into(),vec![vec![json!("x".repeat(65*1024*1024))]])].into_iter().collect()};
            let original=vec![("a".into(),pack_serial_sized(&f).unwrap().0)];
            let mut rows=original.clone();
            assert!(unpack_prefix_mode(&mut rows,64*1024*1024,true).unwrap_err().contains("Rohdatenbudget"));
            assert_eq!(rows,original);
        }
    }
    #[test]
    fn p37_publish_pipeline_matches_canonical_files_and_recovers_failed_batch() {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let plan = workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
        let folder = plan.parent().unwrap().join(format!("checks/p37-export/{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let library = workspace.join(".cache/duckdb/1.4.4/duckdb.dll");
        let store = HistoryStore::open(&folder, &library, &folder.join("unused.sqlite")).unwrap();
        let duck = Duck::open(&library).unwrap();
        let requests = [
            ("asset_daily", "2020-01", "SELECT DATE '2020-01-01' date, 'Ω' ticker, 0.010000000000000002::DOUBLE price ORDER BY ALL"),
            ("asset_daily", "2020-02", "SELECT DATE '2020-02-01' date, 'B' ticker, NULL::DOUBLE price ORDER BY ALL"),
            ("asset_daily", "2020-03", "SELECT DATE '2020-03-01' date, 'C' ticker, -1.25::DOUBLE price ORDER BY ALL"),
        ];
        let mut phases = 0;
        let parts = store.publish_many(&duck, &requests, &mut |phase| {
            assert_eq!(phase, PublishPhase::FileSynced);
            phases += 1;
        }).unwrap();
        assert_eq!(phases, requests.len());
        for (index, (part, (_, _, sql))) in parts.iter().zip(requests).enumerate() {
            let reference = folder.join(format!("reference-{index}.parquet"));
            duck.exec(&format!("COPY ({sql}) TO {} (FORMAT PARQUET, COMPRESSION ZSTD)", path_literal(&reference).unwrap())).unwrap();
            assert_eq!(fs::read(folder.join(&part.file)).unwrap(), fs::read(reference).unwrap());
        }
        // Existing identical content uses the same verification and rename rules.
        assert_eq!(store.publish_many(&duck, &requests, &mut |_|()).unwrap(), parts);
        let head = store.manifest.clone();
        assert!(store.publish_many(&duck, &[
            requests[0], ("asset_daily", "bad", "SELECT missing_column")
        ], &mut |_| panic!("an incomplete batch must not publish")).is_err());
        assert_eq!(store.manifest, head);
        assert!(store.db.query_row("SELECT count(*) FROM owned WHERE file LIKE 'export-%.tmp'", [], |r|r.get::<_, i64>(0)).unwrap() > 0);
        drop(store);
        let reopened = HistoryStore::open(&folder, &library, &folder.join("unused.sqlite")).unwrap();
        reopened.collect_garbage().unwrap();
        assert_eq!(reopened.db.query_row("SELECT count(*) FROM owned", [], |r|r.get::<_, i64>(0)).unwrap(), 0);
        assert!(folder.join("reference-0.parquet").exists(), "unowned reference files must survive");
    }
    #[test]
    fn p36_pipeline_preserves_every_gzip_byte_and_large_write_fallback() {
        use serde_json::json;
        let mut facts=Facts { date:"2040-02-15".into(), report:true, tables:[("rows".into(), (0..20000).map(|i|vec![json!("2040-02-15"),json!(format!("Ω\0 ticker {}",i%17)),json!(0.010000000000000002+i as f64/31.),json!(null),json!({"nested":["Needs",true,i]})]).collect())].into_iter().collect() };
        let original=pack_serial_sized(&facts).unwrap();
        for _ in 0..2 {
            let actual=pack_sized(&facts).unwrap();
            assert_eq!(actual,original,"multi-block stream must preserve the full gzip bytes and raw length");
        }
        facts.tables.get_mut("rows").unwrap().truncate(1);
        for size in [65535,65536,65537,130000] {
            facts.tables.get_mut("rows").unwrap()[0][1]=json!("x".repeat(size));
            assert_eq!(pack_pipelined_sized(&facts).unwrap(),pack_serial_sized(&facts).unwrap(),"large direct writer call {size}");
        }
    }
    #[test]
    fn p35_boundary_trim_skips_only_unchanged_owned_canonical_rows() {
        use serde_json::json;
        let workspace=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let plan=workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
        let folder=plan.parent().unwrap().join(format!("checks/p35-trim/{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let library=workspace.join(".cache/duckdb/1.4.4/duckdb.dll");
        let store=HistoryStore::open(&folder,&library,&folder.join("unused.sqlite")).unwrap();
        let duck=Duck::open(&library).unwrap();
        duck.exec(&format!("CREATE TABLE asset_daily ({})",sql_columns("asset_daily").unwrap())).unwrap();
        let rows:Vec<_>=["2018-01-15","2018-01-20"].into_iter().map(|d|vec![json!(d),json!("A"),json!("Stock"),json!("Ω"),json!("GD"),json!("Test"),json!(1.25),json!(0.),json!(1.),json!(0.),json!(0.),json!("AAA")]).collect();
        duck.append("asset_daily",&facts::schema().tables["asset_daily"].iter().map(|c|c.1.clone()).collect::<Vec<_>>(),&rows).unwrap();
        let part=store.publish(&duck,"asset_daily","2018-01","SELECT * FROM asset_daily ORDER BY ALL",&mut |_|()).unwrap();
        let mut manifest=Manifest { version:1,world_id:"p35".into(),history_id:"p35-trim".into(),parts:vec![part],last_monthly:Some("2019-12-31".into()),last_yearly:Some("2019-12-31".into()),latest:Some("2020-01-18".into()) };
        let mut exports=0;
        store.compact(&mut manifest,"2020-01-18",&mut |p|if p==PublishPhase::FileSynced {exports+=1}).unwrap();
        assert_eq!(exports,1,"an expired date must really be removed");
        let retained=manifest.parts[0].clone();
        exports=0;
        store.compact(&mut manifest,"2020-01-19",&mut |p|if p==PublishPhase::FileSynced {exports+=1}).unwrap();
        assert_eq!(exports,0,"unchanged canonical rows need no export/fsync/rename");
        assert_eq!(manifest.parts[0],retained);
        let result=store.query_database_for(&manifest,&[],Some(&["asset_daily"])).unwrap().query("SELECT * FROM asset_daily ORDER BY ALL").unwrap();
        assert_eq!(result,rows[1..]);
        duck.exec("INSERT INTO asset_daily DEFAULT VALUES").unwrap();
        manifest.parts[0]=store.publish(&duck,"asset_daily","2018-01","SELECT * FROM asset_daily ORDER BY ALL",&mut |_|()).unwrap();
        exports=0;
        store.compact(&mut manifest,"2020-01-19",&mut |p|if p==PublishPhase::FileSynced {exports+=1}).unwrap();
        assert_eq!(exports,1,"NULL dates must not survive a skipped trim");
        let result=store.query_database_for(&manifest,&[],Some(&["asset_daily"])).unwrap().query("SELECT * FROM asset_daily ORDER BY ALL").unwrap();
        assert_eq!(result,rows[1..]);
        store.db.execute("DELETE FROM owned WHERE file=?1",[&manifest.parts[0].file]).unwrap();
        exports=0;
        store.compact(&mut manifest,"2020-01-19",&mut |p|if p==PublishPhase::FileSynced {exports+=1}).unwrap();
        assert_eq!(exports,1,"unowned/imported files retain the canonical original path");
    }
    #[test]
    fn p34_pack_size_preserves_original_payload_and_reader_cap() {
        let mut facts = Facts { date:"2020-01-01".into(), report:false, tables:[("unused".into(),vec![vec![serde_json::json!("Ω\n\u{0000}"),serde_json::json!(0.010000000000000002)]])].into_iter().collect() };
        let mut original=BufWriter::with_capacity(64*1024,GzEncoder::new(vec![],Compression::fast()));
        serde_json::to_writer(&mut original,&facts).unwrap();
        let original=original.into_inner().unwrap().finish().unwrap();
        let (actual,size)=pack_sized(&facts).unwrap();
        assert_eq!(actual,original,"counting forwards identical chunks to the same encoder");
        assert_eq!(size,serde_json::to_vec(&facts).unwrap().len());
        facts.tables.get_mut("unused").unwrap()[0][0]=serde_json::Value::String("x".repeat(64*1024*1024));
        let (bytes,size)=pack_sized(&facts).unwrap();
        assert!(size>64*1024*1024,"oversized facts cannot enter the warm cache");
        assert!(crate::read::project(&bytes,&[]).unwrap_err().contains("zu groß"));
    }
    #[test]
    fn p26_variable_size_prefix_preserves_dense_suffix() {
        let first=Facts{date:"1990-01-01".into(),report:false,tables:Default::default()};
        let second=Facts{date:"1990-01-02".into(),..first.clone()};
        let mut rows=vec![(first.date.clone(),pack(&first).unwrap()),(second.date.clone(),pack(&second).unwrap())];
        let original=rows.clone();let budget=serde_json::to_vec(&first).unwrap().len()+1;
        let values=unpack_prefix(&mut rows,budget).unwrap();
        assert_eq!(values.len(),1);assert_eq!(rows,original[..1]);assert_eq!(values[0].date,first.date);
        let mut tail=original[1..].to_vec();assert_eq!(unpack_prefix(&mut tail,budget).unwrap()[0].date,second.date);
        let mut too_small=original;assert!(unpack_prefix(&mut too_small,1).is_err());assert_eq!(too_small.len(),2);
    }
}
