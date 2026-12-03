use super::*;
fn fingerprint(w:&GenesisWorld)->String{
    let company:Vec<_>=w.finance.market.companies.iter().map(|c|&c.asset.production.output_mix.0).collect();
    let countries:Vec<_>=w.finance.opening.countries.iter().map(|c|c.values.activity.as_ref().map(|a|(&a.economic_profile.sector_focus.0,&a.economic_profile.product_focus.0,&a.trade_partners.0,a.trade_partner_details.iter().map(|(k,v)|(k,&v.0)).collect::<Vec<_>>()))).collect();
    let value=serde_json::to_value((w,RuntimeRef::capture(w),company,countries)).unwrap();let bytes=serde_json::to_vec(&value).unwrap();format!("{:x}",Sha256::digest(bytes))
}
#[test]
fn w88_prepared_checkpoint_exact_payload_runtime_rng_and_24_hours(){
    let plan=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join(std::env::var("KM_STORAGE_PLAN").unwrap());assert!(plan.to_string_lossy().contains("w88-save-overlap"));let lab=plan.parent().unwrap();
    let(w,_)=inspect_readonly(&lab.join("native-01/session/current-world.sqlite")).unwrap();let initial_live=fingerprint(&w);
    let old=compact::encode(&w).unwrap();let prepared=prepare(&w).unwrap();assert_eq!(old,prepared.payload);assert_eq!(initial_live,fingerprint(&w));
    let blocks=compact::expand(&old).unwrap();let mut a=compact::decode(&blocks).unwrap();drop(blocks);let blocks=compact::expand(&prepared.payload).unwrap();let mut b=compact::decode(&blocks).unwrap();drop(blocks);drop(prepared);drop(w);drop(old);
    let initial=fingerprint(&a);assert_eq!(initial,fingerprint(&b));for _ in 0..24{crate::world_clock::hour(&mut a).unwrap();crate::world_clock::hour(&mut b).unwrap();}let continued=fingerprint(&a);assert_eq!(continued,fingerprint(&b));
    std::fs::write(lab.join("EXACTNESS.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"same_validated_payload_bytes":true,"world_runtime_rng_order_initial":initial,"after24_hours":continued,"live_world_unchanged":true})).unwrap()).unwrap();
}
