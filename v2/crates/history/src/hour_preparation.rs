//! One private speculative hour. No future world or facts enter public state before commit.
use crate::{
    analysis::AnalysisEpoch,
    display::{self, DayFrame, ViewRequest},
    facts,
    runtime::ApplicationSession,
    store::PackedFacts,
};
use kocak_engine::{world_clock, world_start::GenesisWorld};
use std::{sync::Arc, time::Instant};

pub struct HourSeed {
    world: GenesisWorld,
    revision: u64,
    epoch: Arc<AnalysisEpoch>,
    step: u64,
    requests: Vec<ViewRequest>,
}
pub struct RetiredHour {
    _world: GenesisWorld,
    _facts: Option<PackedFacts>,
}
pub struct PreparedHour {
    world: GenesisWorld,
    revision: u64,
    epoch: Arc<AnalysisEpoch>,
    step: u64,
    draft: display::DisplayDraft,
    packed: Option<PackedFacts>,
    frame: Option<DayFrame>,
    pub compute_ms: f64,
}
impl HourSeed {
    pub fn compute(mut self) -> Result<PreparedHour, String> {
        let timer = Instant::now();
        let day = self.world.daily.trading_days;
        if self.world.finance.opening.status.active {
            self.world.finance.opening.status.spiel_pausiert = false;
        }
        world_clock::hour(&mut self.world)?;
        let packed = if self.world.daily.trading_days != day {
            Some(PackedFacts::new(facts::project(&self.world, false)?)?)
        } else {
            None
        };
        let draft = display::capture_ready(&self.world, self.requests);
        Ok(PreparedHour {
            world: self.world,
            revision: self.revision,
            epoch: self.epoch,
            step: self.step,
            draft,
            packed,
            frame: None,
            compute_ms: timer.elapsed().as_secs_f64() * 1000.,
        })
    }
}
impl PreparedHour {
    fn matches(&self, s: &ApplicationSession) -> bool {
        Arc::ptr_eq(&self.epoch, &s.analysis_epoch)
            && self.revision == s.view_revision
            && s.summary().is_some_and(|w| {
                w.world_id == self.world.config.world_id && w.step == self.step && w.running
            })
    }
}
impl ApplicationSession {
    pub fn capture_hour(
        &mut self,
        id: &str,
        step: u64,
        requests: Vec<ViewRequest>,
    ) -> Result<HourSeed, String> {
        self.finish_retired_world()?;
        display::validate_requests(id, &requests)?;
        self.sync()?;
        let w = self.investor_world(id)?;
        if !w.daily.running || world_clock::step_id(w) != step || w.daily.clock.is_none() {
            return Err("Stundenstand inzwischen geändert.".into());
        }
        Ok(HourSeed {
            world: w.clone(),
            revision: self.view_revision,
            epoch: self.analysis_epoch.clone(),
            step,
            requests,
        })
    }
    pub fn poll_hour_history(&mut self, p: &PreparedHour) -> Result<bool, String> {
        if !p.matches(self) {
            return Err("Vorbereitete Stunde inzwischen ungültig.".into());
        }
        self.sync()?;
        self.history
            .as_mut()
            .ok_or("Historie fehlt.")?
            .prepare_hour_headroom(p.packed.as_ref())
    }
    pub fn prepare_hour_display(
        &mut self,
        p: &mut PreparedHour,
    ) -> Result<crate::display::PreparedDisplay, String> {
        if !p.matches(self) {
            return Err("Vorbereitete Stunde inzwischen ungültig.".into());
        }
        // Temporary substitution is protected by the session mutex. This path never
        // syncs/writes history; restore the public world before propagating any error.
        std::mem::swap(self.world.world.as_mut().unwrap(), &mut p.world);
        let id = self.world.world.as_ref().unwrap().config.world_id.clone();
        let draft = std::mem::take(&mut p.draft);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.finish_display(&id, draft)
        }));
        std::mem::swap(self.world.world.as_mut().unwrap(), &mut p.world);
        match result {
            Ok(value) => value,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
    pub fn finish_hour_frame(p: &mut PreparedHour, frame: DayFrame) {
        p.frame = Some(frame);
    }
    pub fn commit_hour(&mut self, p: PreparedHour) -> Result<DayFrame, String> {
        let (frame, retired) = self.commit_hour_with_retired(p)?;
        drop(retired);
        Ok(frame)
    }
    pub fn commit_hour_with_retired(
        &mut self,
        mut p: PreparedHour,
    ) -> Result<(DayFrame, RetiredHour), String> {
        if !p.matches(self) {
            return Err("Vorbereitete Stunde inzwischen ungültig.".into());
        }
        if let Err(e)=kocak_engine::stable_markets::validate(&p.world){
            self.world.world.as_mut().unwrap().daily.running=false;return Err(e);
        }
        self.sync()?;
        let mut frame = p
            .frame
            .take()
            .ok_or("Stundenanzeige noch nicht vorbereitet.")?;
        let retired_world = self.world.world.replace(p.world).unwrap();
        self.replace_analysis_epoch();
        if let Some(packed) = p.packed.as_ref() {
            // Preserve the original failure/retry/manual-save boundary. The new
            // hour is never returned as a successful frame before journal takeover.
            let result = self
                .history
                .as_mut()
                .ok_or("Historie fehlt.")?
                .record_packed(&packed);
            if let Err(e) = result {
                self.pending = Some(p.packed.take().unwrap().facts);
                self.world.world.as_mut().unwrap().daily.running = false;
                return Err(e);
            }
            self.pending = None;
            self.drain_political_buffers();
        }
        frame.revision = self.view_revision.to_string();
        frame.world = self.summary().unwrap();
        Ok((
            frame,
            RetiredHour {
                _world: retired_world,
                _facts: p.packed,
            },
        ))
    }
}
