//! V1's isolated Established generator, with no visible child process.
use kocak_engine::world_config::WorldGenerationConfig;
use kocak_history::{
    generation::{Progress, Request},
    runtime::ApplicationSession,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};
#[derive(Clone, Serialize)]
pub struct Snapshot {
    pub job_id: String,
    pub status: String,
    pub progress: Option<Progress>,
    pub error: Option<String>,
    pub world: Option<Value>,
}
struct Job {
    snapshot: Snapshot,
    child: Arc<Mutex<Child>>,
    root: PathBuf,
    bundle: PathBuf,
    world_id: String,
    expected: Option<(String, u64)>,
    expected_player: Option<Value>,
}
#[derive(Default)]
pub struct Control {
    job: Option<Job>,
    closing: bool,
}
pub type Shared = Arc<Mutex<Control>>;
pub fn begin(
    config: WorldGenerationConfig,
    control: &Shared,
    session: &ApplicationSession,
) -> Result<Snapshot, String> {
    kocak_history::generation::validate_config(&config)?;
    let mut guard = control
        .lock()
        .map_err(|_| "Die Generierung ist momentan nicht verfügbar.")?;
    if guard.closing {
        return Err("Die Anwendung wird beendet.".into());
    }
    if guard
        .job
        .as_ref()
        .is_some_and(|j| ["running", "ready"].contains(&j.snapshot.status.as_str()))
    {
        return Err("Es wird bereits eine Welt erstellt.".into());
    }
    let previous = session.summary();
    if previous.as_ref().is_some_and(|s| s.running) {
        return Err("Bitte die laufende Welt zuerst pausieren.".into());
    }
    let (root, library) = session.generation_paths();
    let parent = root.join("generations");
    fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
    kocak_history::generation::history_directory(
        &root,
        &serde_json::json!({"directory":"generations"}),
    )?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let job_id = format!("generation-{}-{stamp}", std::process::id());
    let job_root = parent.join(&job_id);
    fs::create_dir(&job_root).map_err(|e| e.to_string())?;
    let bundle = job_root.join("bundle");
    let request_file = job_root.join("request.json");
    let request = Request {
        bundle: bundle.clone(),
        library,
        config: config.clone(),
        burn_in_days: kocak_history::generation::DEFAULT_BURN_IN_DAYS,
    };
    fs::write(
        &request_file,
        serde_json::to_vec(&request).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    cmd.arg("--generate-world")
        .arg(&request_file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or("Generierungsfortschritt fehlt.")?;
    let stderr = child.stderr.take();
    let child = Arc::new(Mutex::new(child));
    let snapshot = Snapshot {
        job_id: job_id.clone(),
        status: "running".into(),
        progress: None,
        error: None,
        world: None,
    };
    guard.job = Some(Job {
        snapshot: snapshot.clone(),
        child: child.clone(),
        root: job_root,
        bundle,
        world_id: config.world_id,
        expected: previous.map(|s| (s.world_id, s.trading_days)),
        expected_player: session
            .world
            .world
            .as_ref()
            .map(|w| serde_json::to_value(&w.finance.opening.player).unwrap()),
    });
    drop(guard);
    let shared = control.clone();
    std::thread::spawn(move || {
        let error_reader = std::thread::spawn(move || {
            use std::io::Read;
            let mut text = String::new();
            if let Some(stream) = stderr {
                let _ = stream.take(65536).read_to_string(&mut text);
            }
            text
        });
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Ok(mut guard) = shared.lock() else { return };
            let Some(job) = guard.job.as_mut().filter(|j| j.snapshot.job_id == job_id) else {
                continue;
            };
            if job.snapshot.status == "cancelled" {
                continue;
            }
            if let Ok(p) = serde_json::from_str::<Progress>(&line) {
                job.snapshot.progress = Some(p);
            } else if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if let Some(error) = v["error"].as_str() {
                    job.snapshot.error = Some(error.into());
                }
            }
        }
        let status = child.lock().ok().and_then(|mut c| c.wait().ok());
        let stderr = error_reader.join().unwrap_or_default();
        if let Ok(mut guard) = shared.lock() {
            if let Some(job) = guard.job.as_mut().filter(|j| j.snapshot.job_id == job_id) {
                if job.snapshot.status != "cancelled" {
                    if status.is_some_and(|s| s.success()) {
                        job.snapshot.status = "ready".into();
                    } else {
                        job.snapshot.status = "failed".into();
                        if job.snapshot.error.is_none() {
                            job.snapshot.error = Some(if stderr.is_empty() {
                                "Die Weltgenerierung wurde unerwartet beendet.".into()
                            } else {
                                stderr
                            });
                        }
                    }
                }
            }
        }
    });
    Ok(snapshot)
}
pub fn status(
    job_id: &str,
    control: &Shared,
    session: &mut ApplicationSession,
) -> Result<Snapshot, String> {
    let mut guard = control
        .lock()
        .map_err(|_| "Die Generierung ist momentan nicht verfügbar.")?;
    let job = guard
        .job
        .as_mut()
        .filter(|j| j.snapshot.job_id == job_id)
        .ok_or("Diese Generierung ist nicht mehr aktiv.")?;
    if job.snapshot.status == "ready" {
        let current = session.summary().map(|s| (s.world_id, s.trading_days));
        let player = session
            .world
            .world
            .as_ref()
            .map(|w| serde_json::to_value(&w.finance.opening.player).unwrap());
        let result = if current != job.expected
            || player != job.expected_player
            || session.summary().is_some_and(|s| s.running)
        {
            Err("Die aktive Welt wurde während der Generierung geändert.".into())
        } else {
            session.adopt_generated(&job.bundle, &job.world_id)
        };
        match result {
            Ok(summary) => {
                job.snapshot.status = "completed".into();
                job.snapshot.world =
                    Some(serde_json::to_value(summary).map_err(|e| e.to_string())?);
            }
            Err(error) => {
                job.snapshot.status = "failed".into();
                job.snapshot.error = Some(error);
            }
        }
    }
    Ok(job.snapshot.clone())
}
pub fn cancel(job_id: &str, control: &Shared) -> Result<Snapshot, String> {
    let (child, root, snapshot) = {
        let mut guard = control
            .lock()
            .map_err(|_| "Die Generierung ist momentan nicht verfügbar.")?;
        let job = guard
            .job
            .as_mut()
            .filter(|j| j.snapshot.job_id == job_id)
            .ok_or("Diese Generierung ist nicht mehr aktiv.")?;
        if job.snapshot.status == "completed" {
            return Ok(job.snapshot.clone());
        }
        job.snapshot.status = "cancelled".into();
        (job.child.clone(), job.root.clone(), job.snapshot.clone())
    };
    {
        let mut child = child
            .lock()
            .map_err(|_| "Der Generierungsprozess ist nicht verfügbar.")?;
        if child.try_wait().map_err(|e| e.to_string())?.is_none() {
            child.kill().map_err(|e| e.to_string())?;
        }
        child.wait().map_err(|e| e.to_string())?;
    }
    // Only this newly-created, explicitly cancelled job. Never saved worlds or
    // arbitrary paths, and never a computed deletion outside its verified parent.
    let target = root.canonicalize().map_err(|e| e.to_string())?;
    let parent = root
        .parent()
        .ok_or("Ungültiges Generierungsverzeichnis.")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if target.parent() != Some(parent.as_path())
        || target.file_name().and_then(|s| s.to_str()) != Some(job_id)
        || parent.file_name().and_then(|s| s.to_str()) != Some("generations")
    {
        return Err("Das Abbruchverzeichnis ist nicht eindeutig zugeordnet.".into());
    }
    fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
    Ok(snapshot)
}
/// Stop this window's worker on close. Preserve incomplete evidence; never save
/// or replace the user's manual world as a side effect of closing the window.
pub fn shutdown(control: &Shared) -> Result<(), String> {
    let child = {
        let mut guard = control.lock().map_err(|_| "Generierung nicht verfügbar.")?;
        guard.closing = true;
        guard.job.as_mut().map(|j| {
            if j.snapshot.status != "completed" {
                j.snapshot.status = "cancelled".into();
            }
            j.child.clone()
        })
    };
    if let Some(child) = child {
        let mut child = child
            .lock()
            .map_err(|_| "Generierungsprozess nicht verfügbar.")?;
        if child.try_wait().map_err(|e| e.to_string())?.is_none() {
            child.kill().map_err(|e| e.to_string())?;
        }
        child.wait().map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub fn worker(request_file: &str) -> i32 {
    use std::io::Write;
    let run = || -> Result<(), String> {
        let bytes = fs::read(request_file).map_err(|e| e.to_string())?;
        if bytes.len() > 65536 {
            return Err("Ungültige Generierungsanfrage.".into());
        }
        let request: Request = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        kocak_history::generation::generate(&request, |p| {
            println!("{}", serde_json::to_string(&p).map_err(|e| e.to_string())?);
            std::io::stdout().flush().map_err(|e| e.to_string())
        })?;
        Ok(())
    };
    match run() {
        Ok(()) => 0,
        Err(error) => {
            println!("{}", serde_json::json!({"stage":"failed","error":error}));
            1
        }
    }
}
#[cfg(debug_assertions)]
pub fn check_control(request_file: &str, cancelled: bool) -> i32 {
    let run = || -> Result<Value, String> {
        let request: Request =
            serde_json::from_slice(&fs::read(request_file).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if request.bundle.exists() {
            return Err("Der Prüfpfad muss neu sein.".into());
        }
        let mut app = ApplicationSession::new(request.bundle.clone(), request.library.clone());
        let old_config = WorldGenerationConfig {
            world_id: "p16-previous-world".into(),
            mode: kocak_engine::world_config::WorldMode::Heterogeneous,
            ..Default::default()
        };
        app.start(old_config)?;
        let old = app.summary().unwrap();
        app.save(&old.world_id)?;
        let save_path = request.bundle.join("current-world.sqlite");
        let previous = fs::read(&save_path).map_err(|e| e.to_string())?;
        let jobs = Arc::new(Mutex::new(Control::default()));
        let first = begin(request.config.clone(), &jobs, &app)?;
        let mut checkpoints = vec![];
        let started = std::time::Instant::now();
        let mut last_done = None;
        loop {
            if started.elapsed().as_secs() > 1800 {
                let _ = cancel(&first.job_id, &jobs);
                return Err("Zeitgrenze der Generierungsprüfung.".into());
            }
            let current = {
                let guard = jobs.lock().unwrap();
                guard.job.as_ref().unwrap().snapshot.clone()
            };
            if let Some(p) = &current.progress {
                let marker = (p.stage.clone(), p.completed);
                if last_done.as_ref() != Some(&marker) {
                    if p.stage != "coarse_history" || p.completed % 30 == 0 {
                        println!("{}", serde_json::json!({"progress":p}));
                    }
                    checkpoints.push(serde_json::to_value(p).unwrap());
                    last_done = Some(marker);
                }
            }
            if cancelled
                && current
                    .progress
                    .as_ref()
                    .is_some_and(|p| p.stage == "coarse_history")
            {
                let root = jobs.lock().unwrap().job.as_ref().unwrap().root.clone();
                let stopped = cancel(&first.job_id, &jobs)?;
                if stopped.status != "cancelled"
                    || root.exists()
                    || app.summary().unwrap().world_id != old.world_id
                    || fs::read(&save_path).map_err(|e| e.to_string())? != previous
                {
                    return Err("Abbruch hat die bestehende Welt verändert.".into());
                }
                return Ok(
                    serde_json::json!({"passed":true,"cancelled":true,"previous_save_unchanged":true,"job_directory_removed":true,"progress":checkpoints}),
                );
            }
            let current = status(&first.job_id, &jobs, &mut app)?;
            if current.status == "failed" {
                return Err(current
                    .error
                    .unwrap_or("Generierung fehlgeschlagen.".into()));
            }
            if current.status == "completed" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        if cancelled {
            return Err("Die Abbruchstelle wurde nicht erreicht.".into());
        }
        if fs::read(&save_path).map_err(|e| e.to_string())? != previous {
            return Err("Die Generierung hat den manuellen Spielstand ersetzt.".into());
        }
        let summary = app.summary().unwrap();
        if summary.mode != kocak_engine::world_config::WorldMode::Established
            || summary.running
            || summary.player_cash_gd != 25000.0
        {
            return Err("Ungültiger Established-Eintritt.".into());
        }
        let w = app.investor_world(&summary.world_id)?;
        if !w.finance.opening.player.depot.0.is_empty()
            || !w.finance.opening.player.perpetuals.0.is_empty()
            || !w.finance.opening.player.anleihen.is_empty()
        {
            return Err("Anlegerbücher wurden nicht zurückgesetzt.".into());
        }
        let ticker = w.finance.market.companies[0].ticker.clone();
        let r = kocak_history::series::SeriesRequest {
            table: "asset_daily".into(),
            key_column: "ticker".into(),
            key: format!("Stock:{ticker}"),
            value_column: "price".into(),
            semantic_type: kocak_engine::history::SemanticType::Price,
            from_date: None,
            to_date: None,
            pixel_budget: Some(1200),
        };
        let history = app.history_series(&summary.world_id, &r)?;
        if history.len() < 100 || history.len() > 1200 || !history[0].date.starts_with("1990") {
            return Err("Die tiefe Vorgeschichte ist nicht vollständig abfragbar.".into());
        }
        let candidate = app
            .investor_world(&summary.world_id)?
            .finance
            .market
            .companies
            .iter()
            .find(|c| {
                kocak_engine::investor_trading::preview(
                    app.investor_world(&summary.world_id).unwrap(),
                    &c.ticker,
                    "BUY",
                    1.0,
                    1,
                )
                .validation
                .is_valid
            })
            .map(|c| c.ticker.clone())
            .ok_or("Kein ausführbarer Prüfkauf.")?;
        let order = serde_json::from_value(
            serde_json::json!({"action":"spot","ticker":candidate,"side":"BUY","quantity":1.0}),
        )
        .map_err(|e| e.to_string())?;
        app.investor_order(&summary.world_id, order)?;
        for _ in 0..16 {
            let day = app.summary().unwrap().trading_days;
            app.advance(&summary.world_id, day, false)?;
        }
        app.save(&summary.world_id)?;
        let saved = app.summary().unwrap();
        let metadata = kocak_engine::checkpoint::read_history_metadata(&save_path)?
            .ok_or("Historienbindung fehlt.")?;
        if !metadata["directory"]
            .as_str()
            .is_some_and(|s| s.starts_with("generations/"))
        {
            return Err("Die erzeugte Historie ist nicht gespeichert angebunden.".into());
        }
        let day = saved.trading_days;
        app.advance(&summary.world_id, day, false)?;
        let expected = economic_probe(app.investor_world(&summary.world_id)?);
        drop(app);
        let mut app = ApplicationSession::new(request.bundle.clone(), request.library.clone());
        let loaded = app.load()?;
        if loaded.world_id != summary.world_id
            || loaded.trading_days != saved.trading_days
            || loaded.running
        {
            return Err("Wiederanlauf hat den falschen Weltstand geladen.".into());
        }
        app.advance(&loaded.world_id, loaded.trading_days, false)?;
        let actual = economic_probe(app.investor_world(&loaded.world_id)?);
        compare_probe(&actual, &expected, "world")?;
        for path in ["../outside", "C:/outside", "/outside", ""] {
            if kocak_history::generation::history_directory(
                &request.bundle,
                &serde_json::json!({"directory":path}),
            )
            .is_ok()
            {
                return Err("Ein fremder Historienpfad wurde akzeptiert.".into());
            }
        }
        let fresh = app.summary().unwrap();
        let investor = kocak_engine::investor_view::snapshot(app.investor_world(&loaded.world_id)?);
        Ok(
            serde_json::json!({"passed":true,"cancelled":false,"previous_save_unchanged_before_manual_save":true,"deep_history_points":history.len(),"history_start":history[0].date,"history_end":history.last().unwrap().date,"world":summary,"continued_world":fresh,"investor":investor,"progress":checkpoints,"save_resume_continuation_equal":true,"path_boundaries_checked":true}),
        )
    };
    match run() {
        Ok(result) => {
            println!("{}", serde_json::json!({"result":result}));
            0
        }
        Err(error) => {
            println!("{}", serde_json::json!({"error":error}));
            1
        }
    }
}
#[cfg(debug_assertions)]
fn economic_probe(w: &kocak_engine::world_start::GenesisWorld) -> Value {
    let f = &w.finance;
    let history = |h: &[kocak_engine::daily_types::PricePoint]| serde_json::json!({"length":h.len(),"last":h.last()});
    serde_json::json!({"config":w.config,"date":f.opening.datum,"days":w.daily.trading_days,"rng":w.rng,"generation":w.generation,"investor":kocak_engine::investor_view::snapshot(w),"companies":f.market.companies.iter().map(|r|serde_json::json!([r.ticker,r.asset.kurs,r.asset.cash_reserves,r.asset.debt,r.asset.revenue,r.asset.free_cash_flow,r.asset.fcf_margin,r.asset.coarse,r.asset.production.production_capacity,r.asset.operating_health,r.asset.credit_rating_pressure,r.asset.rating,history(&r.asset.historie)])).collect::<Vec<_>>(),"countries":f.opening.countries.iter().map(|c|serde_json::json!([c.country,c.values.bip_abs,c.values.bevoelkerung,c.values.zins,c.values.inflation,c.values.arbeitslosigkeit,c.values.activity.as_ref().unwrap().workforce,c.values.activity.as_ref().unwrap().politics])).collect::<Vec<_>>(),"funds":f.funds.iter().map(|r|serde_json::json!([r.ticker,r.asset.kurs,r.asset.aum,history(&r.asset.historie)])).collect::<Vec<_>>(),"indices":f.market.indices.iter().map(|r|serde_json::json!([r.ticker,r.asset.kurs,r.asset.market_cap])).collect::<Vec<_>>(),"crypto":f.market.cryptos.iter().map(|r|serde_json::json!([r.ticker,r.asset.kurs,r.asset.circulating_supply])).collect::<Vec<_>>(),"derivatives":w.derivatives.iter().map(|r|serde_json::json!([r.ticker,r.asset.kurs,r.asset.terms,history(&r.asset.historie)])).collect::<Vec<_>>()})
}
#[cfg(debug_assertions)]
fn compare_probe(a: &Value, b: &Value, path: &str) -> Result<(), String> {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            let a = a.as_f64().unwrap();
            let b = b.as_f64().unwrap();
            if (a - b).abs() > 1e-12_f64.max(b.abs() * 1e-12) {
                return Err(format!("Wiederanlauf {path}: {a} != {b}"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            if a.len() != b.len() {
                return Err(format!("Wiederanlauf-Felder {path}"));
            }
            for (k, b) in b {
                compare_probe(
                    a.get(k)
                        .ok_or_else(|| format!("Wiederanlauf fehlt {path}.{k}"))?,
                    b,
                    &format!("{path}.{k}"),
                )?;
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Err(format!("Wiederanlauf-Länge {path}"));
            }
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                compare_probe(a, b, &format!("{path}[{i}]"))?;
            }
        }
        _ => {
            if a != b {
                return Err(format!("Wiederanlauf-Wert {path}: {a} != {b}"));
            }
        }
    }
    Ok(())
}
