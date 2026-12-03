//! At most one private candidate or computing worker. Responses expose no future data.
use super::*;
use kocak_history::{
    display::{DayFrame, ViewRequest},
    hour_preparation::{PreparedHour, RetiredHour},
};
use std::time::{Duration, Instant};
#[derive(Default)]
pub struct Control {
    serial: u64,
    busy: bool,
    ready: Option<(u64, PreparedHour)>,
    retired: Option<RetiredHour>,
    clock: Option<(String, u64, Instant)>,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    ticket: u64,
    base_step: u64,
    prepare_ms: f64,
    compute_ms: f64,
    ready_after_ms: f64,
}
#[tauri::command]
pub async fn prepare_next_hour(
    world_id: String,
    expected_step: u64,
    requests: Vec<ViewRequest>,
    app: tauri::AppHandle,
) -> Result<Ticket, String> {
    kocak_history::display::validate_requests(&world_id, &requests)?;
    let started = Instant::now();
    let (serial, retired) = {
        let state = app.state::<Mutex<Control>>();
        let mut c = state
            .lock()
            .map_err(|_| "Stundenvorbereitung nicht verfügbar.")?;
        if c.busy || c.ready.is_some() {
            return Err("Stundenvorbereitung bereits belegt.".into());
        }
        c.serial = c.serial.wrapping_add(1);
        c.busy = true;
        if !c
            .clock
            .as_ref()
            .is_some_and(|(id, step, _)| id == &world_id && *step == expected_step)
        {
            let now = Instant::now();
            let next = c
                .clock
                .as_ref()
                .and_then(|(id, step, at)| {
                    (id == &world_id && step.checked_add(1) == Some(expected_step))
                        .then_some(*at + Duration::from_secs(4))
                        .filter(|at| *at > now)
                })
                .unwrap_or(now + Duration::from_secs(4));
            c.clock = Some((world_id.clone(), expected_step, next));
        }
        (c.serial, c.retired.take())
    };
    let worker_app = app.clone();
    let slots = app.state::<analysis::Slots>().inner().clone();
    let result = match slots.acquire_display().await {
        Err(error) => Err(error),
        Ok(permit) => tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            drop(retired);
            let seed = {
                let state = worker_app.state::<Mutex<WorldSession>>();
                let mut s = state.lock().map_err(|_| "Welt nicht verfügbar.")?;
                s.capture_hour(&world_id, expected_step, requests)?
            };
            let mut p = match seed.compute(){Ok(p)=>p,Err(e)=>{
                let state=worker_app.state::<Mutex<WorldSession>>();
                if let Ok(mut s)=state.lock(){if s.summary().is_some_and(|w|w.world_id==world_id && w.step==expected_step){let _=s.set_running(&world_id,false);}}
                return Err(e);
            }};
            loop {
                {
                    let state = worker_app.state::<Mutex<Control>>();
                    if state
                        .lock()
                        .map_err(|_| "Stundenvorbereitung nicht verfügbar.")?
                        .serial
                        != serial
                    {
                        return Err("Stundenvorbereitung verworfen.".into());
                    }
                }
                let ready = {
                    let state = worker_app.state::<Mutex<WorldSession>>();
                    let mut s = state.lock().map_err(|_| "Welt nicht verfügbar.")?;
                    s.poll_hour_history(&p)?
                };
                if ready {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let display = {
                let state = worker_app.state::<Mutex<WorldSession>>();
                let mut s = state.lock().map_err(|_| "Welt nicht verfügbar.")?;
                s.prepare_hour_display(&mut p)?
            };
            let frame = display.execute()?;
            WorldSession::finish_hour_frame(&mut p, frame);
            Ok::<_, String>(p)
        })
        .await
        .map_err(|e| format!("Stundenvorbereitung: {e}")),
    };
    let state = app.state::<Mutex<Control>>();
    let mut c = state
        .lock()
        .map_err(|_| "Stundenvorbereitung nicht verfügbar.")?;
    c.busy = false;
    if c.serial != serial {
        return Err("Stundenvorbereitung verworfen.".into());
    }
    let p = result??;
    let compute_ms = p.compute_ms;
    c.ready = Some((serial, p));
    Ok(Ticket {
        ticket: serial,
        base_step: expected_step,
        prepare_ms: started.elapsed().as_secs_f64() * 1000.,
        compute_ms,
        ready_after_ms: c
            .clock
            .as_ref()
            .unwrap()
            .2
            .saturating_duration_since(Instant::now())
            .as_secs_f64()
            * 1000.,
    })
}
#[tauri::command(async)]
pub fn discard_next_hour(
    reset_clock: bool,
    state: tauri::State<'_, Mutex<Control>>,
) -> Result<(), String> {
    let mut c = state
        .lock()
        .map_err(|_| "Stundenvorbereitung nicht verfügbar.")?;
    c.serial = c.serial.wrapping_add(1);
    c.ready = None;
    if reset_clock {
        c.clock = None;
    }
    Ok(())
}
#[tauri::command]
pub async fn publish_next_hour(ticket: u64, app: tauri::AppHandle) -> Result<DayFrame, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = {
            let state = app.state::<Mutex<Control>>();
            let mut c = state
                .lock()
                .map_err(|_| "Stundenvorbereitung nicht verfügbar.")?;
            if c.ready.as_ref().map(|(id, _)| *id) != Some(ticket) {
                return Err("Stundenvorbereitung inzwischen ungültig.".into());
            }
            if c.clock
                .as_ref()
                .is_none_or(|(_, _, at)| Instant::now() < *at)
            {
                return Err("Stundenwechsel noch nicht freigegeben.".into());
            }
            c.busy = true;
            c.ready.take().unwrap().1
        };
        let result = {
            let state = app.state::<Mutex<WorldSession>>();
            let mut s = state.lock().map_err(|_| "Welt nicht verfügbar.")?;
            s.commit_hour_with_retired(p)
        };
        let state = app.state::<Mutex<Control>>();
        let mut c = state
            .lock()
            .map_err(|_| "Stundenvorbereitung nicht verfügbar.")?;
        c.busy = false;
        result.map(|(frame, retired)| {
            c.retired = Some(retired);
            frame
        })
    })
    .await
    .map_err(|e| format!("Stundenfreigabe: {e}"))?
}
