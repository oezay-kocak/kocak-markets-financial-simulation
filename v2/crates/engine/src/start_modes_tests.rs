use crate::{
    heterogeneous as h,
    world_config::{WorldGenerationConfig, WorldMode},
    world_start::initialize_genesis,
};
use serde_json::{Value, json};
use std::io::Read;
#[path = "../tests/support/daily.rs"]
#[allow(dead_code)]
mod daily_projection;
pub fn fixture() -> Value {
    let mut bytes = vec![];
    flate2::read::GzDecoder::new(&include_bytes!("../tests/fixtures/v1-start-modes.json.gz")[..])
        .read_to_end(&mut bytes)
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}
#[test]
fn p16_heterogeneous_daily_operation_matches_original() {
    let f=fixture();let mut w=initialize_genesis(WorldGenerationConfig{world_id:"p16-heterogeneous-active".into(),mode:WorldMode::Heterogeneous,..Default::default()}).unwrap();
    for _ in 0..16 {crate::daily::step(&mut w).unwrap();}
    compare(&daily_projection::projection(&w),&f["active"],"heterogeneous-active");
}
#[test]
fn p16_original_checkpoint_display_retention() {
    let f: Value =
        serde_json::from_str(include_str!("../tests/fixtures/v1-checkpoint-display.json")).unwrap();
    let mut actual = f["input"].clone();
    crate::checkpoint::prune_display(&mut actual);
    assert_eq!(actual, f["expected"]);
    let mut w = initialize_genesis(WorldGenerationConfig {
        world_id: "p16-retention".into(),
        ..Default::default()
    })
    .unwrap();
    let activity = w.finance.market.companies[0]
        .asset
        .activity
        .as_mut().map(|a|a.make_mut())
        .unwrap();
    activity.company_input_history =
        serde_json::from_value(f["input"]["nested"]["company_input_history"].clone()).unwrap();
    activity.company_output_history =
        serde_json::from_value(f["input"]["nested"]["company_output_history"].clone()).unwrap();
    w.finance.opening.countries[0]
        .values
        .activity
        .as_mut().map(|a|a.make_mut())
        .unwrap()
        .regional_history = serde_json::from_value(f["input"]["regional_history"].clone()).unwrap();
    let mut expected = serde_json::to_value(&w).unwrap();
    crate::checkpoint::prune_display(&mut expected);
    let bytes = crate::checkpoint::encode(&w).unwrap();
    let mut json = vec![];
    flate2::read::GzDecoder::new(bytes.as_slice())
        .read_to_end(&mut json)
        .unwrap();
    let encoded: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(encoded["world"], expected);
    assert_eq!(
        w.finance.market.companies[0]
            .asset
            .activity
            .as_ref()
            .unwrap()
            .company_input_history["CL"]
            .history
            .len(),
        5
    );
}

#[test]
fn p16_supported_longer_prehistories_reach_daily_operation() {
    for years in [75, 100] {
        let mut w = initialize_genesis(WorldGenerationConfig {
            world_id: format!("p16-{years}"),
            ..Default::default()
        })
        .unwrap();
        let plan =
            crate::prehistory::coarse_history(&mut w, years, 365, |_, _, _, _| Ok(())).unwrap();
        for _ in 0..2 {
            crate::daily::step(&mut w).unwrap();
        }
        assert_eq!(
            crate::daily::today(&w),
            plan.burn_in_start + chrono::Duration::days(2)
        );
        assert_eq!(w.daily.trading_days, 2);
        assert_eq!(
            crate::prehistory::sanity_gate(&w)["passed"],
            true,
            "{years}"
        );
    }
}
pub fn compare(a: &Value, b: &Value, path: &str) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, b) in b {
                compare(
                    a.get(k).unwrap_or_else(|| panic!("Missing {path}.{k}")),
                    b,
                    &format!("{path}.{k}"),
                );
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}");
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                compare(a, b, &format!("{path}[{i}]"));
            }
        }
        (Value::Number(a), Value::Number(b)) => {
            let a = a.as_f64().unwrap();
            let b = b.as_f64().unwrap();
            assert!(
                (a - b).abs() <= 1e-12_f64.max(b.abs() * 1e-12),
                "{path}: {a} != {b}"
            );
        }
        (Value::String(a), Value::String(b)) if a.starts_with('{') && b.starts_with('{') => {
            let a: Value = serde_json::from_str(a).unwrap();
            let b: Value = serde_json::from_str(b).unwrap();
            compare(&a, &b, path);
        }
        (Value::Object(_), Value::String(b)) if b.starts_with('{') => {
            compare(a, &serde_json::from_str::<Value>(b).unwrap(), path);
        }
        _ => assert_eq!(a, b, "{path}"),
    }
}

#[test]
fn p16_full_burn_in_checkpoint_volume() {
    use std::io::Write;
    let mut w=initialize_genesis(WorldGenerationConfig{world_id:"p16-full-memory".into(),..Default::default()}).unwrap();
    let plan=crate::prehistory::coarse_history(&mut w,50,365,|_,_,_,_|Ok(())).unwrap();
    for _ in 0..plan.daily_days {crate::daily::step(&mut w).unwrap();crate::prehistory::record_extreme_tails(&mut w);}
    assert_eq!(crate::daily::today(&w),plan.target);
    assert_eq!(crate::prehistory::sanity_gate(&w)["passed"],true);
    let fast=crate::checkpoint::encode(&w).unwrap();
    let mut json=vec![];flate2::read::GzDecoder::new(fast.as_slice()).read_to_end(&mut json).unwrap();
    let mut encoder=flate2::write::GzEncoder::new(vec![],flate2::Compression::default());encoder.write_all(&json).unwrap();let compact=encoder.finish().unwrap();
    let result=json!({"daily_days":w.daily.trading_days,"date":w.finance.opening.datum,"fast_bytes":fast.len(),"default_bytes":compact.len(),"expanded_bytes":json.len()});
    if let Ok(path)=std::env::var("P16_FULL_CODEC_SAMPLE"){std::fs::write(path,serde_json::to_vec_pretty(&result).unwrap()).unwrap();}
    println!("{result}");
}
#[test]
fn p16_original_coarse_history_and_handoff() {
    use crate::prehistory as p;
    let mut bytes = vec![];
    flate2::read::GzDecoder::new(&include_bytes!("../tests/fixtures/v1-prehistory.json.gz")[..])
        .read_to_end(&mut bytes)
        .unwrap();
    let f: Value = serde_json::from_slice(&bytes).unwrap();
    let start = chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap();
    for c in f["plans"].as_array().unwrap() {
        compare(
            &json!(
                p::build_plan(
                    start,
                    c["years"].as_i64().unwrap() as i32,
                    c["burn"].as_i64().unwrap()
                )
                .unwrap()
            ),
            &c["expected"],
            "plan",
        );
    }
    for c in f["signals"].as_array().unwrap() {
        let when =
            chrono::NaiveDate::parse_from_str(c["when"].as_str().unwrap(), "%Y-%m-%d").unwrap();
        let seed = c["seed"].as_i64().unwrap();
        let key = c["key"].as_str().unwrap();
        compare(
            &json!(p::unit(seed, when, key, "u")),
            &c["unit"],
            "signal-unit",
        );
        compare(
            &json!(p::normal(seed, when, key, 0.01, 0.02)),
            &c["normal"],
            "signal-normal",
        );
    }
    let mut w = initialize_genesis(WorldGenerationConfig {
        world_id: "p16-coarse-proof".into(),
        ..Default::default()
    })
    .unwrap();
    let plan = p::coarse_history(&mut w, 50, 365, |w, b, i, total| {
        assert_eq!(total, f["buckets"].as_array().unwrap().len());
        let expected = &f["buckets"][i - 1];
        assert_eq!(expected["end"], b.end.to_string());
        let values = json!(p::bucket_values(w, b.resolution));
        assert_eq!(
            expected["count"].as_u64().unwrap() as usize,
            values.as_array().unwrap().len()
        );
        if i == 1 {
            compare(&values, &f["first_bucket"], "first-bucket");
        }
        for e in expected["values"].as_array().unwrap() {
            let actual = values
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v[0] == e[0] && v[1] == e[1] && v[2] == e[2])
                .unwrap();
            compare(actual, e, &format!("bucket-{i}"));
        }
        Ok(())
    })
    .unwrap();
    compare(&json!(plan), &f["plan"], "completed-plan");
    let actual = daily_projection::projection(&w);
    compare(&actual, &f["handoff"], "handoff");
    let mut size_before = 0;
    for day in 0..16 {
        crate::daily::step(&mut w).unwrap();
        if day == 0 {
            size_before = crate::checkpoint::encode(&w).unwrap().len();
        }
    }
    let size_after = crate::checkpoint::encode(&w).unwrap().len();
    if let Ok(path) = std::env::var("P16_CODEC_SAMPLE") {
        std::fs::write(path,serde_json::to_vec(&json!({"after_1_daily_bytes":size_before,"after_16_daily_bytes":size_after,"forecast_365_bytes":size_before+size_after.saturating_sub(size_before)*364/15})).unwrap()).unwrap();
    }
    compare(&daily_projection::projection(&w), &f["active"], "active");
    if let Ok(path) = std::env::var("P16_CORE_PROBE") {
        let h = initialize_genesis(WorldGenerationConfig {
            world_id: "p16-heterogeneous".into(),
            mode: WorldMode::Heterogeneous,
            ..Default::default()
        })
        .unwrap();
        let g = initialize_genesis(WorldGenerationConfig {
            world_id: "p16-genesis".into(),
            ..Default::default()
        })
        .unwrap();
        let data = json!({"countries":crate::countries::COUNTRIES,"config":WorldGenerationConfig::default(),"world":null,"start_worlds":{"GENESIS":g.summary(),"HETEROGENEOUS":h.summary()},"investor":crate::investor_view::snapshot(&h)});
        std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    }
}
#[test]
fn p16_original_heterogeneous_budgets_roots_and_world_start() {
    let f = fixture();
    for case in f["budgets"].as_array().unwrap() {
        let weights = serde_json::from_value::<Vec<f64>>(case["weights"].clone()).unwrap();
        let lo = serde_json::from_value::<Vec<i64>>(case["lower"].clone()).unwrap();
        let hi = serde_json::from_value::<Vec<i64>>(case["upper"].clone()).unwrap();
        assert_eq!(
            json!(h::bounded_budget(&weights, &lo, &hi, case["total"].as_i64().unwrap()).unwrap()),
            case["expected"]
        );
    }
    assert!(h::bounded_budget(&[0.0], &[0], &[1], 1).is_err());
    assert!(h::bounded_budget(&[1.0], &[2], &[1], 1).is_err());
    for case in f["roots"].as_array().unwrap() {
        let seed = case["seed"].as_i64().unwrap();
        let r = h::generate(seed).unwrap();
        compare(&json!(r), &case["roots"], "roots");
        assert_eq!(r.population.values().sum::<i64>(), 400_000_000);
        assert_eq!(
            r.company_caps.iter().flat_map(|r| r.2).sum::<i64>(),
            1_280_000_000_000
        );
    }
    for case in f["worlds"].as_array().unwrap() {
        let w = initialize_genesis(WorldGenerationConfig {
            mode: WorldMode::Heterogeneous,
            seed: case["seed"].as_i64().unwrap(),
            ..Default::default()
        })
        .unwrap();
        compare(&w.comparison_snapshot(), &case["world"], "world");
    }
}
