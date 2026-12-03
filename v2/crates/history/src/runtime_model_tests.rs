use super::*;
use std::io::{Read,Write};
use sha2::{Digest,Sha256};

#[test]
fn p49_logically_invalid_load_preserves_live_world_history_and_readers() {
    let workspace=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let plan=workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
    let root=plan.parent().unwrap().join("checks/p49-active-load");
    let mut app=ApplicationSession::new(root.clone(),workspace.join(".cache/duckdb/1.4.4/duckdb.dll"));
    let id="p49-active-load";
    app.start(WorldGenerationConfig{world_id:id.into(),..Default::default()}).unwrap();
    app.advance(id,0,false).unwrap();app.save(id).unwrap();
    let save=root.join("current-world.sqlite");
    let db=rusqlite::Connection::open(&save).unwrap();
    let (original,checksum):(Vec<u8>,Vec<u8>)=db.query_row("SELECT payload,checksum FROM current_save",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    let mut raw=Vec::new();flate2::read::GzDecoder::new(&original[..]).read_to_end(&mut raw).unwrap();
    let original_json:serde_json::Value=serde_json::from_slice(&raw).unwrap();
    app.advance(id,1,false).unwrap();app.history.as_mut().unwrap().flush().unwrap();
    let world=serde_json::to_value(app.world.world.as_ref().unwrap()).unwrap();
    let history=serde_json::to_value(&app.history.as_ref().unwrap().manifest).unwrap();
    let pending=serde_json::to_value(app.history.as_ref().unwrap().pending().unwrap()).unwrap();
    let epoch=app.analysis_epoch.clone();let revision=app.view_revision;
    for (pointer,bad) in [
        ("/world/finance/opening/countries/0/values/workforce/model_version",serde_json::json!(999)),
        ("/world/finance/opening/countries/0/values/politics/system",serde_json::json!("not_a_system")),
        ("/world/finance/opening/countries/0/values/workforce",serde_json::Value::Null),
        ("/world/politics_calendar/next_due",serde_json::Value::Null),
    ] {
        let mut candidate=original_json.clone();*candidate.pointer_mut(pointer).unwrap()=bad;
        let mut gzip=flate2::write::GzEncoder::new(Vec::new(),flate2::Compression::fast());
        gzip.write_all(&serde_json::to_vec(&candidate).unwrap()).unwrap();let payload=gzip.finish().unwrap();
        db.execute("UPDATE current_save SET payload=?1,checksum=?2",rusqlite::params![&payload,Sha256::digest(&payload).to_vec()]).unwrap();
        let error=app.load().unwrap_err();
        assert!(!error.is_empty(),"{pointer}");
        assert_eq!(world,serde_json::to_value(app.world.world.as_ref().unwrap()).unwrap(),"live world/RNG {pointer}");
        assert_eq!(history,serde_json::to_value(&app.history.as_ref().unwrap().manifest).unwrap(),"history {pointer}");
        assert_eq!(pending,serde_json::to_value(app.history.as_ref().unwrap().pending().unwrap()).unwrap());
        assert!(std::sync::Arc::ptr_eq(&epoch,&app.analysis_epoch));assert_eq!(revision,app.view_revision);
    }
    db.execute("UPDATE current_save SET payload=?1,checksum=?2",rusqlite::params![original,checksum]).unwrap();drop(db);
    assert_eq!(app.load().unwrap().trading_days,1);
    assert!(!std::sync::Arc::ptr_eq(&epoch,&app.analysis_epoch));
    app.advance(id,1,false).unwrap();assert_eq!(app.summary().unwrap().trading_days,2);
}
