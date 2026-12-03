use super::*;
use serde_json::json;
fn lab()->std::path::PathBuf{let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();let plan=std::env::var("KM_STORAGE_PLAN").unwrap();assert!(plan.contains("w84-compact-save"));root.join(plan).parent().unwrap().to_owned()}
pub(super) fn fingerprint(w:&GenesisWorld)->String{
    let company:Vec<_>=w.finance.market.companies.iter().map(|c|&c.asset.production.output_mix.0).collect();
    let country:Vec<_>=w.finance.opening.countries.iter().map(|c|c.values.activity.as_ref().map(|a|(&a.economic_profile.sector_focus.0,&a.economic_profile.product_focus.0,&a.trade_partners.0,a.trade_partner_details.iter().map(|(k,v)|(k,&v.0)).collect::<Vec<_>>()))).collect();
    let value=serde_json::to_value((w,RuntimeRef::capture(w),company,country)).unwrap();
    struct Hash(Sha256);impl Write for Hash{fn write(&mut self,b:&[u8])->std::io::Result<usize>{self.0.update(b);Ok(b.len())}fn flush(&mut self)->std::io::Result<()>{Ok(())}}
    let mut h=Hash(Sha256::new());serde_json::to_writer(&mut h,&value).unwrap();format!("{:x}",h.0.finalize())
}
#[test]
fn w84_exact_projection_runtime_and_24_hours(){
    let lab=lab();let source=lab.join("native-before/session/current-world.sqlite");let (w,_)=inspect_readonly(&source).unwrap();
    let before=fingerprint(&w);let legacy=super::super::encode(&w).unwrap();let raw=inflate_save(&legacy,MAX_EXPANDED as usize).unwrap();let mut a=decode_json(&raw).unwrap();drop(raw);drop(legacy);
    let payload=encode(&w).unwrap();assert_eq!(fingerprint(&w),before,"Save must not modify live state");
    let blocks=expand(&payload).unwrap();let mut b=decode(&blocks).unwrap();drop(blocks);drop(payload);drop(w);
    let initial=fingerprint(&a);assert_eq!(initial,fingerprint(&b));
    for _ in 0..24{crate::world_clock::hour(&mut a).unwrap();crate::world_clock::hour(&mut b).unwrap();}
    let next=fingerprint(&a);assert_eq!(next,fingerprint(&b));
    std::fs::write(lab.join("EXACTNESS.json"),serde_json::to_vec_pretty(&json!({"passed":true,"initial_world_runtime_order_sha256":initial,"after24_world_runtime_order_sha256":next,"actual_hours_per_variant":24,"live_state_unmodified":true,"reference":"Original checked JSON save projection including original two-point display tails"})).unwrap()).unwrap();
}
#[test]
fn w84_bounds_corruption_and_float_bits(){
    let mut w=crate::world_start::initialize_genesis(crate::world_config::WorldGenerationConfig{world_id:"w84-guards".into(),..Default::default()}).unwrap();
    let payload=encode(&w).unwrap();let mut guards=0;
    for at in [0,8,12,16,24]{let mut bad=payload.clone();bad[at]^=0xff;assert!(expand(&bad).is_err());guards+=1;}
    let mut bad=payload.clone();bad.push(0);assert!(expand(&bad).is_err());guards+=1;
    assert!(expand(&payload[..payload.len()-1]).is_err());guards+=1;
    let raw=expand(&payload).unwrap();let mut bad=raw.clone();bad[1].push(0xc0);assert!(decode(&bad).is_err());guards+=1;
    let mut bad=raw.clone();bad[2].pop();assert!(decode(&bad).is_err());guards+=1;
    let mut bad=raw.clone();bad[0]=bad[0].windows(1).map(|b|b[0]).collect();bad[0][0]=b'!';assert!(decode(&bad).is_err());guards+=1;
    let mut gz=GzEncoder::new(Vec::new(),Compression::fast());gz.write_all(b"ok").unwrap();let mut gz=gz.finish().unwrap();gz.push(0);assert!(inflate_save_exact(&gz,2).is_err());guards+=1;
    for bad in [vec![0xc1],vec![0xa1,0xff],vec![0xdd,255,255,255,255],vec![0x91;130],vec![0xcb,0x7f,0xf0,0,0,0,0,0,0]]{assert!(binary_guard(&bad).is_err());guards+=1;}
    for v in [0.0,-0.0,f64::MIN_POSITIVE,f64::from_bits(1),f64::from_bits(1.0f64.to_bits()+1),1e200]{
        let mut row=w.finance.market.companies[0].clone();row.asset.kurs=v;row.asset.name="Test Ω 日本 🇩🇪".into();let (p,n)=packed(&vec![row.clone()],true,Compression::fast(),MAX_EXPANDED as usize).unwrap();let rows=companies(&inflate_save_exact(&p,n).unwrap()).unwrap();assert_eq!(rows[0].asset.kurs.to_bits(),v.to_bits());assert_eq!(rows[0].asset.name,row.asset.name);
    }
    w.finance.market.companies[0].asset.kurs=f64::NAN;assert!(encode(&w).is_err());
    let mut count=Count{inner:Vec::new(),n:0,limit:2};assert!(count.write_all(b"bad").is_err());assert!(count.inner.is_empty());
    std::fs::write(lab().join("GUARDS.json"),serde_json::to_vec_pretty(&json!({"passed":true,"malformed_cases":guards,"finite_exact_float_unicode":true,"nonfinite_save_rejected":true,"bounded_writer_before_allocation":true})).unwrap()).unwrap();
}
