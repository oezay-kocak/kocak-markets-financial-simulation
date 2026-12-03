//! W83 test-only experiment. Neither format nor reader is a production entry.
use super::*;
use std::{io::{Cursor,Read},path::PathBuf};
use serde_json::{Value,json};
const MAGIC:i32=0x4b4d5054; // KMPT: deliberately rejected by normal save reader.
const FORMAT:i32=1;
fn lab()->PathBuf{
    let p=std::env::var("KM_STORAGE_PLAN").unwrap();assert!(p.contains("w83-compact-prototype"));
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join(p).parent().unwrap().to_owned()
}
fn file_hash(path:&Path)->String{
    let mut f=std::fs::File::open(path).unwrap();let mut h=Sha256::new();let mut b=[0;65536];
    loop{let n=f.read(&mut b).unwrap();if n==0{break;}h.update(&b[..n]);}format!("{:x}",h.finalize())
}
fn pack<T:Serialize>(value:&T)->Result<(Vec<u8>,usize),String>{
    struct Count<W>{inner:W,n:usize}
    impl<W:Write> Write for Count<W>{fn write(&mut self,b:&[u8])->std::io::Result<usize>{let n=self.inner.write(b)?;self.n+=n;Ok(n)}fn flush(&mut self)->std::io::Result<()>{self.inner.flush()}}
    let mut w=Count{inner:GzEncoder::new(Vec::new(),Compression::fast()),n:0};
    value.serialize(&mut rmp_serde::Serializer::new(&mut w).with_struct_map().with_human_readable()).map_err(data_error)?;
    let n=w.n;Ok((w.inner.finish().map_err(data_error)?,n))
}
fn companies(bytes:&[u8])->Result<Vec<crate::companies::ListedCompany>,String>{
    let mut d=rmp_serde::Deserializer::new(Cursor::new(bytes)).with_human_readable();d.set_max_depth(128);
    let v=rows::companies(&mut d).map_err(data_error)?;
    if d.get_ref().position()!=bytes.len()as u64{return Err("Trailing company bytes".into());}Ok(v)
}
fn countries(bytes:&[u8])->Result<Vec<crate::opening::CountryOpening>,String>{
    let mut d=rmp_serde::Deserializer::new(Cursor::new(bytes)).with_human_readable();d.set_max_depth(128);
    let v=rows::countries(&mut d).map_err(data_error)?;
    if d.get_ref().position()!=bytes.len()as u64{return Err("Trailing country bytes".into());}Ok(v)
}
fn decode(rest:&[u8],company:&[u8],country:&[u8])->Result<GenesisWorld,String>{
    // Exactly the existing four-reader ceiling: caller +2 row workers + at
    // most one existing hour helper, no nested full-checkpoint reader pool.
    let (parsed,co,ct)=std::thread::scope(|scope|{
        let a=std::thread::Builder::new().name("prototype-companies".into()).spawn_scoped(scope,||companies(company));
        let b=std::thread::Builder::new().name("prototype-countries".into()).spawn_scoped(scope,||countries(country));
        let parsed={let _clock=ClockReadScope::new();serde_json::from_slice::<OwnedCheckpoint>(rest).map_err(data_error)};
        let co=match a{Ok(h)=>h.join().map_err(|_|"Company worker failed".to_owned()).and_then(|v|v),Err(_)=>companies(company)};
        let ct=match b{Ok(h)=>h.join().map_err(|_|"Country worker failed".to_owned()).and_then(|v|v),Err(_)=>countries(country)};
        (parsed,co,ct)
    });
    let mut p=parsed?;if p.version!=VERSION{return Err("Bad inner version".into());}
    if !p.world.finance.market.companies.is_empty()||!p.world.finance.opening.countries.is_empty(){return Err("Repeated row authority".into());}
    p.world.finance.market.companies=co?;p.world.finance.opening.countries=ct?;
    p.runtime.restore(&mut p.world)?;validate(&mut p.world)?;Ok(p.world)
}
fn load_db(db:&Connection)->Result<(GenesisWorld,Option<Value>),String>{
    let magic:i32=db.pragma_query_value(None,"application_id",|r|r.get(0)).map_err(data_error)?;
    let version:i32=db.pragma_query_value(None,"user_version",|r|r.get(0)).map_err(data_error)?;
    if magic!=MAGIC||version!=FORMAT{return Err("Not a W83 prototype".into());}
    let (id,date,days,nco,nct):(String,String,i64,i64,i64)=db.query_row("SELECT world_id,date,days,companies,countries FROM header WHERE slot=1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(data_error)?;
    let count:i64=db.query_row("SELECT count(*) FROM blocks",[],|r|r.get(0)).map_err(data_error)?;
    if count!=3{return Err("Missing/extra block".into());}
    let mut q=db.prepare("SELECT kind,expanded,checksum,payload FROM blocks ORDER BY kind").map_err(data_error)?;
    let mut rs=q.query([]).map_err(data_error)?;let mut plain=vec![];let(mut compressed,mut expanded)=(0usize,0usize);
    while let Some(r)=rs.next().map_err(data_error)?{
        let kind:i64=r.get(0).map_err(data_error)?;let size:i64=r.get(1).map_err(data_error)?;
        let hash=r.get_ref(2).map_err(data_error)?.as_blob().map_err(data_error)?;
        let payload=r.get_ref(3).map_err(data_error)?.as_blob().map_err(data_error)?;
        if kind!=plain.len()as i64+1||size<0||size as u64>MAX_EXPANDED{return Err("Invalid block header".into());}
        compressed=compressed.checked_add(payload.len()).ok_or("Size overflow")?;
        expanded=expanded.checked_add(size as usize).ok_or("Size overflow")?;
        if compressed>MAX_COMPRESSED||expanded as u64>MAX_EXPANDED||Sha256::digest(payload).as_slice()!=hash{return Err("Bad block size/checksum".into());}
        let bytes=inflate_save(payload,size as usize)?;
        if bytes.len()!=size as usize{return Err("Bad expanded length".into());}plain.push(bytes);
    }
    let mut w=decode(&plain[0],&plain[1],&plain[2])?;
    if w.config.world_id!=id||w.finance.opening.datum!=date||i64::try_from(w.daily.trading_days).ok()!=Some(days)||w.finance.market.companies.len()as i64!=nco||w.finance.opening.countries.len()as i64!=nct{return Err("Header/world mismatch".into());}
    w.daily.running=false;let metadata=history_metadata(db)?.ok_or("Missing history binding")?;Ok((w,Some(metadata)))
}
fn load(path:&Path)->Result<(GenesisWorld,Option<Value>),String>{
    let db=Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY|OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(data_error)?;
    db.execute_batch("BEGIN").map_err(data_error)?;load_db(&db)
}
#[test]
fn w83_prepare(){
    let lab=lab();let source:Value=serde_json::from_slice(&std::fs::read(lab.join("SOURCE.json")).unwrap()).unwrap();
    let path=Path::new(source["path"].as_str().unwrap());assert_eq!(file_hash(path),source["sha256"].as_str().unwrap());
    let reference=lab.join("reference.sqlite");if !reference.exists(){std::fs::copy(path,&reference).unwrap();}assert_eq!(file_hash(&reference),file_hash(path));
    let (w,_)=inspect_readonly(path).unwrap();
    let db=Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let payload:Vec<u8>=db.query_row("SELECT payload FROM current_save WHERE slot=1",[],|r|r.get(0)).unwrap();
    let raw=inflate_save(&payload,MAX_EXPANDED as usize).unwrap();drop(payload);
    #[derive(Deserialize)]struct Co<'a>{#[serde(borrow)]companies:&'a serde_json::value::RawValue}
    #[derive(Deserialize)]struct Ct<'a>{#[serde(borrow)]countries:&'a serde_json::value::RawValue}
    let outer:CheckpointBlocks=serde_json::from_slice(&raw).unwrap();
    let co:Co=serde_json::from_str(outer.world.finance.market.get()).unwrap();
    let ct:Ct=serde_json::from_str(outer.world.finance.opening.get()).unwrap();
    let mut spans=[co.companies,ct.countries].map(|r|((r.get().as_ptr()as usize)-(raw.as_ptr()as usize),r.get().len()));spans.sort_by_key(|v|v.0);
    let mut rest=Vec::with_capacity(raw.len()-spans.iter().map(|s|s.1).sum::<usize>()+4);let mut end=0;
    for (at,len)in spans{assert!(at>=end&&at+len<=raw.len());rest.extend_from_slice(&raw[end..at]);rest.extend_from_slice(b"[]");end=at+len;}rest.extend_from_slice(&raw[end..]);
    let mut gzip=GzEncoder::new(Vec::new(),Compression::fast());gzip.write_all(&rest).unwrap();let body=gzip.finish().unwrap();
    let co=pack(&w.finance.market.companies).unwrap();let ct=pack(&w.finance.opening.countries).unwrap();
    let target=lab.join("compact.sqlite");assert!(!target.exists(),"Keep previous prototype evidence");
    let mut out=Connection::open(&target).unwrap();out.pragma_update(None,"application_id",MAGIC).unwrap();out.pragma_update(None,"user_version",FORMAT).unwrap();
    let tx=out.transaction().unwrap();tx.execute_batch("CREATE TABLE header(slot INTEGER PRIMARY KEY CHECK(slot=1),world_id TEXT NOT NULL,date TEXT NOT NULL,days INTEGER NOT NULL,companies INTEGER NOT NULL,countries INTEGER NOT NULL);CREATE TABLE blocks(kind INTEGER PRIMARY KEY,expanded INTEGER NOT NULL,checksum BLOB NOT NULL,payload BLOB NOT NULL);CREATE TABLE history_binding(slot INTEGER PRIMARY KEY,payload TEXT NOT NULL,checksum BLOB NOT NULL);").unwrap();
    tx.execute("INSERT INTO header VALUES(1,?1,?2,?3,?4,?5)",params![w.config.world_id,w.finance.opening.datum,i64::try_from(w.daily.trading_days).unwrap(),w.finance.market.companies.len()as i64,w.finance.opening.countries.len()as i64]).unwrap();
    let block_sizes:Vec<_>=[(&body,rest.len()),(&co.0,co.1),(&ct.0,ct.1)].iter().enumerate().map(|(i,(payload,expanded))|{
        tx.execute("INSERT INTO blocks VALUES(?1,?2,?3,?4)",params![i as i64+1,*expanded as i64,Sha256::digest(payload).to_vec(),*payload]).unwrap();json!({"kind":i+1,"expanded":expanded,"compressed":payload.len()})
    }).collect();
    let (meta,hash):(String,Vec<u8>)=db.query_row("SELECT payload,checksum FROM history_binding WHERE slot=1",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    tx.execute("INSERT INTO history_binding VALUES(1,?1,?2)",params![meta,hash]).unwrap();tx.commit().unwrap();drop(out);
    assert!(inspect_readonly(&target).is_err(),"Normal application must reject private prototype magic");
    std::fs::write(lab.join("PREPARED.json"),serde_json::to_vec_pretty(&json!({"passed":true,"source_sha256":file_hash(path),"reference_file_bytes":std::fs::metadata(&reference).unwrap().len(),"prototype_file_bytes":std::fs::metadata(&target).unwrap().len(),"original_json_bytes":raw.len(),"rest_json_bytes":rest.len(),"removed_json_array_bytes":spans.iter().map(|s|s.1).sum::<usize>(),"blocks":block_sizes,"four_thread_ceiling":true,"prototype_only":true})).unwrap()).unwrap();
}

fn memory()->Value{
    #[cfg(windows)]{
        #[repr(C)]struct Counters{cb:u32,faults:u32,fields:[usize;8]}
        #[link(name="kernel32")]unsafe extern "system"{fn GetCurrentProcess()->*mut std::ffi::c_void;fn K32GetProcessMemoryInfo(p:*mut std::ffi::c_void,c:*mut Counters,size:u32)->i32;}
        let mut c=Counters{cb:std::mem::size_of::<Counters>()as u32,faults:0,fields:[0;8]};
        // SAFETY: exact Win32 layout and current-process pseudo handle.
        if unsafe{K32GetProcessMemoryInfo(GetCurrentProcess(),&mut c,std::mem::size_of::<Counters>()as u32)}!=0{return json!({"working_set_bytes":c.fields[1],"peak_working_set_bytes":c.fields[0],"commit_bytes":c.fields[6],"peak_commit_bytes":c.fields[7]});}
    }Value::Null
}
#[test]
fn w83_measure_child(){
    let Ok(variant)=std::env::var("KM_W83_VARIANT")else{return;};let lab=lab();let before=memory();let start=Instant::now();
    let (w,metadata)=match variant.as_str(){"reference"=>inspect_readonly(&lab.join("reference.sqlite")),"compact"=>load(&lab.join("compact.sqlite")),_=>panic!("Unknown variant")}.unwrap();
    let ms=start.elapsed().as_secs_f64()*1000.;let after=memory();
    let sample=std::env::var("KM_W83_SAMPLE").unwrap();assert!(sample.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'));
    std::fs::write(lab.join(format!("{sample}.json")),serde_json::to_vec_pretty(&json!({"passed":true,"variant":variant,"load_ms":ms,"memory_before":before,"memory_after":after,"companies":w.finance.market.companies.len(),"countries":w.finance.opening.countries.len(),"step":crate::world_clock::step_id(&w),"history_present":metadata.is_some(),"scope":"Fresh test process, one complete checked Engine checkpoint load; memory sampled before any canonical verification/extra world/next-hour processing. Not full desktop/history-store/UI timing."})).unwrap()).unwrap();
}
fn fingerprint(w:&GenesisWorld)->String{
    // Preserve explicitly ordered maps too: canonical JSON object keys alone
    // would hide insertion order used by production and trade algorithms.
    let company_order:Vec<_>=w.finance.market.companies.iter().map(|c|&c.asset.production.output_mix.0).collect();
    let country_order:Vec<_>=w.finance.opening.countries.iter().map(|c|c.values.activity.as_ref().map(|a|(&a.trade_partners.0,a.trade_partner_details.iter().map(|(k,v)|(k,&v.0)).collect::<Vec<_>>()))).collect();
    let value=serde_json::to_value((w,RuntimeRef::capture(w),company_order,country_order)).unwrap();
    struct Hash(Sha256);impl Write for Hash{fn write(&mut self,b:&[u8])->std::io::Result<usize>{self.0.update(b);Ok(b.len())}fn flush(&mut self)->std::io::Result<()>{Ok(())}}
    let mut h=Hash(Sha256::new());serde_json::to_writer(&mut h,&value).unwrap();format!("{:x}",h.0.finalize())
}
#[test]
fn w83_verify_exact_and_guards(){
    let lab=lab();let(a,am)=inspect_readonly(&lab.join("reference.sqlite")).unwrap();let(b,bm)=load(&lab.join("compact.sqlite")).unwrap();assert_eq!(am,bm);
    let initial=fingerprint(&a);assert_eq!(initial,fingerprint(&b));
    let(mut a,mut b)=(a,b);for _ in 0..24{crate::world_clock::hour(&mut a).unwrap();crate::world_clock::hour(&mut b).unwrap();}
    let next=fingerprint(&a);assert_eq!(next,fingerprint(&b));drop(a);drop(b);
    let mut db=Connection::open(lab.join("compact.sqlite")).unwrap();let mut guards=vec![];
    for sql in ["UPDATE blocks SET checksum=zeroblob(32) WHERE kind=2","DELETE FROM blocks WHERE kind=3","UPDATE blocks SET expanded=expanded+1 WHERE kind=2","UPDATE blocks SET expanded=536870913 WHERE kind=1","UPDATE header SET companies=companies+1","UPDATE header SET world_id='wrong-world'","UPDATE history_binding SET checksum=zeroblob(32)"]{
        let tx=db.transaction().unwrap();tx.execute_batch(sql).unwrap();assert!(load_db(&tx).is_err(),"{sql}");tx.rollback().unwrap();guards.push(sql);
    }
    for trailing in [false,true]{
        let tx=db.transaction().unwrap();let payload:Vec<u8>=tx.query_row("SELECT payload FROM blocks WHERE kind=2",[],|r|r.get(0)).unwrap();
        let n:i64=tx.query_row("SELECT expanded FROM blocks WHERE kind=2",[],|r|r.get(0)).unwrap();
        let mut raw=inflate_save(&payload,MAX_EXPANDED as usize).unwrap();assert_eq!(raw.len()as i64,n);
        if trailing{raw.push(0xc0);}else{raw.truncate(raw.len()-1);}
        let mut gz=GzEncoder::new(Vec::new(),Compression::fast());gz.write_all(&raw).unwrap();let changed=gz.finish().unwrap();
        tx.execute("UPDATE blocks SET expanded=?1,payload=?2,checksum=?3 WHERE kind=2",params![raw.len()as i64,changed,Sha256::digest(&changed).to_vec()]).unwrap();
        assert!(load_db(&tx).is_err());tx.rollback().unwrap();
    }
    let(co,_)=inspect_readonly(&lab.join("reference.sqlite")).unwrap();let mut row=co.finance.market.companies[0].clone();
    for value in [0.0,-0.0,f64::MIN_POSITIVE,f64::from_bits(1),f64::from_bits(1.0f64.to_bits()+1),1e200]{
        row.asset.kurs=value;row.asset.name="Test Ω 日本 🇩🇪".into();let(packed,_)=pack(&vec![row.clone()]).unwrap();let raw=inflate_save(&packed,MAX_EXPANDED as usize).unwrap();let result=companies(&raw).unwrap();assert_eq!(result[0].asset.kurs.to_bits(),value.to_bits());assert_eq!(result[0].asset.name,row.asset.name);
    }
    std::fs::write(lab.join("EXACTNESS.json"),serde_json::to_vec_pretty(&json!({"passed":true,"initial_full_world_runtime_order_sha256":initial,"after24_full_world_runtime_order_sha256":next,"actual_hours_per_variant":24,"history_metadata_equal":true,"negative_zero_subnormal_adjacent_float_and_unicode_exact":true,"guard_cases":guards,"truncated_and_trailing_msgpack_rejected":true,"scope":"Untimed verification in separate process after measurement; full canonical world plus authoritative runtime caches/RNG and explicit ordered company output/trade books. No simulation rule changes, complete production-format adoption or general hostile-input proof."})).unwrap()).unwrap();
}
