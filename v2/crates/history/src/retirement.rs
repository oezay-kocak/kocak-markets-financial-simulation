//! One owned obsolete value, no queue. Never owns a session, file or reader.
use std::{io, thread::{self, JoinHandle}, time::Instant};

#[derive(Default)]
pub(crate) struct Retirement { worker: Option<JoinHandle<()>> }
impl Retirement {
    pub(crate) fn finish(&mut self) -> Result<(), String> {
        if let Some(worker) = self.worker.take() {
            let start = Instant::now();
            let result = worker.join().map_err(|_| "Freigabe der ersetzten Welt fehlgeschlagen.".to_owned());
            if std::env::var_os("KM_CHECKPOINT_PROFILE").is_some() {
                eprintln!("{}",serde_json::json!({"world_retirement":"join","ms":start.elapsed().as_secs_f64()*1000.}));
            }
            result?;
        }
        Ok(())
    }
    pub(crate) fn retire<T: Send + 'static>(&mut self, value: T) {
        self.retire_with(value, |task| thread::Builder::new().name("km-world-free".into()).spawn(task));
    }
    fn retire_with<T: Send + 'static>(&mut self, value: T, spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>>) {
        // Defensive backpressure even if a future caller omits its preflight.
        // Current load waits before decoding its next candidate.
        if let Err(error) = self.finish() { eprintln!("{error}"); }
        let measured = std::env::var_os("KM_CHECKPOINT_PROFILE").is_some();
        let task = Box::new(move || {
            let start = Instant::now();
            drop(value);
            if measured { eprintln!("{}",serde_json::json!({"world_retirement":"drop","ms":start.elapsed().as_secs_f64()*1000.})); }
        });
        match spawn(task) {
            Ok(worker) => self.worker = Some(worker),
            // Builder drops its owned closure (and value) on spawn failure.
            // This is synchronous cleanup, never a leak or failed load commit.
            Err(error) => { if measured { eprintln!("{}",serde_json::json!({"world_retirement":"synchronous_spawn_fallback","error":error.to_string()})); } }
        }
    }
}
impl Drop for Retirement {
    fn drop(&mut self) { if let Err(error) = self.finish() { eprintln!("{error}"); } }
}

#[cfg(test)]
#[path = "retirement_tests.rs"]
mod tests;
