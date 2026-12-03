//! Serial application boundary: world operations plus the corresponding facts.
use crate::{
    facts::{self, Facts},
    series::{SeriesPoint, SeriesRequest},
    store::{HistoryStore, Manifest},
};
use kocak_engine::{
    checkpoint::{self, SaveInfo},
    investor_trading::InvestorOrder,
    world_config::WorldGenerationConfig,
    world_start::{WorldSession, WorldSummary},
};
use std::{ops::Deref, path::PathBuf};
#[cfg(test)]
#[path = "runtime_model_tests.rs"]
mod model_tests;
#[cfg(test)]
mod p44_tests {
    use super::*;
    #[test]
    fn p44_failed_report_takeover_retains_complete_facts_and_retries_without_frame() {
        use crate::display::ViewRequest;
        let workspace=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let plan=workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
        let root=plan.parent().unwrap().join(format!("checks/p44-report-error-{}",std::process::id()));
        let library=workspace.join(".cache/duckdb/1.4.4/duckdb.dll");
        let mut app=ApplicationSession::new(root.clone(),library);
        app.start(WorldGenerationConfig {world_id:"p44-report-error".into(),..Default::default()}).unwrap();
        // Exercise the real prepared-day API on a report boundary without
        // generating fourteen irrelevant test days or a large saved world.
        let w=app.world.world.as_mut().unwrap();
        w.finance.opening.datum="1990-01-15T00:00:00".into();w.daily.trading_days=14;
        let db=rusqlite::Connection::open(root.join("history/operating.sqlite")).unwrap();
        // A second test connection must retain the live store's PERSIST
        // journal too; DELETE cannot unlink its open journal on Windows.
        db.pragma_update(None,"journal_mode","PERSIST").unwrap();
        db.pragma_update(None,"synchronous","EXTRA").unwrap();
        db.execute_batch("CREATE TRIGGER reject_report BEFORE INSERT ON pending WHEN NEW.date='1990-01-15' BEGIN SELECT RAISE(FAIL,'p44 controlled report failure'); END").unwrap();
        let result=app.advance_display("p44-report-error",14,false,vec![ViewRequest {command:"shell_view".into(),args:serde_json::json!({"worldId":"p44-report-error","displayed":[]})}]);
        let error=match result {Ok(_)=>panic!("failed report escaped as a prepared frame"),Err(error)=>error};
        assert!(error.contains("p44 controlled report failure"));
        assert_eq!(app.summary().unwrap().trading_days,15);
        let expected=facts::project(app.world.world.as_ref().unwrap(),false).unwrap();
        assert!(expected.report&&!expected.tables["company_daily"].is_empty());
        assert_eq!(serde_json::to_vec(app.pending.as_ref().unwrap()).unwrap(),serde_json::to_vec(&expected).unwrap());
        assert!(!app.world.world.as_ref().unwrap().daily.running);
        db.execute_batch("DROP TRIGGER reject_report").unwrap();drop(db);
        assert!(app.advance("p44-report-error",14,false).is_err());
        assert!(app.pending.is_none());assert_eq!(app.summary().unwrap().trading_days,15);
        let recorded=app.history.as_ref().unwrap().pending().unwrap();
        let report=recorded.iter().find(|f|f.date==expected.date).unwrap();
        assert_eq!(serde_json::to_vec(report).unwrap(),serde_json::to_vec(&expected).unwrap());
        app.advance("p44-report-error",15,false).unwrap();
        assert_eq!(app.summary().unwrap().trading_days,16);
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SavePhase {
    HistoryReady,
    SaveCommitted,
}
// One optional scoped helper, never detached or queued. The history result
// keeps its original error priority; every started helper is joined even when
// publication fails. The private serial branch also covers spawn failure.
fn save_work<P:Send,M>(prepare:impl Fn()->Result<P,String>+Sync,history:impl FnOnce()->Result<M,String>,parallel:bool)->Result<(P,M),String>{
    let total=crate::day_profile::begin();
    let result=std::thread::scope(|scope|{
        let worker=if parallel{std::thread::Builder::new().name("save-prepare".into()).spawn_scoped(scope,&prepare).ok()}else{None};
        let start=crate::day_profile::begin();let metadata=history();crate::day_profile::end("save_history_flush_and_metadata",start);
        let start=crate::day_profile::begin();
        let prepared=match worker{
            Some(worker)=>worker.join().map_err(|_|"Save preparation failed.".to_owned()).and_then(|r|r),
            None=>if metadata.is_ok(){prepare()}else{Err("History preparation failed.".into())},
        };
        crate::day_profile::end("save_prepare_join_or_fallback",start);
        let metadata=metadata?;Ok((prepared?,metadata))
    });
    crate::day_profile::end("save_preparation_and_history",total);result
}
pub struct ApplicationSession {
    // Declared first so ordinary session destruction joins before other fields.
    retired_world: crate::retirement::Retirement,
    pub world: WorldSession,
    pub history: Option<HistoryStore>,
    pub(crate) root: PathBuf,
    pub(crate) library: PathBuf,
    pub(crate) pending: Option<Facts>,
    pub(crate) analysis_epoch: std::sync::Arc<crate::analysis::AnalysisEpoch>,
    pub(crate) view_revision: u64,
}
impl Deref for ApplicationSession {
    type Target = WorldSession;
    fn deref(&self) -> &Self::Target {
        &self.world
    }
}
impl ApplicationSession {
    pub fn new(root: PathBuf, library: PathBuf) -> Self {
        Self {
            retired_world: Default::default(),
            world: WorldSession::default(),
            history: None,
            root,
            library,
            pending: None,
            analysis_epoch: Default::default(),
            view_revision: 0,
        }
    }
    fn ensure_history(&mut self) -> Result<(), String> {
        if self.history.is_none() {
            crate::duck::Duck::open(&self.library)?;
            self.history = Some(HistoryStore::open(
                &self.root.join("history"),
                &self.library,
                &self.root.join("current-world.sqlite"),
            )?);
        }
        Ok(())
    }
    pub(crate) fn sync(&mut self) -> Result<(), String> {
        if let Some(store)=&mut self.history {
            store.enable_background();
            if let Err(error)=store.poll_background() {
                if let Some(w)=&mut self.world.world { w.daily.running=false; }
                return Err(error);
            }
        }
        if let Some(facts) = &self.pending {
            self.history
                .as_mut()
                .ok_or("Historie fehlt.")?
                .record(facts)?;
            self.pending = None;
            self.drain_political_buffers();
        }
        Ok(())
    }
    pub(crate) fn drain_political_buffers(&mut self) {
        if let Some(w) = &mut self.world.world {
            if let Some(s)=&mut w.daily.prices{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.property{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.energy{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.resources{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.mergers{s.events.clear();s.past_rows.clear();}
            w.politics_events.clear();
            w.daily.politics_months.clear();
            if let Some(s)=&mut w.daily.releases{s.events.clear();s.quarters.clear();}
        }
    }
    pub(crate) fn clear_generation_pending(&mut self) {
        self.replace_analysis_epoch();
        self.pending = None;
        self.drain_political_buffers();
    }
    pub fn start(&mut self, config: WorldGenerationConfig) -> Result<WorldSummary, String> {
        self.finish_retired_world()?;
        let mut candidate = WorldSession::default();
        let summary = candidate.start(config)?;
        self.ensure_history()?;
        self.history
            .as_mut()
            .unwrap()
            .start(candidate.world.as_ref().unwrap())?;
        self.world = candidate;
        self.replace_analysis_epoch();
        self.pending = None;
        self.drain_political_buffers();
        Ok(summary)
    }
    pub fn set_running(&mut self, id: &str, running: bool) -> Result<WorldSummary, String> {
        self.view_revision = self.view_revision.wrapping_add(1);
        if running {
            self.sync()?;
        }
        self.world.set_running(id, running)
    }
    fn begin_day(&mut self, id: &str, day: u64, automatic: bool) -> Result<WorldSummary, String> {
        self.finish_retired_world()?;
        let timer=crate::day_profile::begin();
        self.sync()?;
        crate::day_profile::end("sync_before",timer);
        self.view_revision = self.view_revision.wrapping_add(1);
        let timer=crate::day_profile::begin();
        let summary = self.world.advance(id, day, automatic)?;
        crate::day_profile::end("world_advance",timer);
        Ok(summary)
    }
    fn record_day(world: &kocak_engine::world_start::GenesisWorld, history: &mut Option<HistoryStore>, pending: &mut Option<Facts>) -> Result<(), (String,bool)> {
        // Only monthly reports contain the deferred tables. Keep every other
        // date on the original projection/packing path, with no streaming
        // wrapper or changed serializer in ordinary daily operation. Unusual
        // date spellings conservatively retain the original date parser.
        let date=world.daily.last_completed.as_deref().unwrap_or(&world.finance.opening.datum);
        if world.daily.releases.is_none() && date.get(8..10)==Some("15") && std::env::var_os("KM_P44_REFERENCE").is_none() {
            let timer=crate::day_profile::begin();
            let facts=facts::DailyFacts::new(world).map_err(|error|(error,false))?;
            crate::day_profile::end("facts_project",timer);
            let timer=crate::day_profile::begin();
            let result=(|| {
                let store=history.as_mut().ok_or("Historie fehlt.")?;
                store.enable_background();
                store.record_daily(&facts)
            })();
            crate::day_profile::end("sync_after",timer);
            // A failed takeover must retain the original complete facts for
            // sync/retry, including political rows. No frame is returned first.
            if let Err(error)=result { *pending=Some(facts.materialize()); return Err((error,true)); }
            *pending=None;
            return Ok(());
        }
        let timer=crate::day_profile::begin();
        *pending=Some(facts::project(world,false).map_err(|error|(error,false))?);
        crate::day_profile::end("facts_project",timer);
        let timer=crate::day_profile::begin();
        let result: Result<(),String>=(|| {
            let store=history.as_mut().ok_or("Historie fehlt.")?;
            store.enable_background();
            // record confirms completed work before inserting this date. A
            // separate poll here would serialize its confirmation with packing.
            store.record(pending.as_ref().unwrap())?;
            *pending=None;
            Ok(())
        })();
        crate::day_profile::end("sync_after",timer);
        result.map_err(|error|(error,true))
    }
    pub fn advance_hour(&mut self,id:&str,expected_step:u64,automatic:bool)->Result<WorldSummary,String>{
        self.finish_retired_world()?;
        self.sync()?;
        let day=self.world.world.as_ref().ok_or("Keine Welt.")?.daily.trading_days;
        let summary=self.world.advance_hour(id,expected_step,automatic)?;
        self.replace_analysis_epoch();
        if summary.trading_days!=day{
            if let Err((e,pause))=Self::record_day(self.world.world.as_ref().unwrap(),&mut self.history,&mut self.pending){if pause{self.world.world.as_mut().unwrap().daily.running=false;}return Err(e);}
            self.drain_political_buffers();
        }
        Ok(summary)
    }
    pub fn advance(&mut self, id: &str, day: u64, automatic: bool) -> Result<WorldSummary, String> {
        let summary=self.begin_day(id,day,automatic)?;
        if summary.trading_days != day {
            if let Err((e,pause)) = Self::record_day(self.world.world.as_ref().unwrap(),&mut self.history,&mut self.pending) {
                if pause { self.world.world.as_mut().unwrap().daily.running = false; }
                return Err(e);
            }
            self.drain_political_buffers();
        }
        Ok(summary)
    }
    pub(crate) fn advance_with_capture<T>(
        &mut self, id: &str, day: u64, automatic: bool,
        capture: impl FnOnce(&kocak_engine::world_start::GenesisWorld) -> T,
    ) -> Result<T, String> {
        let summary=self.begin_day(id,day,automatic)?;
        if summary.trading_days==day { return Ok(capture(self.world.world.as_ref().unwrap())); }
        let mut capture=Some(capture);
        let outcome={
            let world=self.world.world.as_ref().unwrap();
            let history=&mut self.history;
            let pending=&mut self.pending;
            std::thread::scope(|scope| {
                let worker=std::thread::Builder::new().name("day-data-takeover".into())
                    .spawn_scoped(scope,move || Self::record_day(world,history,pending));
                match worker {
                    Ok(worker)=>{
                        let values=capture.take().unwrap()(world);
                        let result=worker.join().unwrap_or_else(|panic|std::panic::resume_unwind(panic));
                        Some((result,values))
                    }
                    Err(_)=>None,
                }
            })
        };
        match outcome {
            Some((Ok(()),values))=>{ self.drain_political_buffers(); Ok(values) }
            Some((Err((error,pause)),_))=>{ if pause { self.world.world.as_mut().unwrap().daily.running=false; } Err(error) }
            None=>{
                if let Err((error,pause))=Self::record_day(self.world.world.as_ref().unwrap(),&mut self.history,&mut self.pending) {
                    if pause { self.world.world.as_mut().unwrap().daily.running=false; }
                    return Err(error);
                }
                self.drain_political_buffers();
                Ok(capture.take().unwrap()(self.world.world.as_ref().unwrap()))
            }
        }
    }
    pub fn investor_order(
        &mut self,
        id: &str,
        order: InvestorOrder,
    ) -> Result<WorldSummary, String> {
        self.sync()?;
        self.view_revision = self.view_revision.wrapping_add(1);
        self.world.investor_order(id, order)
    }
    pub fn save(&mut self, id: &str) -> Result<SaveInfo, String> {
        self.save_with_hook(id, |_| ())
    }
    pub fn save_with_hook(
        &mut self,
        id: &str,
        mut hook: impl FnMut(SavePhase),
    ) -> Result<SaveInfo, String> {
        self.finish_retired_world()?;
        self.world.investor_world(id)?;
        self.view_revision = self.view_revision.wrapping_add(1);
        self.sync()?;
        self.pending = Some(facts::project(self.world.world.as_ref().unwrap(), true)?);
        self.sync()?;
        // sync has already drained publication buffers. No mutation of the
        // borrowed world is allowed until this one preparation job is joined.
        let world=self.world.world.as_ref().unwrap();
        let store = self.history.as_mut().ok_or("Historie fehlt.")?;
        let (prepared,metadata)=save_work(||checkpoint::prepare(world),||{
            store.flush()?;
            store.validate_manifest(&store.manifest, id)?;
            let mut metadata=serde_json::to_value(&store.manifest).map_err(|e|e.to_string())?;
            let relative=store.root.strip_prefix(&self.root).map_err(|_|"Historie liegt außerhalb der Anwendung.")?.to_string_lossy().replace('\\',"/");
            if relative!="history"{metadata["directory"]=serde_json::Value::String(relative);}
            hook(SavePhase::HistoryReady);Ok(metadata)
        },true)?;
        let info=prepared.commit_with_history(&self.root.join("current-world.sqlite"),&metadata)?;
        hook(SavePhase::SaveCommitted);
        // Collection runs on the next flush/load, not as a fallible operation
        // after a successful save acknowledgement. At most the preceding root
        // remains protected until that next maintenance boundary.
        Ok(info)
    }
    pub fn load(&mut self) -> Result<WorldSummary, String> {
        let total=std::time::Instant::now();
        let measured=std::env::var_os("KM_CHECKPOINT_PROFILE").is_some();
        let emit=|name:&str,start:std::time::Instant| {if measured {eprintln!("{}",serde_json::json!({"load_stage":name,"ms":start.elapsed().as_secs_f64()*1000.}));}};
        let stage=std::time::Instant::now();
        self.finish_retired_world()?;
        emit("retired_world_wait",stage);
        let stage=std::time::Instant::now();
        let (candidate, metadata) =
            checkpoint::load_with_history(&self.root.join("current-world.sqlite"))?;
        emit("checkpoint",stage);
        let stage=std::time::Instant::now();
        if let Some(mut metadata) = metadata {
            let directory = crate::generation::history_directory(&self.root, &metadata)?;
            metadata
                .as_object_mut()
                .ok_or("Ungültige Historienbindung.")?
                .remove("directory");
            let manifest: Manifest = serde_json::from_value(metadata).map_err(|e| e.to_string())?;
            if manifest.latest.as_deref() != Some(&candidate.finance.opening.datum[..10]) {
                return Err("Spielstand und Historienende passen nicht zusammen.".into());
            }
            if self.history.as_ref().is_some_and(|h| h.root == directory) {
                self.history
                    .as_mut()
                    .unwrap()
                    .restore(manifest, &candidate.config.world_id)?;
            } else {
                let mut store = HistoryStore::open(
                    &directory,
                    &self.library,
                    &self.root.join("current-world.sqlite"),
                )?;
                store.restore(manifest, &candidate.config.world_id)?;
                self.history = Some(store);
            }
        } else {
            self.ensure_history()?;
            // P09 compatibility: only current facts exist; never fabricate a
            // past analytical timeline from missing external files.
            self.history.as_mut().unwrap().start(&candidate)?;
        }
        emit("history_takeover",stage);
        let stage=std::time::Instant::now();
        let detail=std::time::Instant::now();
        let summary = candidate.summary();
        emit("world_summary",detail);
        let detail=std::time::Instant::now();
        let previous = self.world.world.replace(candidate);
        emit("world_replace_and_old_drop",detail);
        let detail=std::time::Instant::now();
        self.replace_analysis_epoch();
        emit("analysis_epoch",detail);
        let detail=std::time::Instant::now();
        self.pending = None;
        emit("pending_release",detail);
        let detail=std::time::Instant::now();
        self.drain_political_buffers();
        emit("political_buffer_drain",detail);
        let detail=std::time::Instant::now();
        if let Some(previous) = previous { self.retired_world.retire(previous); }
        emit("retired_world_dispatch",detail);
        emit("world_takeover_and_summary",stage);
        emit("total",total);
        Ok(summary)
    }
    /// Join the single obsolete-world helper before another candidate or exit.
    /// Read-only current-view queries deliberately do not join it.
    pub fn finish_retired_world(&mut self) -> Result<(), String> {
        self.retired_world.finish()
    }
    pub fn history_series(
        &mut self,
        id: &str,
        request: &SeriesRequest,
    ) -> Result<Vec<SeriesPoint>, String> {
        self.history_series_many(id, std::slice::from_ref(request))?.pop().ok_or("Historienabfrage fehlt.".into())
    }
    pub(crate) fn history_series_many(&mut self, id: &str, requests: &[SeriesRequest]) -> Result<Vec<Vec<SeriesPoint>>, String> {
        let floor=crate::store::history_floor(&self.world.investor_world(id)?.finance.opening.datum)?;
        self.sync()?;
        self.history.as_ref().ok_or("Historie fehlt.")?.series_many_bounded(requests,Some(floor))
    }

    /// One bounded financial chart: archived V1 levels plus genuine recent OHLC.
    /// The same serial boundary used by orders prevents mixed-day read models.
    pub fn financial_chart(
        &mut self,
        id: &str,
        kind: &str,
        ticker: &str,
        range: usize,
    ) -> Result<kocak_engine::finance_chart::ChartView, String> {
        if kocak_engine::prehistory::fast_live_date(self.investor_world(id)?).is_some() {
            return self.prepare_financial(id, kind, ticker, range, None)?.execute();
        }
        if ![0, 22, 132, 264].contains(&range) {
            return Err("Unbekannter V1-Zeitraum.".into());
        }
        let w = self.world.investor_world(id)?;
        let recent = kocak_engine::finance_view::recent_history(w, kind, ticker)?;
        let (table, column, key, value) = match kind {
            "Forex" => ("forex_daily", "pair", ticker.to_string(), "rate"),
            "Bond" => ("bond_daily", "symbol", ticker.to_string(), "price"),
            "Stock" | "Commodity" | "Crypto" | "Fund" | "Index" | "Derivative" => {
                ("asset_daily", "ticker", format!("{kind}:{ticker}"), "price")
            }
            _ => return Err("Unbekannte Anlageklasse.".into()),
        };
        let request = SeriesRequest {
            table: table.into(),
            key_column: column.into(),
            key,
            value_column: value.into(),
            semantic_type: kocak_engine::history::SemanticType::Price,
            from_date: None,
            to_date: None,
            pixel_budget: Some(2000),
        };
        let older = self
            .history_series(id, &request)?
            .into_iter()
            .map(|p| kocak_engine::finance_chart::ChartPoint {
                date: p.date,
                value: p.value,
                open: p.open,
                high: p.high,
                low: p.low,
                close: p.close,
                ohlc: p.resolution != "raw",
            })
            .collect();
        let floor=crate::store::history_floor(&self.investor_world(id)?.finance.opening.datum)?.to_string();
        let points=kocak_engine::finance_chart::merge(older,recent).into_iter().filter(|p|p.date>=floor).collect();
        kocak_engine::finance_chart::chart(points,range)
    }
}

#[cfg(test)]
#[path="runtime_save_tests.rs"]
mod save_tests;
