use super::*;
use std::sync::{atomic::{AtomicBool,Ordering},mpsc,Mutex};
use std::time::Duration;

#[test]
fn w88_save_worker_overlaps_and_joins_even_when_history_fails(){
    let(entered,seen)=mpsc::sync_channel(1);let(release,hold)=mpsc::sync_channel(1);let hold=Mutex::new(hold);let finished=AtomicBool::new(false);
    let result=save_work(||{entered.send(()).unwrap();hold.lock().unwrap().recv_timeout(Duration::from_secs(3)).map_err(|e|e.to_string())?;finished.store(true,Ordering::Release);Ok(7)},||{
        seen.recv_timeout(Duration::from_secs(3)).map_err(|e|e.to_string())?;release.send(()).unwrap();Err::<(),_>("history failed".into())
    },true);
    assert_eq!(result.unwrap_err(),"history failed");assert!(finished.load(Ordering::Acquire));
}
#[test]
fn w88_save_worker_errors_panics_and_serial_fallback(){
    assert_eq!(save_work(||Err::<(),_>("encoding failed".into()),||Ok(()),true).unwrap_err(),"encoding failed");
    assert_eq!(save_work(||Err::<(),_>("encoding failed".into()),||Err::<(),_>("history failed".into()),true).unwrap_err(),"history failed");
    assert_eq!(save_work(||->Result<(),String>{panic!("controlled preparation panic")},||Ok(()),true).unwrap_err(),"Save preparation failed.");
    let history_done=AtomicBool::new(false);
    let got=save_work(||{assert!(history_done.load(Ordering::Acquire));Ok(9)},||{history_done.store(true,Ordering::Release);Ok(4)},false).unwrap();assert_eq!(got,(9,4));
    assert_eq!(save_work(||->Result<(),String>{panic!("must not prepare after serial history failure")},||Err::<(),_>("history failed".into()),false).unwrap_err(),"history failed");
}
#[test]
fn w88_history_panic_still_joins_the_preparation_worker(){
    let(entered,seen)=mpsc::sync_channel(1);let(release,hold)=mpsc::sync_channel(1);let hold=Mutex::new(hold);let finished=AtomicBool::new(false);
    let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||save_work(||{
        entered.send(()).unwrap();hold.lock().unwrap().recv_timeout(Duration::from_secs(3)).unwrap();finished.store(true,Ordering::Release);Ok(())
    },||->Result<(),String>{seen.recv_timeout(Duration::from_secs(3)).unwrap();release.send(()).unwrap();panic!("controlled history panic")},true)));
    assert!(result.is_err());assert!(finished.load(Ordering::Acquire));
}
#[test]
fn w88_real_save_failures_preserve_confirmed_checkpoint_and_retry(){
    use sha2::{Digest,Sha256};
    let workspace=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();let plan=workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());assert!(plan.to_string_lossy().contains("w88-save-overlap"));let root=plan.parent().unwrap().join("checks/failed-save");
    let mut app=ApplicationSession::new(root.clone(),workspace.join(".cache/duckdb/1.4.4/duckdb.dll"));app.start(WorldGenerationConfig{world_id:"w88-failures".into(),..Default::default()}).unwrap();app.save("w88-failures").unwrap();
    let path=root.join("current-world.sqlite");let hash=||Sha256::digest(std::fs::read(&path).unwrap()).to_vec();let before=hash();
    let db=rusqlite::Connection::open(root.join("history/operating.sqlite")).unwrap();db.pragma_update(None,"journal_mode","PERSIST").unwrap();db.pragma_update(None,"synchronous","EXTRA").unwrap();db.execute_batch("CREATE TRIGGER reject_w88_head BEFORE INSERT ON head BEGIN SELECT RAISE(FAIL,'w88 controlled publication failure'); END").unwrap();
    let mut committed=false;let error=app.save_with_hook("w88-failures",|p|if p==SavePhase::SaveCommitted{committed=true}).unwrap_err();assert!(error.contains("w88 controlled publication failure"));assert!(!committed);assert_eq!(before,hash());
    db.execute_batch("DROP TRIGGER reject_w88_head").unwrap();drop(db);app.save("w88-failures").unwrap();let before=hash();
    let original=app.world.world.as_ref().unwrap().finance.market.companies[0].asset.kurs;
    app.world.world.as_mut().unwrap().finance.market.companies[0].asset.kurs=f64::NAN;
    assert!(app.save("w88-failures").is_err());assert_eq!(before,hash());
    app.world.world.as_mut().unwrap().finance.market.companies[0].asset.kurs=original;
    app.save("w88-failures").unwrap();assert_eq!(app.load().unwrap().world_id,"w88-failures");app.finish_retired_world().unwrap();
}
