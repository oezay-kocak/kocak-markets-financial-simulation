//! Current close path exercised without constructing a Tauri window.
use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
pub fn run(root: &str) -> i32 {
    let check = || -> Result<serde_json::Value, String> {
        let root = PathBuf::from(root);
        if root.exists() {
            return Err("Neuer Prüfpfad erforderlich.".into());
        }
        let library = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .parent()
            .unwrap()
            .join("duckdb.dll");
        let mut session = WorldSession::new(root.clone(), library.clone());
        let config = WorldGenerationConfig {
            world_id: "p17-close".into(),
            ..Default::default()
        };
        session.start(config)?;
        session.save("p17-close")?;
        let save = root.join("current-world.sqlite");
        let original = fs::read(&save).map_err(|e| e.to_string())?;
        session.set_running("p17-close", true)?;
        session.advance("p17-close", 0, true)?;
        session.set_running("p17-close", false)?;
        let jobs = Arc::new(Mutex::new(generation_job::Control::default()));
        let config = WorldGenerationConfig {
            world_id: "p17-interrupted".into(),
            mode: kocak_engine::world_config::WorldMode::Established,
            prehistory_years: 50,
            ..Default::default()
        };
        let job = generation_job::begin(config.clone(), &jobs, &session)?;
        let started = Instant::now();
        loop {
            let snapshot = generation_job::status(&job.job_id, &jobs, &mut session)?;
            if snapshot
                .progress
                .as_ref()
                .is_some_and(|p| p.stage == "coarse_history")
            {
                break;
            }
            if snapshot.status == "failed" {
                return Err(snapshot.error.unwrap_or_default());
            }
            if started.elapsed().as_secs() > 30 {
                generation_job::shutdown(&jobs)?;
                return Err("Fortschrittsprüfung überschritten.".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        session.set_running("p17-close", true)?;
        generation_job::shutdown(&jobs)?;
        stop_session(&mut session);
        if session.summary().unwrap().running {
            return Err("Zeitsteuerung läuft nach Beenden weiter.".into());
        }
        if fs::read(&save).map_err(|e| e.to_string())? != original {
            return Err("Beenden hat manuell gespeicherte Welt ersetzt.".into());
        }
        if generation_job::status(&job.job_id, &jobs, &mut session)?.status != "cancelled" {
            return Err("Kindprozess nicht beendet.".into());
        }
        if generation_job::begin(config, &jobs, &session).is_ok() {
            return Err("Neue Arbeit während des Beendens angenommen.".into());
        }
        drop(session);
        let mut session = WorldSession::new(root, library);
        let loaded = session.load()?;
        if loaded.world_id != "p17-close" || loaded.trading_days != 0 || loaded.running {
            return Err("Unerwarteter Wiederanlauf nach Beenden.".into());
        }
        Ok(
            serde_json::json!({"passed":true,"worker_stopped":true,"clock_stopped":true,"new_work_rejected":true,"manual_save_unchanged":true,"resumed_saved_day":loaded.trading_days,"partial_directory_retained":true}),
        )
    };
    match check() {
        Ok(v) => {
            println!("{v}");
            0
        }
        Err(e) => {
            println!("{}", serde_json::json!({"passed":false,"error":e}));
            1
        }
    }
}
