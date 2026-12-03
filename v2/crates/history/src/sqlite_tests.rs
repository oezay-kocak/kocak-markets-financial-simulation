//! Actual rollback-journal recovery and bounded retained-file checks.
use super::*;
use std::{process::{Command, Stdio}, time::Instant};

fn folder(name: &str) -> PathBuf {
    let workspace=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let plan=workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
    plan.parent().unwrap().join(format!("checks/p42-{name}-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()))
}
fn open(root: &Path) -> HistoryStore { HistoryStore::open(root,Path::new("unused-duckdb"),&root.join("unused-save")).unwrap() }
fn policy(db: &Connection) {
    assert_eq!(db.pragma_query_value(None,"journal_mode",|r|r.get::<_,String>(0)).unwrap(),"persist");
    assert_eq!(db.pragma_query_value(None,"synchronous",|r|r.get::<_,i64>(0)).unwrap(),3);
    assert_eq!(db.pragma_query_value(None,"journal_size_limit",|r|r.get::<_,i64>(0)).unwrap(),OPERATING_JOURNAL_LIMIT);
}
#[test]
fn p42_sqlite_abort_child() {
    let Some(path)=std::env::var_os("KM_P42_JOURNAL_CHILD") else {return;};
    let path=PathBuf::from(path);let store=open(&path);policy(&store.db);
    let committed=std::env::var("KM_P42_JOURNAL_COMMIT").unwrap()=="yes";
    // Force real dirty-page spills, rather than merely killing a RAM-only txn.
    store.db.execute_batch("PRAGMA cache_size=8; BEGIN IMMEDIATE; DELETE FROM pending;").unwrap();
    store.db.execute("INSERT INTO pending VALUES('2040-01-02',?1)",[vec![0x47u8;4*1024*1024]]).unwrap();
    let mut manifest=store.manifest.clone();manifest.world_id="after-commit".into();
    store.db.execute("INSERT OR REPLACE INTO head VALUES(1,?1)",[serde_json::to_string(&manifest).unwrap()]).unwrap();
    if committed {store.db.execute_batch("COMMIT").unwrap();}
    let journal=fs::read(path.join("operating.sqlite-journal")).unwrap();
    if committed {assert!(journal.len() as i64<=OPERATING_JOURNAL_LIMIT);assert!(journal.iter().take(8).all(|&b|b==0));}
    else {assert!(journal.iter().take(8).any(|&b|b!=0));assert!(journal.len() as i64>OPERATING_JOURNAL_LIMIT);}
    assert!(fs::metadata(path.join("operating.sqlite")).unwrap().len()>3*1024*1024);
    fs::write(path.join("ready.json"),serde_json::to_vec(&serde_json::json!({"committed":committed,"journal_bytes":journal.len(),"dirty_database_over_3MiB":true})).unwrap()).unwrap();
    loop {std::thread::sleep(Wait::from_millis(100));}
}
#[test]
fn p42_real_hot_journal_abort_and_confirmed_commit_recover() {
    for committed in [false,true] {
        let root=folder(if committed {"confirmed"} else {"hot"});
        {
            let store=open(&root);policy(&store.db);
            let mut manifest=store.manifest.clone();manifest.world_id="before-commit".into();
            store.db.execute("INSERT INTO head VALUES(1,?1)",[serde_json::to_string(&manifest).unwrap()]).unwrap();
            store.db.execute("INSERT INTO pending VALUES('2040-01-01',?1)",[vec![0x31u8;4*1024*1024]]).unwrap();
        }
        let mut command=Command::new(std::env::current_exe().unwrap());
        command.args(["store::sqlite_tests::p42_sqlite_abort_child","--exact","--test-threads=1"])
            .env("KM_P42_JOURNAL_CHILD",&root).env("KM_P42_JOURNAL_COMMIT",if committed {"yes"} else {"no"})
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let mut child=command.spawn().unwrap();let start=Instant::now();
        while !root.join("ready.json").is_file() {
            if child.try_wait().unwrap().is_some() {panic!("Journal child failed before the real kill");}
            if start.elapsed()>Wait::from_secs(20) {let _=child.kill();let _=child.wait();panic!("Journal child timed out");}
            std::thread::sleep(Wait::from_millis(5));
        }
        child.kill().unwrap();child.wait().unwrap();
        let store=open(&root);policy(&store.db);
        assert_eq!(store.db.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
        let rows:Vec<(String,Vec<u8>)>=store.db.prepare("SELECT date,payload FROM pending ORDER BY date").unwrap().query_map([],|r|Ok((r.get(0)?,r.get(1)?))).unwrap().collect::<Result<_,_>>().unwrap();
        assert_eq!(rows,if committed {vec![("2040-01-02".into(),vec![0x47;4*1024*1024])]}else{vec![("2040-01-01".into(),vec![0x31;4*1024*1024])]});
        assert_eq!(store.manifest.world_id,if committed {"after-commit"} else {"before-commit"});
        println!("{}",fs::read_to_string(root.join("ready.json")).unwrap());
    }
}
#[test]
fn p42_delete_and_persist_keep_identical_blobs_and_bounded_journal() {
    let root=folder("comparison");let mut samples=vec![];
    for (round,persist) in [false,true,true,false].into_iter().enumerate() {
        let path=root.join(round.to_string());let store=open(&path);
        if !persist {store.db.pragma_update(None,"journal_mode","DELETE").unwrap();}
        assert_eq!(store.db.pragma_query_value(None,"synchronous",|r|r.get::<_,i64>(0)).unwrap(),3);
        let start=Instant::now();let mut pending:Vec<(String,Vec<u8>)>=vec![];
        for i in 1..=36 {
            let date=format!("2040-{i:03}");let payload=vec![i as u8;if i%12==0 {512*1024} else {96*1024}];
            store.db.execute("INSERT OR REPLACE INTO pending VALUES(?1,?2)",params![date,payload]).unwrap();
            pending.push((date,payload));
            if pending.len()==8 {
                let tx=store.db.unchecked_transaction().unwrap();
                tx.execute("INSERT OR REPLACE INTO head VALUES(1,?1)",[serde_json::to_string(&store.manifest).unwrap()]).unwrap();
                for (date,payload) in pending.drain(..6) {tx.execute("DELETE FROM pending WHERE date=?1 AND payload=?2",params![date,payload]).unwrap();}
                tx.commit().unwrap();
            }
        }
        let ms=start.elapsed().as_secs_f64()*1000.;
        let actual:Vec<(String,Vec<u8>)>=store.db.prepare("SELECT date,payload FROM pending ORDER BY date").unwrap().query_map([],|r|Ok((r.get(0)?,r.get(1)?))).unwrap().collect::<Result<_,_>>().unwrap();
        assert_eq!(actual,pending);assert_eq!(store.db.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
        if persist {policy(&store.db);assert!(fs::metadata(path.join("operating.sqlite-journal")).unwrap().len() as i64<=OPERATING_JOURNAL_LIMIT);}
        samples.push(actual);println!("{}",serde_json::json!({"persist":persist,"round":round,"takeover_36_dates_ms":ms}));
    }
    for rows in &samples[1..] {assert_eq!(rows,&samples[0]);}
}
