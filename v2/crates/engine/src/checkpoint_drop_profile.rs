//! Diagnostic test only: identical reader input, actual hour continuation,
//! retained next candidate, and synchronous old-world destruction. Never linked
//! into the desktop product. System owns every pointer; counters only observe.
use super::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::collections::HashMap;
use serde_json::{Value,json};

struct ObservedSystem;
static COUNT:AtomicBool=AtomicBool::new(false);
static ALLOCS:AtomicU64=AtomicU64::new(0);
static FREES:AtomicU64=AtomicU64::new(0);
static ALLOC_BYTES:AtomicU64=AtomicU64::new(0);
static FREE_BYTES:AtomicU64=AtomicU64::new(0);
static REALLOCS:AtomicU64=AtomicU64::new(0);
// SAFETY: delegate unchanged layouts/pointers to the standard System allocator.
// Counting performs only atomics, never allocation, formatting or TLS access.
unsafe impl GlobalAlloc for ObservedSystem {
    unsafe fn alloc(&self,l:Layout)->*mut u8 {
        let p=unsafe{System.alloc(l)};
        if !p.is_null()&&COUNT.load(Ordering::Relaxed){ALLOCS.fetch_add(1,Ordering::Relaxed);ALLOC_BYTES.fetch_add(l.size()as u64,Ordering::Relaxed);}p
    }
    unsafe fn alloc_zeroed(&self,l:Layout)->*mut u8 {
        let p=unsafe{System.alloc_zeroed(l)};
        if !p.is_null()&&COUNT.load(Ordering::Relaxed){ALLOCS.fetch_add(1,Ordering::Relaxed);ALLOC_BYTES.fetch_add(l.size()as u64,Ordering::Relaxed);}p
    }
    unsafe fn dealloc(&self,p:*mut u8,l:Layout) {
        if COUNT.load(Ordering::Relaxed){FREES.fetch_add(1,Ordering::Relaxed);FREE_BYTES.fetch_add(l.size()as u64,Ordering::Relaxed);}unsafe{System.dealloc(p,l)}
    }
    unsafe fn realloc(&self,p:*mut u8,l:Layout,n:usize)->*mut u8 {
        let result=unsafe{System.realloc(p,l,n)};
        if !result.is_null()&&COUNT.load(Ordering::Relaxed){REALLOCS.fetch_add(1,Ordering::Relaxed);FREE_BYTES.fetch_add(l.size()as u64,Ordering::Relaxed);ALLOC_BYTES.fetch_add(n as u64,Ordering::Relaxed);}result
    }
}
#[global_allocator]
static ALLOCATOR:ObservedSystem=ObservedSystem;
fn begin_count(){
    assert!(!COUNT.load(Ordering::Relaxed));
    for c in [&ALLOCS,&FREES,&ALLOC_BYTES,&FREE_BYTES,&REALLOCS]{c.store(0,Ordering::Relaxed);}
    COUNT.store(true,Ordering::SeqCst);
}
fn end_count()->Value{
    COUNT.store(false,Ordering::SeqCst);
    json!({"alloc_calls":ALLOCS.load(Ordering::Relaxed),"dealloc_calls":FREES.load(Ordering::Relaxed),"allocated_layout_bytes":ALLOC_BYTES.load(Ordering::Relaxed),"deallocated_layout_bytes":FREE_BYTES.load(Ordering::Relaxed),"realloc_calls":REALLOCS.load(Ordering::Relaxed)})
}
struct Mode(bool);
impl Drop for Mode{fn drop(&mut self){REFERENCE_ROWS.with(|v|v.set(self.0));}}
fn read_world(bytes:&[u8],fast:bool)->GenesisWorld{
    let _mode=Mode(REFERENCE_ROWS.with(|v|v.replace(!fast)));
    decode_json(bytes).unwrap()
}
fn shape(w:&GenesisWorld)->Value{
    let mut unique=HashMap::new();let mut logical_series=0usize;
    let mut note_series=|s:&crate::real_state::Series|{logical_series+=1;let(id,bytes)=s.memory_stats();unique.entry(id).or_insert(bytes);};
    let mut company_history_len=0;let mut company_history_capacity=0;
    let mut company_map_entries=0;
    for row in &w.finance.market.companies{
        company_history_len+=row.asset.historie.len();company_history_capacity+=row.asset.historie.capacity();
        if let Some(a)=&row.asset.activity{
            company_map_entries+=a.company_input_history.len()+a.company_output_history.len();
            for h in a.company_input_history.values().chain(a.company_output_history.values()){note_series(&h.history);}
        }
    }
    let mut regional_entries=0;
    for c in &w.finance.opening.countries{
        if let Some(a)=&c.values.activity{
            for h in a.regional_history.values(){for s in h.values(){regional_entries+=1;note_series(s);}}
            note_series(&a.import_dependency_history);note_series(&a.export_strength_history);note_series(&a.trade_balance_history);
        }
    }
    drop(note_series);
    let mut bars=0;let mut bar_capacity=0;let mut key_len=0;let mut key_capacity=0;
    if let Some(c)=&w.daily.clock{for h in &c.hours{bars+=h.bars.len();bar_capacity+=h.bars.capacity();for b in &h.bars{key_len+=b.key.len();key_capacity+=b.key.capacity();}}}
    json!({"step":crate::world_clock::step_id(w),"company_len":w.finance.market.companies.len(),"company_capacity":w.finance.market.companies.capacity(),"country_len":w.finance.opening.countries.len(),"country_capacity":w.finance.opening.countries.capacity(),"company_price_points":company_history_len,"company_price_capacity":company_history_capacity,"activity_maps":company_map_entries,"regional_entries":regional_entries,"logical_series":logical_series,"unique_series":unique.len(),"unique_series_payload_bytes":unique.values().sum::<usize>(),"hour_bars":bars,"hour_bar_capacity":bar_capacity,"hour_bar_vec_reserved_bytes":bar_capacity*std::mem::size_of::<crate::world_clock::Bar>(),"hour_key_string_len":key_len,"hour_key_string_capacity":key_capacity})
}
#[test]
fn w79_old_world_drop_and_allocation_diagnosis(){
    let Ok(plan)=std::env::var("KM_STORAGE_PLAN")else{return;};if !plan.contains("w79-ui-drop-diagnosis"){return;}
    let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();let lab=root.join(plan).parent().unwrap().to_owned();
    let source=lab.join("native-01/session/current-world.sqlite");let before=Sha256::digest(std::fs::read(&source).unwrap());
    let db=Connection::open_with_flags(&source,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();let payload:Vec<u8>=db.query_row("SELECT payload FROM current_save WHERE slot=1",[],|r|r.get(0)).unwrap();drop(db);
    let bytes=inflate_save(&payload,MAX_EXPANDED as usize).unwrap();drop(payload);
    for fast in [false,true]{drop(read_world(&bytes,fast));}
    let mut samples=vec![];let mut summaries:Option<Value>=None;
    let cases=[(false,false),(true,true),(true,true),(false,false),(false,true),(true,false)];
    for (old_fast,candidate_fast)in cases{
        let mut old=read_world(&bytes,old_fast);crate::world_clock::hour(&mut old).unwrap();
        let signature=serde_json::to_value(old.summary()).unwrap();if let Some(expected)=&summaries{assert_eq!(expected,&signature);}else{summaries=Some(signature);}
        let inventory=shape(&old);let candidate=read_world(&bytes,candidate_fast);
        let started=Instant::now();drop(old);let ms=started.elapsed().as_secs_f64()*1000.;
        samples.push(json!({"kind":"time","old_fast":old_fast,"candidate_fast":candidate_fast,"drop_ms":ms,"shape":inventory}));drop(candidate);
    }
    for (old_fast,candidate_fast)in [(false,false),(true,true),(false,true),(true,false)]{
        begin_count();let mut old=read_world(&bytes,old_fast);let load_allocations=end_count();
        crate::world_clock::hour(&mut old).unwrap();assert_eq!(serde_json::to_value(old.summary()).unwrap(),*summaries.as_ref().unwrap());
        let inventory=shape(&old);let candidate=read_world(&bytes,candidate_fast);
        begin_count();drop(old);let frees=end_count();
        samples.push(json!({"kind":"counts","old_fast":old_fast,"candidate_fast":candidate_fast,"load_allocator":load_allocations,"drop_allocator":frees,"shape":inventory}));drop(candidate);
    }
    assert!(!COUNT.load(Ordering::Relaxed));assert!(!REFERENCE_ROWS.with(|v|v.get()));
    assert_eq!(Sha256::digest(std::fs::read(&source).unwrap()),before);
    std::fs::write(lab.join("DROP_DIAGNOSIS.json"),serde_json::to_vec_pretty(&json!({"passed":true,"unchanged_input_sha256":format!("{before:x}"),"samples":samples,"scope":"System allocation requests, not Windows committed/RSS memory; pure time samples do not enable counters. Old world advanced one real hour, next candidate retained; no history/UI external owners."})).unwrap()).unwrap();
}
