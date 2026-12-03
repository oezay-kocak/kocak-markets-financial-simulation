use super::*;
#[path = "checkpoint_drop_profile.rs"]
mod drop_profile;
use crate::{
    world_config::WorldGenerationConfig,
    world_start::{WorldSession, initialize_genesis},
};
use std::{
    io::BufRead,
    path::PathBuf,
    process::{Command, Stdio},
};

fn world() -> GenesisWorld {
    initialize_genesis(WorldGenerationConfig {
        world_id: "p09-save-test".into(),
        world_name: "Speichern Î©".into(),
        ..Default::default()
    })
    .unwrap()
}
#[test]
fn w78_row_readers_preserve_original_values_acceptance_and_fallbacks() {
    #[derive(Deserialize)] struct Companies(#[serde(deserialize_with="load_company_json")] Vec<crate::companies::ListedCompany>);
    #[derive(Deserialize)] struct Countries(#[serde(deserialize_with="load_country_json")] Vec<crate::opening::CountryOpening>);
    let mut w=world();
    if w.finance.market.companies[0].asset.activity.is_none() {
        w.finance.market.companies[0].asset.activity=Some(crate::real_state::CompanyActivity::default().into());
    }
    let company=serde_json::to_value(&w.finance.market.companies[0]).unwrap();
    let country=serde_json::to_value(&w.finance.opening.countries[0]).unwrap();
    rows::company_fast(&company["asset"].to_string()).expect("complete company direct reader");
    rows::country_fast(&country["values"].to_string()).expect("complete country direct reader");
    fn check(company:bool, raw:String) {
        if company {
            let old=serde_json::from_str::<Vec<crate::companies::ListedCompany>>(&raw);
            let new={let _mode=RowReadScope::new(rows::usual_numbers(&raw));serde_json::from_str::<Companies>(&raw)}
                .or_else(|_|serde_json::from_str::<Vec<crate::companies::ListedCompany>>(&raw).map(Companies));
            assert_eq!(old.is_ok(),new.is_ok(),"company: {raw}");
            if let (Ok(a),Ok(b))=(old,new){assert_eq!(serde_json::to_vec(&a).unwrap(),serde_json::to_vec(&b.0).unwrap(),"company order/bits: {raw}");}
        } else {
            let old=serde_json::from_str::<Vec<crate::opening::CountryOpening>>(&raw);
            let new={let _mode=RowReadScope::new(rows::usual_numbers(&raw));serde_json::from_str::<Countries>(&raw)}
                .or_else(|_|serde_json::from_str::<Vec<crate::opening::CountryOpening>>(&raw).map(Countries));
            assert_eq!(old.is_ok(),new.is_ok(),"country: {raw}");
            if let (Ok(a),Ok(b))=(old,new){assert_eq!(serde_json::to_vec(&a).unwrap(),serde_json::to_vec(&b.0).unwrap(),"country order/bits: {raw}");}
        }
        assert!(!FAST_ROWS.with(|v|v.get()));
    }
    for (is_company,row,body) in [(true,&company,"asset"),(false,&country,"values")] {
        check(is_company,serde_json::json!([row]).to_string());
        for key in row[body].as_object().unwrap().keys() {
            for action in 0..3 {
                let mut changed=row.clone();
                match action {0=>{changed[body].as_object_mut().unwrap().remove(key);},1=>changed[body][key]=serde_json::Value::Null,_=>changed[body][key]=serde_json::json!({"wrong":[true,"Ω"]})}
                check(is_company,serde_json::json!([changed]).to_string());
            }
        }
        let mut extra=row.clone();extra[body]["unexpected"]=serde_json::json!([1,"Ω",{}]);check(is_company,serde_json::json!([extra]).to_string());
        let raw=row[body].to_string();let key=if is_company{"input_availability"}else{"trade_balance"};
        let duplicate=raw.replacen("{",&format!("{{\"{key}\":0,"),1);
        let row_text=format!("[{{\"{}\":\"Ω\\u0000\",\"{body}\":{duplicate}}}]",if is_company{"ticker"}else{"country"});check(is_company,row_text);
        for number in ["-0.0","5e-324","1.7976931348623157e308","0.010000000000000002","1e999"] {
            let key=if is_company{"kurs"}else{"bip_abs"};let value=&row[body][key].to_string();
            let edited=serde_json::json!([row]).to_string().replace(&format!("\"{key}\":{value}"),&format!("\"{key}\":{number}"));check(is_company,edited);
        }
        for number in ["1e999".to_owned(),"9".repeat(350),format!("{}e99","9".repeat(220)),"1e99".to_owned()] {
            let mut nested=row.clone();
            if is_company {nested[body]["company_output_history"]["W78"]=serde_json::json!({"history":[],"ignored":"W78_NUMBER"});}
            else {nested[body]["economic_profile"]["ignored"]=serde_json::json!("W78_NUMBER");}
            check(is_company,serde_json::json!([nested]).to_string().replace("\"W78_NUMBER\"",&number));
        }
    }
    for raw in ["null","{}","[null]","[42]","[{\"ticker\":\"x\"}]","[", "[]"] {check(true,raw.into());check(false,raw.into());}
    for nulls in [false,true] {
        let mut group=country.clone();
        for key in ["default_probability","sovereign_credit_score","sovereign_rating_pressure","sovereign_rating_target"] {
            if nulls {group["values"][key]=serde_json::Value::Null;}
            else {group["values"].as_object_mut().unwrap().remove(key);}
        }
        check(false,serde_json::json!([group]).to_string());
    }
    // Ordinary serde Value consumers keep the original, non-borrowed path.
    assert!(serde_json::from_value::<Companies>(serde_json::json!([company])).is_ok());
    assert!(serde_json::from_value::<Countries>(serde_json::json!([country])).is_ok());
}
#[test]
fn w78_current_json_rows_exact_and_timed() {
    let Ok(plan)=std::env::var("KM_STORAGE_PLAN")else{return;};if !plan.contains("w78-company-country-read"){return;}
    let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();let lab=root.join(plan).parent().unwrap().to_owned();
    let db=Connection::open_with_flags(lab.join("native-01/session/current-world.sqlite"),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let payload:Vec<u8>=db.query_row("SELECT payload FROM current_save WHERE slot=1",[],|r|r.get(0)).unwrap();drop(db);
    let bytes=inflate_save(&payload,MAX_EXPANDED as usize).unwrap();drop(payload);
    struct Reference(bool);
    impl Drop for Reference{fn drop(&mut self){REFERENCE_ROWS.with(|v|v.set(self.0));}}
    let mut expected=None;let mut samples=vec![];
    for fast in [false,true,true,false] {
        let mode=Reference(REFERENCE_ROWS.with(|v|v.replace(!fast)));
        let start=Instant::now();let parsed=parallel_checkpoint(&bytes).unwrap();let ms=start.elapsed().as_secs_f64()*1000.;drop(mode);
        let canonical=serde_json::to_value((&parsed.world,&parsed.runtime)).unwrap();let hash=format!("{:x}",Sha256::digest(serde_json::to_vec(&canonical).unwrap()));
        if let Some(old)=&expected{assert_eq!(old,&hash);}else{expected=Some(hash);}
        samples.push(serde_json::json!({"fast":fast,"ms":ms}));
    }
    assert!(!REFERENCE_ROWS.with(|v|v.get()));
    std::fs::write(lab.join("JSON_ROWS_COMPARISON.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"samples":samples,"state_runtime_sha256":expected,"expanded_bytes":bytes.len()})).unwrap()).unwrap();
}
#[test]
fn w73_profile_current_checkpoint_and_full_continuation() {
    let Ok(phase)=std::env::var("KM_W73_PHASE") else { return; };
    let workspace=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let plan=workspace.join(std::env::var("KM_STORAGE_PLAN").unwrap());
    let lab=plan.parent().unwrap();
    let source=lab.join("native-01/session/current-world.sqlite");
    let original=Sha256::digest(std::fs::read(&source).unwrap());
    let (mut w,metadata)=inspect_readonly(&source).unwrap();
    fn digest(w:&GenesisWorld)->String {
        // Canonical object order, complete ordinary world serialization and
        // otherwise skipped authoritative caches; retain only the small hash.
        let value=serde_json::to_value((w,RuntimeRef::capture(w))).unwrap();
        format!("{:x}",Sha256::digest(serde_json::to_vec(&value).unwrap()))
    }
    let before=digest(&w);
    for _ in 0..24 {crate::world_clock::hour(&mut w).unwrap();}
    let after=digest(&w);
    let result=serde_json::json!({"before":before,"after_24_hours":after,"history_binding":metadata,"source_sha256":format!("{original:x}")});
    if phase!="before" {
        let reference:serde_json::Value=serde_json::from_slice(&std::fs::read(lab.join("before-state.json")).unwrap()).unwrap();
        assert_eq!(result,reference,"Full world, RNG, runtime caches and24-hour continuation must remain exact");
    }
    assert_eq!(Sha256::digest(std::fs::read(&source).unwrap()),original);
    std::fs::write(lab.join(format!("{phase}-state.json")),serde_json::to_vec_pretty(&result).unwrap()).unwrap();
}
#[test]
fn w76_clock_json_preserves_original_acceptance_and_scope() {
    #[derive(Deserialize)]
    struct Direct { #[serde(default)] clock: Option<crate::world_clock::Clock> }
    #[derive(Deserialize)]
    struct Split { #[serde(default, deserialize_with="load_clock")] clock: Option<crate::world_clock::Clock> }
    let valid=serde_json::to_value(crate::world_clock::Clock::default()).unwrap();
    let mut cases=vec!["{}".to_string(),"{\"clock\":null}".into(),"{\"clock\":42}".into(),serde_json::json!({"clock":valid}).to_string()];
    for field in ["version","hour","step","begun","hours","day","fund_base","nav","receivables","fund_dividends"] {
        let mut missing=valid.clone();missing.as_object_mut().unwrap().remove(field);cases.push(serde_json::json!({"clock":missing}).to_string());
        let mut bad=valid.clone();bad[field]=serde_json::json!("bad");cases.push(serde_json::json!({"clock":bad}).to_string());
    }
    cases.push(format!("{{\"clock\":{},\"clock\":{}}}",valid,valid));
    let mut extra=valid.clone();extra["extra"]=serde_json::json!([1,"x",{}]);cases.push(serde_json::json!({"clock":extra}).to_string());
    let duplicate=valid.to_string().replacen("{","{\"version\":1,",1);cases.push(format!("{{\"clock\":{duplicate}}}"));
    for bytes in cases {
        let direct=serde_json::from_str::<Direct>(&bytes);
        let split={let _scope=ClockReadScope::new();serde_json::from_str::<Split>(&bytes)};
        assert_eq!(direct.is_ok(),split.is_ok(),"{bytes}");
        if let (Ok(a),Ok(b))=(direct,split){assert_eq!(serde_json::to_value(a.clock).unwrap(),serde_json::to_value(b.clock).unwrap());}
        assert!(!SPLIT_CLOCK.with(|v|v.get()));
    }
    // A Value-based consumer remains on the original reader, including after errors.
    assert!(serde_json::from_value::<Split>(serde_json::json!({"clock":valid})).is_ok());
}
#[test]
fn w76_current_json_reader_exact_and_timed() {
    let Ok(plan)=std::env::var("KM_STORAGE_PLAN") else {return;};if !plan.contains("w76-json-read"){return;}
    let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let lab=root.join(plan).parent().unwrap().to_owned();
    let db=Connection::open_with_flags(lab.join("native-01/session/current-world.sqlite"),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let payload:Vec<u8>=db.query_row("SELECT payload FROM current_save WHERE slot=1",[],|r|r.get(0)).unwrap();drop(db);
    let bytes=inflate_save(&payload,MAX_EXPANDED as usize).unwrap();drop(payload);
    let mut reference=None;let mut samples=vec![];
    for fast in [false,true,true,false] {
        let start=Instant::now();let parsed=if fast{parallel_checkpoint(&bytes)}else{w76_reference_checkpoint(&bytes)}.unwrap();let ms=start.elapsed().as_secs_f64()*1000.;
        let value=serde_json::to_value((&parsed.world,&parsed.runtime)).unwrap();let hash=format!("{:x}",Sha256::digest(serde_json::to_vec(&value).unwrap()));
        if let Some(expected)=&reference {assert_eq!(&hash,expected);}else{reference=Some(hash);}
        samples.push(serde_json::json!({"fast":fast,"ms":ms}));
    }
    let blocks:CheckpointBlocks=serde_json::from_slice(&bytes).unwrap();
    let clock=serde_json::from_str::<serde_json::Value>(blocks.world.daily.get()).unwrap()["clock"].to_string();
    let borrowed:ClockBlocks=serde_json::from_str(&clock).unwrap();
    assert!(borrowed.hours.iter().map(|r|r.get().len()).sum::<usize>()>8*1024*1024);
    for index in [0,borrowed.hours.len()-1] {
        let raw=borrowed.hours[index].get();let at=raw.as_ptr() as usize-clock.as_ptr() as usize+raw.find("\"open\":").unwrap()+7;
        let mut bad=clock.clone();bad.insert_str(at,"\"bad\",\"ignored\":");
        #[derive(Deserialize)] struct Probe(#[serde(deserialize_with="load_clock")] Option<crate::world_clock::Clock>);
        let _scope=ClockReadScope::new();assert!(serde_json::from_str::<Probe>(&bad).is_err(),"invalid first/last hour");
    }
    std::fs::write(lab.join("JSON_COMPARISON.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"samples":samples,"state_runtime_sha256":reference,"expanded_bytes":bytes.len(),"malformed_hour_halves_rejected":true})).unwrap()).unwrap();
}
#[test]
fn w75_save_gzip_reader_matches_existing_decoder_and_rejects_damage() {
    fn original(bytes:&[u8],limit:usize)->Result<Vec<u8>,String>{
        let mut out=Vec::new();GzDecoder::new(bytes).take(limit as u64+1).read_to_end(&mut out).map_err(data_error)?;
        if out.len()>limit{return Err("size".into());}Ok(out)
    }
    for size in [0,1,127,65536,65537,230000] {
        let data:Vec<_>=(0..size).map(|i|((i*37)^(i>>4))as u8).collect();
        for level in [Compression::fast(),Compression::default()] {
            let mut encoder=flate2::GzBuilder::new().filename("world.json").comment("current-save").extra([1,2,3,4]).write(Vec::new(),level);
            encoder.write_all(&data).unwrap();let encoded=encoder.finish().unwrap();
            assert_eq!(inflate_save(&encoded,size).unwrap(),original(&encoded,size).unwrap());
            assert_eq!(inflate_save(&encoded,size).unwrap(),data);
            if size>0 {assert!(inflate_save(&encoded,size-1).is_err());}
            for cut in [0,1,9,encoded.len()-1,encoded.len()-8] {assert!(inflate_save(&encoded[..cut],size).is_err(),"truncated {size}:{cut}");}
            for from_end in [8,4] {let mut bad=encoded.clone();let i=bad.len()-from_end;bad[i]^=128;assert!(inflate_save(&bad,size).is_err(),"CRC/ISIZE {size}:{from_end}");}
            let mut two=encoded.clone();two.extend_from_slice(&encoded);assert_eq!(inflate_save(&two,size).unwrap(),original(&two,size).unwrap(),"first gzip member semantics");
            let mut trailing=encoded.clone();trailing.extend_from_slice(b"trailing bytes");assert_eq!(inflate_save(&trailing,size).unwrap(),original(&trailing,size).unwrap());
        }
    }
    for input in [b"".as_slice(),b"not gzip",&[0x1f,0x8b,8,0,0,0,0,0,0,255]] {assert!(inflate_save(input,4096).is_err());}
    let data=vec![7u8;8192];let mut encoder=GzEncoder::new(Vec::new(),Compression::fast());encoder.write_all(&data).unwrap();let encoded=encoder.finish().unwrap();
    assert!(inflate_save(&encoded,4096).unwrap_err().contains("Größe"));
    let mut forged=encoded.clone();let n=forged.len();forged[n-4..].copy_from_slice(&u32::MAX.to_le_bytes());assert!(inflate_save(&forged,16384).is_err());
    let mut zlib=flate2::write::ZlibEncoder::new(Vec::new(),Compression::fast());zlib.write_all(b"test").unwrap();assert!(inflate_save(&zlib.finish().unwrap(),1024).is_err());
}
#[test]
fn w75_current_payload_decode_byte_equality_and_timings() {
    let Ok(plan)=std::env::var("KM_STORAGE_PLAN") else {return;};if !plan.contains("w75-backend-load"){return;}
    let workspace=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();let lab=workspace.join(plan).parent().unwrap().to_owned();
    let db=Connection::open_with_flags(lab.join("native-01/session/current-world.sqlite"),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let payload:Vec<u8>=db.query_row("SELECT payload FROM current_save WHERE slot=1",[],|r|r.get(0)).unwrap();drop(db);
    let mut reference=Vec::new();GzDecoder::new(payload.as_slice()).take(MAX_EXPANDED+1).read_to_end(&mut reference).unwrap();
    let mut samples=vec![];
    for fast in [false,true,true,false] {
        let start=Instant::now();let bytes=if fast {inflate_save(&payload,MAX_EXPANDED as usize).unwrap()}else{let mut out=Vec::with_capacity(reference.len());GzDecoder::new(payload.as_slice()).take(MAX_EXPANDED+1).read_to_end(&mut out).unwrap();out};let ms=start.elapsed().as_secs_f64()*1000.;assert_eq!(bytes,reference);samples.push(serde_json::json!({"fast":fast,"ms":ms}));
    }
    std::fs::write(lab.join("DECOMPRESSION_COMPARISON.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"expanded_bytes":reference.len(),"expanded_sha256":format!("{:x}",Sha256::digest(&reference)),"samples":samples})).unwrap()).unwrap();
}
#[test]
fn w73_parallel_checkpoint_matches_direct_reader_and_rejects_bad_blocks() {
    let w=world();
    let bytes=crate::checkpoint_view::to_vec(&Checkpoint {version:VERSION,world:&w,runtime:RuntimeRef::capture(&w)}).unwrap();
    let mut direct:OwnedCheckpoint=serde_json::from_slice(&bytes).unwrap();
    direct.runtime.restore(&mut direct.world).unwrap();validate(&mut direct.world).unwrap();
    let mut parallel=parallel_checkpoint(&bytes).unwrap();
    parallel.runtime.restore(&mut parallel.world).unwrap();validate(&mut parallel.world).unwrap();
    assert_eq!(serde_json::to_value((&direct.world,RuntimeRef::capture(&direct.world))).unwrap(),serde_json::to_value((&parallel.world,RuntimeRef::capture(&parallel.world))).unwrap());
    let mut value:serde_json::Value=serde_json::from_slice(&bytes).unwrap();
    for field in ["daily","opening","market","bonds","funds"] {
        let mut invalid=value.clone();
        if field=="daily" {invalid["world"]["daily"]=serde_json::json!(42);} else {invalid["world"]["finance"][field]=serde_json::json!(42);}
        assert!(parallel_checkpoint(&serde_json::to_vec(&invalid).unwrap()).is_err(),"{field}");
    }
    value["unexpected"]=serde_json::json!(1);
    assert!(parallel_checkpoint(&serde_json::to_vec(&value).unwrap()).is_err());
    assert!(parallel_checkpoint(br#"{"version":1,"version":1}"#).is_err());
    // A failed worker must not leak state into an ordinary serde Value reader.
    assert!(serde_json::from_value::<OwnedCheckpoint>(serde_json::from_slice(&bytes).unwrap()).is_ok());
}
#[test]
fn p19_wrapped_display_history_save_preserves_live_world_and_v1_tail() {
    let mut w = world();
    let history = &mut w.finance.market.companies[0].asset.activity.as_mut().map(|a|a.make_mut()).unwrap()
        .company_input_history.entry("CL".into()).or_default().history;
    history.clear();
    for i in 0..1300 {
        crate::real_state::append_at(history, i as f64 * 0.125, "01.01.1990");
    }
    let before = history.clone();
    let encoded = encode(&w).unwrap();
    let mut json = Vec::new();
    flate2::read::GzDecoder::new(&encoded[..]).read_to_end(&mut json).unwrap();
    let restored = decode_json(&json).unwrap();
    let live = &w.finance.market.companies[0].asset.activity.as_ref().unwrap()
        .company_input_history["CL"].history;
    let saved = &restored.finance.market.companies[0].asset.activity.as_ref().unwrap()
        .company_input_history["CL"].history;
    assert_eq!(*live, before);
    assert_eq!(live.len(), 900);
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0], before[898]);
    assert_eq!(saved[1], before[899]);
}
fn path(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let mut dir = if let Ok(plan) = std::env::var("KM_STORAGE_PLAN") {
        let plan = root.join(plan);
        plan.parent().unwrap().join("p09-regression-checks")
    } else {
        root.join("target/temporary-labs/p09/20261107-01/checks")
    };
    if let Ok(run) = std::env::var("KM_CHECK_RUN") { dir = dir.join(run); }
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}
#[test]
fn p20_borrowed_checkpoint_matches_original_full_projection_and_failure_isolation() {
    let mut w=world();
    let activity=w.finance.market.companies[0].asset.activity.as_mut().map(|a|a.make_mut()).unwrap();
    let series=&mut activity.company_input_history.entry("CL".into()).or_default().history;
    for i in 0..1300 {crate::real_state::append_at(series,i as f64*0.125,"01.01.1990");}
    let original=serde_json::to_value(&w).unwrap();let mut legacy=original.clone();prune_display(&mut legacy);
    let payload=encode(&w).unwrap();let mut json=Vec::new();
    flate2::read::GzDecoder::new(&payload[..]).read_to_end(&mut json).unwrap();
    let saved:serde_json::Value=serde_json::from_slice(&json).unwrap();
    assert_eq!(saved["world"],legacy);
    assert_eq!(saved["runtime"],serde_json::to_value(Runtime::capture(&w)).unwrap());
    assert_eq!(serde_json::to_value(&w).unwrap(),original);
    w.finance.opening.player.bargeld=f64::NAN;
    let invalid=serde_json::to_value(&w).unwrap();
    assert!(encode(&w).is_err());
    assert_eq!(serde_json::to_value(&w).unwrap(),invalid,"A failed save must not leak the reduced view");
}
fn state(w: &GenesisWorld) -> serde_json::Value {
    let mut v = serde_json::to_value(w).unwrap();
    prune_display(&mut v);
    v["daily"]["running"] = false.into();
    // HashSet has no economic iteration order.
    v["daily"]["retired_companies"]
        .as_array_mut()
        .unwrap()
        .sort_by_key(|x| x.as_str().unwrap().to_owned());
    // Handle numbers are allocated while iterating a HashMap. Their values
    // are not economic state; exact cache preservation is checked separately
    // at the save boundary, then economic outcomes on every resumed day.
    v["daily"]["fund_cache"] = serde_json::Value::Null;
    serde_json::json!({"world":v,"runtime":Runtime::capture(w)})
}

#[test]
fn p09_invested_monthly_continuation_and_bounded_repeated_save() {
    let mut w = world();
    w.finance.opening.datum = "1990-01-30T00:00:00".into();
    let ticker = w.finance.market.companies[0].ticker.clone();
    crate::investor_trading::spot(&mut w, &ticker, 2.0, "BUY").unwrap();
    crate::investor_trading::open_future(&mut w, &ticker, "SHORT", 2, 100.0).unwrap();
    w.finance
        .opening
        .player
        .kredite
        .insert("Ameron".into(), 12.5);
    w.finance.opening.player.anleihen.push(serde_json::from_value(serde_json::json!({
        "nominal":400.0,"zins":0.06,"resttage":3,"zinstage_zaehler":179,"land":"Ameron","typ":"STAAT",
        "laufzeit_tage":3.0,"initial_resttage":3,"description":"Kupon Î©"
    })).unwrap());
    crate::investor_accounting::player_uniform(&mut w, 0.0, 1.0);
    crate::daily::step(&mut w).unwrap();
    let p = path("invested.sqlite");
    w.daily.running = true;
    save(&p, &w).unwrap();
    let mut resumed = WorldSession::default();
    let summary = resumed.load(&p).unwrap();
    assert!(!summary.running);
    assert_state(state(&w), state(resumed.world.as_ref().unwrap()));
    assert_state(
        serde_json::to_value(&w.daily.fund_cache).unwrap(),
        serde_json::to_value(&resumed.world.as_ref().unwrap().daily.fund_cache).unwrap(),
    );
    w.daily.running = false;
    let mut uninterrupted = WorldSession { world: Some(w) };
    for _ in 0..4 {
        let day = uninterrupted.summary().unwrap().trading_days;
        uninterrupted.advance("p09-save-test", day, false).unwrap();
        resumed.advance("p09-save-test", day, false).unwrap();
        assert_state(
            state(uninterrupted.world.as_ref().unwrap()),
            state(resumed.world.as_ref().unwrap()),
        );
    }
    let w = resumed.world.as_ref().unwrap();
    save(&p, w).unwrap();
    let first = std::fs::metadata(&p).unwrap().len();
    for _ in 0..6 {
        save(&p, w).unwrap();
        assert_state(state(w), state(&load(&p).unwrap()));
    }
    let db = Connection::open(&p).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM current_save", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    let last = std::fs::metadata(&p).unwrap().len();
    assert!(last <= first * 2, "unbounded save growth {first} -> {last}");
    assert!(!p.with_extension("sqlite-journal").exists());
    std::fs::write(
        path("repeat_metrics.json"),
        format!("{{\"first_bytes\":{first},\"last_bytes\":{last},\"repetitions\":6}}"),
    )
    .unwrap();
}

#[test]
fn p09_load_errors_preserve_session_and_write_errors_preserve_save() {
    let p = path("errors.sqlite");
    let mut session = WorldSession {
        world: Some(world()),
    };
    session.save("p09-save-test", &p).unwrap();
    let before = state(session.world.as_ref().unwrap());
    assert!(session.load(&path("missing.sqlite")).is_err());
    assert_state(before.clone(), state(session.world.as_ref().unwrap()));
    assert!(session.save("foreign-world", &p).is_err());
    assert!(
        session
            .save("p09-save-test", &path("missing-parent/save.sqlite"))
            .is_err()
    );
    assert_state(before.clone(), state(&load(&p).unwrap()));
    // A real database writer lock causes a failed save, not a false acknowledgement.
    let lock = Connection::open(&p).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(session.save("p09-save-test", &p).is_err());
    lock.execute_batch("ROLLBACK").unwrap();
    assert_state(before.clone(), state(&load(&p).unwrap()));
    let db = Connection::open(&p).unwrap();
    db.pragma_update(None, "user_version", 99).unwrap();
    assert!(session.load(&p).is_err());
    assert!(session.save("p09-save-test", &p).is_err());
    assert_state(before.clone(), state(session.world.as_ref().unwrap()));
    db.pragma_update(None, "user_version", VERSION).unwrap();
    db.execute("UPDATE current_save SET payload=x'0001'", [])
        .unwrap();
    drop(db);
    assert!(session.load(&p).is_err());
    assert_state(before.clone(), state(session.world.as_ref().unwrap()));
    session
        .world
        .as_mut()
        .unwrap()
        .finance
        .opening
        .player
        .bargeld = f64::NAN;
    assert!(
        session
            .save("p09-save-test", &path("nonfinite.sqlite"))
            .is_err()
    );
    let fixture = world();
    let mut payload = serde_json::to_value(Checkpoint {
        version: VERSION,
        world: &fixture,
        runtime: RuntimeRef::capture(&fixture),
    })
    .unwrap();
    payload["world"]["rng"] = serde_json::json!([[0], 900]);
    assert!(decode_json(&serde_json::to_vec(&payload).unwrap()).is_err());
}

#[test]
fn p09_detached_fund_holdings_and_ema_survive_lifecycle() {
    let mut w = world();
    w.finance.opening.datum = "1990-01-14T00:00:00".into();
    let owned = w.finance.market.cryptos[0].ticker.clone();
    crate::investor_trading::spot(&mut w, &owned, 2.0, "BUY").unwrap();
    crate::daily::step(&mut w).unwrap(); // Populate cached object references.
    let retired = w.finance.market.cryptos[0].ticker.clone();
    let a = &mut w.finance.market.cryptos[0].asset;
    a.kurs = 1.0;
    a.historie = vec![(1.0, "01.01.1990".into(), String::new()).into(); 91];
    crate::daily::step(&mut w).unwrap(); // Original monthly shutdown mechanism.
    assert!(!w.finance.market.cryptos.iter().any(|r| r.ticker == retired));
    let cache = serde_json::to_value(&w.daily.fund_cache).unwrap();
    assert!(!cache["detached"].as_object().unwrap().is_empty());
    assert!(
        w.finance.market.companies.iter().any(|r| r
            .asset
            .live
            .as_ref()
            .is_some_and(|v| v.ema20.is_some()))
    );
    let p = path("lifecycle.sqlite");
    save(&p, &w).unwrap();
    let mut resumed = load(&p).unwrap();
    assert_state(
        cache,
        serde_json::to_value(&resumed.daily.fund_cache).unwrap(),
    );
    assert_state(state(&w), state(&resumed));
    for _ in 0..2 {
        crate::daily::step(&mut w).unwrap();
        crate::daily::step(&mut resumed).unwrap();
        assert_state(state(&w), state(&resumed));
    }
}

// A child is held at the actual transaction boundary, then killed by its parent.
// No production environment switch, exception injection, or process-global env edits.
#[test]
fn p09_abort_child() {
    let Ok(dbpath) = std::env::var("KM_P09_CHILD_DB") else {
        return;
    };
    let phase = std::env::var("KM_P09_CHILD_PHASE").unwrap();
    let mut w = load(Path::new(&dbpath)).unwrap();
    crate::daily::step(&mut w).unwrap();
    save_inner(Path::new(&dbpath), &w, |p| {
        if matches!(
            (p, phase.as_str()),
            (SavePhase::BeforeCommit, "before") | (SavePhase::Committed, "after")
        ) {
            println!("P09_READY");
            std::io::stdout().flush().unwrap();
            loop {
                std::thread::park();
            }
        }
    })
    .unwrap();
}

#[test]
fn p09_real_process_abort_before_and_after_commit() {
    let original = world();
    let mut expected = world();
    crate::daily::step(&mut expected).unwrap();
    let mut report = Vec::new();
    for phase in ["before", "after"] {
        let p = path(&format!("abort-{phase}.sqlite"));
        save(&p, &original).unwrap();
        let mut command = Command::new(std::env::current_exe().unwrap());
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let mut child = command
            .args([
                "--exact",
                "checkpoint::tests::p09_abort_child",
                "--nocapture",
            ])
            .env("KM_P09_CHILD_DB", &p)
            .env("KM_P09_CHILD_PHASE", phase)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in std::io::BufReader::new(out).lines() {
                if line.is_ok_and(|v| v == "P09_READY") {
                    let _ = tx.send(());
                    return;
                }
            }
        });
        let ready = rx.recv_timeout(Duration::from_secs(30));
        let journal = p.with_extension("sqlite-journal");
        let journal_bytes = std::fs::metadata(&journal).map_or(0, |m| m.len());
        let kill = child.kill();
        let output = child.wait_with_output().unwrap();
        reader.join().unwrap();
        assert!(
            ready.is_ok(),
            "child not ready: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        kill.unwrap();
        assert!(!output.status.success());
        if phase == "before" {
            assert!(
                journal_bytes > 0,
                "abort must exercise an actual rollback journal"
            );
        } else {
            assert_eq!(journal_bytes, 0);
        }
        let recovered = load(&p).unwrap();
        assert_state(
            state(&recovered),
            state(if phase == "before" {
                &original
            } else {
                &expected
            }),
        );
        // P12: object equality discards map order; explicitly verify the V1
        // selected-country partner labels across both real commit aborts.
        let expected_world = if phase == "before" {
            &original
        } else {
            &expected
        };
        for country in &recovered.finance.opening.countries {
            let got = crate::country_view::detail(&recovered, &country.country).unwrap();
            let want = crate::country_view::detail(expected_world, &country.country).unwrap();
            assert_eq!(
                got.trade.iter().map(|r| &r.partners).collect::<Vec<_>>(),
                want.trade.iter().map(|r| &r.partners).collect::<Vec<_>>()
            );
        }
        report.push(serde_json::json!({"phase":phase,"exit_code":output.status.code(),"journal_bytes_at_kill":journal_bytes,"restored_day":recovered.daily.trading_days,"db_bytes":std::fs::metadata(&p).unwrap().len()}));
    }
    std::fs::write(
        path("abort_metrics.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
}

fn assert_state(a: serde_json::Value, b: serde_json::Value) {
    fn diff(a: &serde_json::Value, b: &serde_json::Value, path: &str) -> Option<String> {
        if a == b {
            return None;
        }
        match (a, b) {
            (serde_json::Value::Object(a), serde_json::Value::Object(b)) => {
                for (k, v) in a {
                    let Some(w) = b.get(k) else {
                        return Some(format!("{path}/{k}: missing"));
                    };
                    if let Some(d) = diff(v, w, &format!("{path}/{k}")) {
                        return Some(d);
                    }
                }
                Some(format!("{path}: object keys differ"))
            }
            (serde_json::Value::Array(a), serde_json::Value::Array(b)) => {
                if a.len() != b.len() {
                    return Some(format!("{path}: lengths {} != {}", a.len(), b.len()));
                }
                a.iter()
                    .zip(b)
                    .enumerate()
                    .find_map(|(i, (a, b))| diff(a, b, &format!("{path}/{i}")))
            }
            _ => Some(format!("{path}: {a} != {b}")),
        }
    }
    if let Some(d) = diff(&a, &b, "") {
        panic!("state mismatch: {d}");
    }
}

// Exact W75 reader retained only as the bounded comparison oracle.
fn w76_reference_checkpoint(bytes: &[u8]) -> Result<OwnedCheckpoint, String> {
    let blocks: CheckpointBlocks<'_> = serde_json::from_slice(bytes).map_err(data_error)?;
    std::thread::scope(|scope| {
        fn worker<'scope, 'env: 'scope, T: serde::de::DeserializeOwned + Send + 'scope>(
            scope: &'scope std::thread::Scope<'scope, 'env>,
            raw: &'scope serde_json::value::RawValue,
        ) -> Result<std::thread::ScopedJoinHandle<'scope, Result<T, serde_json::Error>>, String> {
            std::thread::Builder::new().name("checkpoint-read".into())
                .spawn_scoped(scope, move || serde_json::from_str(raw.get())).map_err(data_error)
        }
        fn join<T>(handle: std::thread::ScopedJoinHandle<'_, Result<T, serde_json::Error>>) -> Result<T, String> {
            handle.join().map_err(|_| "Spielstand konnte nicht vollständig eingelesen werden.".to_string())?.map_err(data_error)
        }
        let daily = worker(scope, blocks.world.daily)?;
        let opening = worker(scope, blocks.world.finance.opening)?;
        let market = worker(scope, blocks.world.finance.market)?;
        // Join every worker even if a different block is invalid. No work or
        // borrowed payload survives this call, and no partial world is exposed.
        let bonds = serde_json::from_str(blocks.world.finance.bonds.get()).map_err(data_error);
        let funds = serde_json::from_str(blocks.world.finance.funds.get()).map_err(data_error);
        let daily = join(daily);
        let opening = join(opening);
        let market = join(market);
        Ok(OwnedCheckpoint {
            version: blocks.version,
            runtime: blocks.runtime,
            world: GenesisWorld {
                generation: blocks.world.generation,
                daily: daily?, config: blocks.world.config,
                finance: crate::finance_opening::FinanceOpening {
                    opening: opening?, market: market?, bonds: bonds?, funds: funds?,
                    fund_universe_complete: blocks.world.finance.fund_universe_complete,
                    fund_runtime_cache_dirty: blocks.world.finance.fund_runtime_cache_dirty,
                },
                derivatives: blocks.world.derivatives,
                market_regime: blocks.world.market_regime,
                market_psychology: blocks.world.market_psychology,
                politics_events: blocks.world.politics_events,
                politics_calendar: blocks.world.politics_calendar,
                economic_shocks: blocks.world.economic_shocks,
                rng: blocks.world.rng,
            },
        })
    })
}
