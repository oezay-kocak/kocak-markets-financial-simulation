//! Two expensive readers, separate from the serial simulation boundary.
use super::*;
use std::sync::Arc;
use tauri::async_runtime::{Mutex as AsyncMutex, Receiver, Sender, channel};
#[derive(Clone)]
pub struct Slots(Arc<Inner>);
struct Inner {
    sender: Sender<()>,
    receiver: AsyncMutex<Receiver<()>>,
    display_sender: Sender<()>,
    display_receiver: AsyncMutex<Receiver<()>>,
}
impl Default for Slots {
    fn default() -> Self {
        let (sender, receiver) = channel(1);
        sender.try_send(()).unwrap();
        let (display_sender, display_receiver) = channel(1);
        display_sender.try_send(()).unwrap();
        Self(Arc::new(Inner {
            sender,
            receiver: AsyncMutex::new(receiver),
            display_sender,
            display_receiver: AsyncMutex::new(display_receiver),
        }))
    }
}
pub(crate) struct Permit(Sender<()>);
impl Drop for Permit {
    fn drop(&mut self) {
        let _ = self.0.try_send(());
    }
}
impl Slots {
    pub(crate) async fn acquire_display(&self) -> Result<Permit, String> {
        self.0
            .display_receiver
            .lock()
            .await
            .recv()
            .await
            .ok_or("Anzeigeverarbeitung beendet.")?;
        Ok(Permit(self.0.display_sender.clone()))
    }
    async fn acquire(&self) -> Result<Permit, String> {
        self.0
            .receiver
            .lock()
            .await
            .recv()
            .await
            .ok_or("Analyseverarbeitung beendet.")?;
        Ok(Permit(self.0.sender.clone()))
    }
}
pub async fn advance_display(app:tauri::AppHandle,id:String,day:u64,automatic:bool,requests:Vec<kocak_history::display::ViewRequest>,expected_step:Option<u64>)->Result<kocak_history::display::DayFrame,String>{advance_step_display(app,id,day,automatic,requests,false,expected_step).await}
pub async fn advance_step_display(
    app: tauri::AppHandle,
    id: String,
    day: u64,
    automatic: bool,
    requests: Vec<kocak_history::display::ViewRequest>,
    hourly:bool,
    expected_step:Option<u64>,
) -> Result<kocak_history::display::DayFrame, String> {
    kocak_history::display::validate_requests(&id, &requests)?;
    // A reserved lane keeps ordinary long analysis off the day response path.
    // Wait before capture: queued work holds no world lock, facts or file pins.
    let slots = app.state::<Slots>().inner().clone();
    let permit = slots.acquire_display().await?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let prepared = {
            let state = app.state::<Mutex<WorldSession>>();
            let mut s = state
                .lock()
                .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
            if let Some(step)=expected_step{if kocak_engine::world_clock::step_id(s.investor_world(&id)?)!=step{return Err("Der Zeitschritt gehört zu einem veralteten Stundenstand.".into());}}
            if hourly{s.advance_hour_display(&id,day,automatic,requests)?}else{s.advance_display(&id, day, automatic, requests)?}
        };
        prepared.execute()
    })
    .await
    .map_err(|e| format!("Tagesanzeige: {e}"))?
}
pub async fn run<P: Send + 'static, T: Send + 'static>(
    app: tauri::AppHandle,
    capture: impl FnOnce(&mut WorldSession) -> Result<P, String> + Send + 'static,
    execute: impl FnOnce(P) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let epoch = {
        let state = app.state::<Mutex<WorldSession>>();
        let s = state
            .lock()
            .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
        s.analysis_epoch()
    };
    let slots = app.state::<Slots>().inner().clone();
    // Wait without a world lock, snapshot, DuckDB connection or blocking thread.
    let permit = slots.acquire().await?;
    epoch.check()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let state = app.state::<Mutex<WorldSession>>();
        kocak_history::analysis::execute_shared(state.inner(), &epoch, capture, execute)
    })
    .await
    .map_err(|e| format!("Analyseverarbeitung: {e}"))?
}
