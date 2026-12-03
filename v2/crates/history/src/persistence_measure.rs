//! One reusable, isolated large checkpoint for matched persistence comparisons.
use super::{memory, probe, stats};
use kocak_engine::checkpoint;
use kocak_history::{generation, runtime::ApplicationSession, store::{HistoryStore, Manifest}};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, time::Instant};

fn error(e: impl std::fmt::Display) -> String { e.to_string() }
fn digest(path: &Path) -> Result<String,String> { Ok(format!("{:x}",Sha256::digest(fs::read(path).map_err(error)?))) }

pub fn run(root: &Path, source: &Path, phase: &str, library: &Path) -> Result<(),String> {
    if !["before","after","after-final"].contains(&phase) {return Err("Unknown persistence phase".into());}
    let report=root.join(format!("{phase}.json"));
    if report.exists(){return Err("Preserve the existing measurement report".into());}
    fs::create_dir_all(root).map_err(error)?;
    let bundle=root.join("world");let save=bundle.join("current-world.sqlite");
    let original=source.join("current-world.sqlite");
    let source_hash=digest(&original)?;
    if phase=="before" {
        if bundle.exists(){return Err("New persistence world required".into());}
        let (world,metadata)=checkpoint::inspect_readonly(&original)?;
        let mut metadata=metadata.ok_or("Reference history missing")?;
        let source_history=generation::history_directory(source,&metadata)?;
        metadata.as_object_mut().ok_or("Invalid reference")?.remove("directory");
        let manifest:Manifest=serde_json::from_value(metadata).map_err(error)?;
        let history=bundle.join("history");fs::create_dir_all(&history).map_err(error)?;
        for part in &manifest.parts {
            if part.file!=format!("{}-{}.parquet",part.table,part.sha256){return Err("Invalid reference part".into());}
            let target=history.join(&part.file);
            if !target.exists(){fs::hard_link(source_history.join(&part.file),target).map_err(error)?;}
        }
        let expected=probe(&world);let id=world.config.world_id.clone();
        let mut store=HistoryStore::open(&history,library,&save)?;store.restore(manifest,&id)?;
        let mut app=ApplicationSession::new(bundle.clone(),library.to_owned());
        app.world.world=Some(world);app.history=Some(store);app.save(&id)?;
        fs::write(root.join("reference.json"),serde_json::to_vec_pretty(&json!({"source":source,"source_sha256":source_hash,"probe":expected})).unwrap()).map_err(error)?;
    }
    let reference:Value=serde_json::from_slice(&fs::read(root.join("reference.json")).map_err(error)?).map_err(error)?;
    if reference["source_sha256"]!=source_hash {return Err("Reference source changed".into());}
    let mut loads=vec![];let mut saves=vec![];let mut samples=vec![];
    // Both versions get two warmups, then two measured reload/replacement
    // cycles in the same owned SQLite file. No prehistory is regenerated.
    for iteration in 0..4 {
        println!("{}",json!({"phase":phase,"iteration":iteration,"event":"load","measured":iteration>=2}));
        let mut app=ApplicationSession::new(bundle.clone(),library.to_owned());let started=Instant::now();
        let summary=app.load()?;let load_ms=started.elapsed().as_secs_f64()*1000.;
        if probe(app.investor_world(&summary.world_id)?)!=reference["probe"] {return Err("Full reference projection differs".into());}
        println!("{}",json!({"phase":phase,"iteration":iteration,"event":"save","measured":iteration>=2}));
        let started=Instant::now();app.save(&summary.world_id)?;let save_ms=started.elapsed().as_secs_f64()*1000.;
        if probe(app.investor_world(&summary.world_id)?)!=reference["probe"] {return Err("Saving changed the live world".into());}
        if iteration>=2 {loads.push(load_ms);saves.push(save_ms);}
        samples.push(json!({"iteration":iteration,"measured":iteration>=2,"load_ms":load_ms,"save_ms":save_ms,"file_bytes":fs::metadata(&save).map_err(error)?.len(),"memory":memory()}));
    }
    let mut app=ApplicationSession::new(bundle.clone(),library.to_owned());let restored=app.load()?;
    app.advance(&restored.world_id,restored.trading_days,false)?;
    let expected=probe(app.investor_world(&restored.world_id)?);
    let again=app.load()?;app.advance(&again.world_id,again.trading_days,false)?;
    if expected!=probe(app.investor_world(&again.world_id)?){return Err("Resume continuation differs".into());}
    if digest(&original)?!=source_hash{return Err("Original checkpoint was changed".into());}
    let result=json!({"phase":phase,"load":stats(&loads),"save_replacement":stats(&saves),"samples":samples,"continuation_exact":true,"source_unchanged":true,"source_sha256":source_hash,"memory":memory(),"method":"Same source and owned file, two warmups then two timed load/replacement cycles per version; identical direct local I/O environment. No new history universe."});
    fs::write(report,serde_json::to_vec_pretty(&result).unwrap()).map_err(error)?;
    println!("{}",json!({"passed":true,"phase":phase,"load_mean_ms":result["load"]["mean_ms"],"save_mean_ms":result["save_replacement"]["mean_ms"],"memory":memory()}));
    Ok(())
}
