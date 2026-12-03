use super::*;

#[test]
fn p49_original_v1_model_validation_corpus() {
    let fixture: Value=serde_json::from_str(include_str!("../tests/fixtures/v1-checkpoint-models.json")).unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let base=&fixture["bases"][case["base"].as_u64().unwrap() as usize];
        let mut features=base["features"].clone();
        for change in case["changes"].as_array().unwrap() {
            let path=change[0].as_array().unwrap();let mut target=&mut features;
            for key in &path[..path.len()-1] {
                target=if let Some(i)=key.as_u64() {&mut target[i as usize]}else{&mut target[key.as_str().unwrap()]};
            }
            let key=path.last().unwrap();
            if let Some(i)=key.as_u64() {target[i as usize]=change[1].clone();}else{target[key.as_str().unwrap()]=change[1].clone();}
        }
        for path in case["deletes"].as_array().unwrap() {
            let path=path.as_array().unwrap();let mut target=&mut features;
            for key in &path[..path.len()-1] {
                target=if let Some(i)=key.as_u64() {&mut target[i as usize]}else{&mut target[key.as_str().unwrap()]};
            }
            target.as_object_mut().unwrap().remove(path.last().unwrap().as_str().unwrap());
        }
        let mut payload=serde_json::to_value(CountryActivity::new(base["country"].as_str().unwrap())).unwrap();
        payload.as_object_mut().unwrap().extend(features.as_object().unwrap().clone());
        let checked=(||->Check {
            let a:CountryActivity=serde_json::from_value(payload).map_err(|e|e.to_string())?;
            let before=serde_json::to_value(&a).unwrap();
            let result=(|| {workforce(&a)?;if let Some(p)=&a.politics {politics(p,date(base["as_of"].as_str().unwrap())?,base["country"].as_str().unwrap())?;}Ok(())})();
            assert_eq!(before,serde_json::to_value(&a).unwrap(),"validation must not repair or mutate models");
            result
        })();
        assert_eq!(checked.is_ok(),case["valid"].as_bool().unwrap(),"{}: Rust={checked:?}; V1={}",case["name"],case["v1_error"]);
    }
}

#[test]
fn p49_global_calendar_and_rust_checkpoint_completeness_are_read_only() {
    let mut w=crate::world_start::initialize_genesis(Default::default()).unwrap();
    let as_of=date("1990-01-01").unwrap();
    let before=serde_json::to_value(&w).unwrap();validate(&w,as_of).unwrap();
    assert_eq!(before,serde_json::to_value(&w).unwrap());
    let original=w.politics_calendar.clone();
    for bad in [serde_json::json!({"next_due":null}),serde_json::json!({"next_due":original["next_due"],"extra":1}),Value::Null] {
        w.politics_calendar=bad;assert!(validate(&w,as_of).is_err());
    }
    for c in &mut w.finance.opening.countries {
        let a=c.values.activity.as_mut().map(|a|a.make_mut()).unwrap();a.workforce=None;a.birth_rate=None;a.death_rate=None;a.politics=None;
    }
    w.politics_calendar=serde_json::json!({"next_due":null});
    assert!(validate(&w,as_of).is_err(),"Rust checkpoints require their already initialized models; no implicit Python import");
}

#[test]
fn p49_existing_mature_checkpoint_is_read_only_compatible() {
    let Ok(path)=std::env::var("KM_P49_MATURE_SOURCE") else {return;};
    let (w,_)=super::super::inspect_readonly(std::path::Path::new(&path)).unwrap();
    assert!(w.daily.trading_days>=365);
    println!("P49 mature checkpoint: {} days",w.daily.trading_days);
}
