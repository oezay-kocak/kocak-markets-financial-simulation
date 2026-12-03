use super::*;
use std::sync::{Arc,atomic::{AtomicUsize,Ordering},mpsc};

struct Probe { count: Arc<AtomicUsize>, entered: mpsc::Sender<()>, release: mpsc::Receiver<()> }
impl Drop for Probe {
    fn drop(&mut self) {
        self.entered.send(()).ok();
        self.release.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        self.count.fetch_add(1,Ordering::SeqCst);
    }
}
#[test]
fn w81_retirement_backpressure_and_session_field_drop_join() {
    let count=Arc::new(AtomicUsize::new(0));
    let (entered_tx,entered)=mpsc::channel();let (release,release_rx)=mpsc::channel();
    let mut slot=Retirement::default();slot.retire(Probe{count:count.clone(),entered:entered_tx,release:release_rx});
    entered.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    let (next_tx,next)=mpsc::channel();let (next_release,next_release_rx)=mpsc::channel();
    let (attempt_tx,attempt)=mpsc::channel();let (done_tx,done)=mpsc::channel();let c=count.clone();
    let owner=thread::spawn(move||{
        attempt_tx.send(()).unwrap();
        slot.retire(Probe{count:c,entered:next_tx,release:next_release_rx});
        done_tx.send(()).unwrap();
        drop(slot); // Must wait for the second destructor too.
    });
    attempt.recv().unwrap();
    assert!(done.recv_timeout(std::time::Duration::from_millis(40)).is_err());
    assert!(next.try_recv().is_err());assert_eq!(count.load(Ordering::SeqCst),0);
    release.send(()).unwrap();
    next.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    done.recv_timeout(std::time::Duration::from_secs(5)).unwrap();assert_eq!(count.load(Ordering::SeqCst),1);
    assert!(!owner.is_finished());next_release.send(()).unwrap();owner.join().unwrap();
    assert_eq!(count.load(Ordering::SeqCst),2);
}

#[test]
fn w81_retirement_spawn_failure_and_worker_panic_are_joined() {
    struct Count(Arc<AtomicUsize>);impl Drop for Count{fn drop(&mut self){self.0.fetch_add(1,Ordering::SeqCst);}}
    let count=Arc::new(AtomicUsize::new(0));let mut slot=Retirement::default();
    slot.retire_with(Count(count.clone()),|_task|Err(io::Error::other("controlled spawn failure")));
    assert!(slot.worker.is_none());assert_eq!(count.load(Ordering::SeqCst),1);slot.finish().unwrap();
    struct Panic;impl Drop for Panic{fn drop(&mut self){panic!("controlled destructor panic");}}
    slot.retire(Panic);assert!(slot.finish().is_err());assert!(slot.worker.is_none());
    slot.retire(Count(count.clone()));slot.finish().unwrap();assert_eq!(count.load(Ordering::SeqCst),2);
}

fn memory()->serde_json::Value {
    #[cfg(windows)] {
        #[repr(C)]struct Counters{cb:u32,faults:u32,fields:[usize;8]}
        #[link(name="kernel32")]unsafe extern "system"{
            fn GetCurrentProcess()->*mut std::ffi::c_void;
            fn K32GetProcessMemoryInfo(p:*mut std::ffi::c_void,c:*mut Counters,size:u32)->i32;
        }
        let mut c=Counters{cb:std::mem::size_of::<Counters>()as u32,faults:0,fields:[0;8]};
        // SAFETY: exact existing Win32 layout and current-process pseudo handle.
        if unsafe{K32GetProcessMemoryInfo(GetCurrentProcess(),&mut c,std::mem::size_of::<Counters>()as u32)}!=0{
            return serde_json::json!({"peak_working_set_bytes":c.fields[0],"working_set_bytes":c.fields[1],"commit_bytes":c.fields[6],"peak_commit_bytes":c.fields[7]});
        }
    }
    serde_json::Value::Null
}
#[test]
fn w81_current_load_repeats_preserve_full_world_continuation_and_invalid_load() {
    use crate::runtime::ApplicationSession;
    use kocak_engine::checkpoint;
    use sha2::{Digest,Sha256};
    use std::io::Write;
    let plan=std::env::var("KM_STORAGE_PLAN").unwrap();assert!(plan.contains("w81-retired-world"));
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let lab=root.join(&plan).parent().unwrap().to_owned();let folder=lab.join("native-01/session");
    let library=root.join(".cache/duckdb/1.4.4/duckdb.dll");let file=folder.join("current-world.sqlite");
    struct Hash(Sha256);impl Write for Hash{
        fn write(&mut self,b:&[u8])->std::io::Result<usize>{self.0.update(b);Ok(b.len())}
        fn flush(&mut self)->std::io::Result<()>{Ok(())}
    }
    // Object keys may come from independently seeded HashMaps. Canonicalize
    // keys, retaining every array order/value, before comparing full worlds.
    fn fingerprint(v:&impl serde::Serialize)->String{let mut h=Hash(Sha256::new());let value=serde_json::to_value(v).unwrap();serde_json::to_writer(&mut h,&value).unwrap();format!("{:x}",h.0.finalize())}
    let mut reference=ApplicationSession::new(folder.clone(),library.clone());
    reference.world.world=Some(checkpoint::load(&file).unwrap());reference.drain_political_buffers();
    let initial=fingerprint(reference.world.world.as_ref().unwrap());let summary=reference.summary().unwrap();
    reference.world.advance_hour(&summary.world_id,summary.step,false).unwrap();
    let next=fingerprint(reference.world.world.as_ref().unwrap());drop(reference);
    let mut app=ApplicationSession::new(folder.clone(),library);let mut measurements=vec![];
    for iteration in 0..3{
        let w=app.load().unwrap();assert_eq!(initial,fingerprint(app.world.world.as_ref().unwrap()));
        let after_load=memory();app.finish_retired_world().unwrap();let after_join=memory();
        app.advance_hour(&w.world_id,w.step,false).unwrap();assert_eq!(next,fingerprint(app.world.world.as_ref().unwrap()));
        measurements.push(serde_json::json!({"iteration":iteration,"after_load":after_load,"after_join":after_join}));
    }
    let live=fingerprint(app.world.world.as_ref().unwrap());let epoch=app.analysis_epoch.clone();let revision=app.view_revision;
    let history=fingerprint(&app.history.as_ref().unwrap().manifest);
    let db=rusqlite::Connection::open(&file).unwrap();
    let checksum:Vec<u8>=db.query_row("SELECT checksum FROM current_save WHERE slot=1",[],|r|r.get(0)).unwrap();
    db.execute("UPDATE current_save SET checksum=?1 WHERE slot=1",[vec![0u8;checksum.len()]]).unwrap();
    assert!(app.load().is_err());assert_eq!(live,fingerprint(app.world.world.as_ref().unwrap()));
    assert!(Arc::ptr_eq(&epoch,&app.analysis_epoch));assert_eq!(revision,app.view_revision);
    assert_eq!(history,fingerprint(&app.history.as_ref().unwrap().manifest));
    db.execute("UPDATE current_save SET checksum=?1 WHERE slot=1",[checksum]).unwrap();drop(db);
    app.load().unwrap();app.finish_retired_world().unwrap();assert_eq!(initial,fingerprint(app.world.world.as_ref().unwrap()));
    drop(app);
    std::fs::write(lab.join("LIFECYCLE_CHECKS.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"world_initial_sha256":initial,"world_next_hour_sha256":next,"repeat_and_real_hour_cycles":3,"invalid_load_keeps_world_history_epoch_revision":true,"memory_samples":measurements,"scope":"Full canonical world plus exact real next-hour continuation; no full RSS/century/steady-state guarantee. OS process samples include decoder/allocator/history state and previous canonical test trees, not isolated retained-world sizes."})).unwrap()).unwrap();
}
