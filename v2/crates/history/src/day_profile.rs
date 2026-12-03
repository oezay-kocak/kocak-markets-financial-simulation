//! Opt-in stage timings for the headless daily-path measurement.
use std::{sync::OnceLock, time::Instant};
pub(crate) fn begin() -> Option<Instant> {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    ENABLED.get_or_init(|| std::env::var_os("KM_DAY_PROFILE").is_some()).then(Instant::now)
}
pub(crate) fn end(stage: &str, start: Option<Instant>) {
    if let Some(start) = start {
        eprintln!("{}", serde_json::json!({"daily_stage":stage,"ms":start.elapsed().as_secs_f64()*1000.}));
    }
}
