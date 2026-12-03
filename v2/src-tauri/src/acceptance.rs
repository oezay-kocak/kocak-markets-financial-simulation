//! Opt-in, hidden end-to-end check using the real WebView/Tauri command path.
//! Excluded from ordinary product builds; no production save location is used.
use super::*;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{OnceLock, atomic::AtomicBool},
    time::{Duration, Instant},
};
struct Check {
    root: PathBuf,
    window: tauri::utils::config::WindowConfig,
    phase: String,
    started: Instant,
    ready_ms: AtomicU64,
    reported: AtomicBool,
}
static CHECK: OnceLock<Check> = OnceLock::new();
pub fn configure(args: &[String], context: &mut tauri::Context<tauri::Wry>) -> Result<(), String> {
    if args.get(1).map(String::as_str) != Some("--headless-acceptance") {
        return Ok(());
    }
    let root = PathBuf::from(args.get(2).ok_or("Prüfpfad fehlt.")?);
    let phase = args.get(3).ok_or("Prüfphase fehlt.")?;
    if !root.is_absolute() || !["open", "resume"].contains(&phase.as_str()) {
        return Err("Ungültiger Prüfauftrag.".into());
    }
    if phase == "open" && root.exists() {
        return Err("Neuer Prüfpfad erforderlich.".into());
    }
    if phase == "resume" && !root.join("session/current-world.sqlite").is_file() {
        return Err("Vorheriger Prüfspielstand fehlt.".into());
    }
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let mut isolated = context.config().app.windows.first().ok_or("Prüffenster fehlt.")?.clone();
    isolated.visible = false;
    isolated.data_directory = None;
    for window in &mut context.config_mut().app.windows {
        window.visible = false;
        window.create = false;
    }
    CHECK
        .set(Check {
            root,
            window: isolated,
            phase: phase.clone(),
            started: Instant::now(),
            ready_ms: AtomicU64::new(0),
            reported: AtomicBool::new(false),
        })
        .map_err(|_| "Prüfung bereits aktiv.")?;
    Ok(())
}
pub fn session_root() -> Option<PathBuf> {
    CHECK.get().map(|c| c.root.join("session"))
}
pub fn build_window(app: &tauri::AppHandle) -> tauri::Result<()> {
    if let Some(c) = CHECK.get() {
        // Config paths are relative to app data; the builder accepts our
        // absolute isolated profile inside the current storage budget.
        tauri::WebviewWindowBuilder::from_config(app, &c.window)?
            .data_directory(c.root.join("webview-profile"))
            .visible(false)
            .build()?;
    }
    Ok(())
}
pub fn page_load(
    webview: &tauri::Webview<tauri::Wry>,
    payload: &tauri::webview::PageLoadPayload<'_>,
) {
    let Some(c) = CHECK.get() else { return };
    if payload.event() != tauri::webview::PageLoadEvent::Finished {
        return;
    }
    let source = include_str!("../tests/demo_smoke.js");
    let script = format!(
        "window.__P18_PHASE__={};\n{}",
        serde_json::to_string(&c.phase).unwrap(),
        source
    );
    if let Err(error) = webview.eval(script) {
        let _ = finish(
            webview.app_handle(),
            json!({"passed":false,"error":error.to_string()}),
        );
    }
}
pub fn watchdog(app: tauri::AppHandle) {
    if CHECK.get().is_none() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..180 {
            std::thread::sleep(Duration::from_secs(1));
            if CHECK.get().unwrap().reported.load(Ordering::SeqCst) {
                return;
            }
        }
        let _ = finish(
            &app,
            json!({"passed":false,"error":"Native IPC acceptance timeout"}),
        );
    });
}
fn finish(app: &tauri::AppHandle, mut result: Value) -> Result<Value, String> {
    let c = CHECK.get().ok_or("Keine Abnahme aktiv.")?;
    if c.reported.swap(true, Ordering::SeqCst) {
        return Ok(json!({"ignored":true}));
    }
    let visible = app
        .get_webview_window("main")
        .map(|w| w.is_visible())
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or(false);
    result["native_window_visible"] = json!(visible);
    result["phase"] = json!(c.phase);
    result["process_ready_ms"] = json!(c.ready_ms.load(Ordering::SeqCst));
    result["total_seconds"] = json!(c.started.elapsed().as_secs_f64());
    if visible {
        result["passed"] = json!(false);
        result["error"] = json!("Test window must remain hidden");
    }
    if let Some(jobs) = app.try_state::<generation_job::Shared>() {
        let _ = generation_job::shutdown(&jobs);
    }
    if let Some(s) = app.try_state::<Mutex<WorldSession>>() {
        if let Ok(mut s) = s.lock() {
            stop_session(&mut s);
        }
    }
    std::fs::write(
        c.root.join(format!("{}-report.json", c.phase)),
        serde_json::to_vec_pretty(&result).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    app.exit(if result["passed"] == true { 0 } else { 1 });
    Ok(json!({"recorded":true}))
}
#[tauri::command]
fn acceptance_report(app: tauri::AppHandle, result: Value) -> Result<Value, String> {
    if result["event"] == "ready" {
        let c = CHECK.get().ok_or("Keine Abnahme aktiv.")?;
        c.ready_ms
            .store(c.started.elapsed().as_millis() as u64, Ordering::SeqCst);
        return Ok(json!({"phase":c.phase}));
    }
    finish(&app, result)
}
pub fn handler(invoke: tauri::ipc::Invoke<tauri::Wry>) -> bool {
    let handler:fn(tauri::ipc::Invoke<tauri::Wry>)->bool=tauri::generate_handler![acceptance_report];
    handler(invoke)
}
