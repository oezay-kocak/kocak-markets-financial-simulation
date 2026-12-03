use super::*;
use serde_json::json;
fn lab()->std::path::PathBuf{let p=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join(std::env::var("KM_STORAGE_PLAN").unwrap());assert!(p.to_string_lossy().contains("w89-save-readback"));p.parent().unwrap().to_owned()}
fn fingerprint(w:&GenesisWorld)->String{
    let co:Vec<_>=w.finance.market.companies.iter().map(|c|&c.asset.production.output_mix.0).collect();
    let ct:Vec<_>=w.finance.opening.countries.iter().map(|c|c.values.activity.as_ref().map(|a|(&a.economic_profile.sector_focus.0,&a.economic_profile.product_focus.0,&a.trade_partners.0,a.trade_partner_details.iter().map(|(k,v)|(k,&v.0)).collect::<Vec<_>>()))).collect();
    let value=serde_json::to_value((w,RuntimeRef::capture(w),co,ct)).unwrap();format!("{:x}",Sha256::digest(serde_json::to_vec(&value).unwrap()))
}
#[test]
fn w89_full_readback_exact_runtime_rng_order_and_24_hours(){
    let path=lab().join("native-01/session/current-world.sqlite");let db=Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();let payload:Vec<u8>=db.query_row("SELECT payload FROM current_save",[],|r|r.get(0)).unwrap();drop(db);let blocks=expand(&payload).unwrap();drop(payload);
    let start=Instant::now();let mut old=decode(&blocks).unwrap();let reference_rebuild_ms=start.elapsed().as_secs_f64()*1000.;
    let start=Instant::now();let mut new=rebuild(&blocks,true).unwrap();let candidate_rebuild_ms=start.elapsed().as_secs_f64()*1000.;
    let initial=fingerprint(&old);assert_eq!(initial,fingerprint(&new));
    let fallback=rebuild(&blocks,false).unwrap();assert_eq!(initial,fingerprint(&fallback));dispose(fallback,false).unwrap();
    for _ in 0..24{crate::world_clock::hour(&mut old).unwrap();crate::world_clock::hour(&mut new).unwrap();}
    let continued=fingerprint(&old);assert_eq!(continued,fingerprint(&new));
    drop(old);dispose(new,true).unwrap();
    // Fresh reader threads isolate weak/TLS interners and share no histories
    // between the two destruction probes. Never time fingerprints or reads as
    // part of disposal, and compare the same original checkpoint, not the24h run.
    let reference_drop_ms=std::thread::scope(|s|s.spawn(||{let w=decode(&blocks).unwrap();let start=Instant::now();drop(w);start.elapsed().as_secs_f64()*1000.}).join().unwrap());
    let candidate_drop_ms=std::thread::scope(|s|s.spawn(||{let w=rebuild(&blocks,true).unwrap();let start=Instant::now();dispose(w,true).unwrap();start.elapsed().as_secs_f64()*1000.}).join().unwrap());
    std::fs::write(lab().join("EXACTNESS.json"),serde_json::to_vec_pretty(&json!({"passed":true,"full_runtime_rng_order_initial":initial,"after24_hours":continued,"actual_hours_per_variant":24,"serial_spawn_fallback_equal":true,"reference_rebuild_ms":reference_rebuild_ms,"candidate_rebuild_ms":candidate_rebuild_ms,"reference_drop_ms":reference_drop_ms,"candidate_drop_ms":candidate_drop_ms,"timing_boundary":"Single diagnostic pair; full UI paired measurement authoritative"})).unwrap()).unwrap();
}
#[test]
fn w89_readback_acceptance_and_guards_match_original(){
    let w=crate::world_start::initialize_genesis(crate::world_config::WorldGenerationConfig{world_id:"w89-guards".into(),..Default::default()}).unwrap();let payload=encode(&w).unwrap();let source=expand(&payload).unwrap();
    let check=|b:&[Vec<u8>;3]|{let a=decode(b);let c=rebuild(b,true);assert_eq!(a.is_ok(),c.is_ok());if let(Ok(a),Ok(c))=(a,c){assert_eq!(fingerprint(&a),fingerprint(&c));}};
    check(&source);let mut cases=0;
    for (path,value)in [("/version",json!(99)),("/world/config/world_id",json!("")),("/world/finance/opening/countries",json!([w.finance.opening.countries[0]])),("/world/finance/market/companies",json!([w.finance.market.companies[0]])),("/world/finance/funds",json!(null)),("/world/finance/bonds",json!(null)),("/world/daily/clock",json!(null)),("/runtime/company_ema",json!([]))]{
        let mut b=source.clone();let mut rest:serde_json::Value=serde_json::from_slice(&b[0]).unwrap();let(parent,key)=path.rsplit_once('/').unwrap();rest.pointer_mut(parent).unwrap()[key]=value;b[0]=serde_json::to_vec(&rest).unwrap();check(&b);cases+=1;
    }
    for i in 0..3{let mut b=source.clone();b[i].truncate(b[i].len()/2);check(&b);cases+=1;}
    for i in 1..3{let mut b=source.clone();b[i].push(0xc0);check(&b);cases+=1;}
    let mut b=source.clone();let mut rest:serde_json::Value=serde_json::from_slice(&b[0]).unwrap();rest["unknown_root"]=json!(1);b[0]=serde_json::to_vec(&rest).unwrap();check(&b);cases+=1;
    let mut b=source.clone();b[1]=vec![0xcb,0x7f,0xf0,0,0,0,0,0,0];check(&b);cases+=1;
    std::fs::write(lab().join("GUARDS.json"),serde_json::to_vec_pretty(&json!({"passed":true,"original_acceptance_compared_cases":cases,"same_validation_and_binary_guard":true})).unwrap()).unwrap();
}
#[test]
fn w89_temporary_disposal_joins_and_keeps_serial_fallback(){
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    struct Mark(Arc<AtomicUsize>,usize);impl Drop for Mark{fn drop(&mut self){self.0.fetch_or(self.1,Ordering::SeqCst);}}
    for parallel in [false,true]{let flags=Arc::new(AtomicUsize::new(0));drop_parts(Mark(flags.clone(),1),Mark(flags.clone(),2),Mark(flags.clone(),4),parallel).unwrap();assert_eq!(flags.load(Ordering::SeqCst),7);}
    struct Panic;impl Drop for Panic{fn drop(&mut self){panic!("controlled verification cleanup panic")}}
    let flags=Arc::new(AtomicUsize::new(0));assert!(drop_parts(Panic,Mark(flags.clone(),2),Mark(flags.clone(),4),true).is_err());assert_eq!(flags.load(Ordering::SeqCst),6);
}
