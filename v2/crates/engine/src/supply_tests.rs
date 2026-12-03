use crate::{
    supply_view as view, world_config::WorldGenerationConfig, world_start::initialize_genesis,
};
use serde_json::{Value, json};
fn compare(a: &Value, b: &Value) {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            let a = a.as_f64().unwrap();
            let b = b.as_f64().unwrap();
            assert!(
                (a - b).abs() <= 1e-12_f64.max(b.abs() * 1e-12),
                "{a} != {b}"
            );
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().zip(b) {
                compare(a, b);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, b) in b {
                compare(a.get(k).unwrap_or_else(|| panic!("Missing {k}")), b);
            }
        }
        _ => assert_eq!(a, b),
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/v1-supply-trade-view.json")).unwrap()
}
#[test]
fn p14_original_smoothing_thresholds_and_history_precedence() {
    let f = fixture();
    for c in f["smoothing"].as_array().unwrap() {
        let input: Vec<f64> = serde_json::from_value(c["input"].clone()).unwrap();
        let actual = view::smooth(&input);
        compare(&json!(actual), &c["smoothed"]);
        compare(&json!(view::monthly_change(&actual)), &c["change"]);
    }
    let w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let outputs = view::current_outputs(&w);
    let code = &view::rows(&w)[0].code;
    let d = view::detail(&w, code, Some((vec![], vec![])), &outputs).unwrap();
    assert!(d.produced.is_empty() && d.demanded.is_empty());
    assert!(view::detail(&w, "unknown", None, &outputs).is_err());
    assert!(view::trade_map(&w, "unknown").is_err());
    assert_eq!(view::balance(1.0, 0.0), 0.0);
    assert_eq!(view::balance(0.0, 0.5), 0.5);
    for cat in [
        "Finance",
        "Real Estate",
        "Telecommunication",
        "Crypto Network",
        "Dienstleistungen",
    ] {
        assert_eq!(view::product_type(cat), "Service");
    }
    let mut r = view::rows(&w).remove(0);
    r.imbalance = 0.03;
    assert!(!view::matches(&r, "Imbalance", ""));
    r.imbalance = -0.030001;
    assert!(view::matches(&r, "Imbalance", ""));
    assert!(view::matches(
        &r,
        &r.r#type,
        &format!(" {} ", r.code.to_lowercase())
    ));
    assert!(!view::matches(&r, &r.r#type, "no-match"));
}
#[test]
fn p14_original_supply_details_and_all_trade_routes_are_read_only() {
    let mut w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let f = fixture();
    for phase in ["genesis", "report"] {
        if phase == "report" {
            for _ in 0..16 {
                crate::daily::step(&mut w).unwrap();
            }
        }
        let before = serde_json::to_vec(&w).unwrap();
        let rows = view::rows(&w);
        let outputs = view::current_outputs(&w);
        compare(&json!(rows), &f[phase]["rows"]);
        for expected in f[phase]["details"].as_array().unwrap() {
            let code = expected["row"]["code"].as_str().unwrap();
            let d = view::detail(&w, code, None, &outputs).unwrap();
            compare(&json!(d), expected);
        }
        for (code, expected) in f[phase]["maps"].as_object().unwrap() {
            let m = view::trade_map(&w, code).unwrap();
            assert_eq!(m.countries.len(), 20);
            assert!(m.flows.len() <= 32);
            compare(&json!(m), expected);
        }
        assert_eq!(before, serde_json::to_vec(&w).unwrap());
    }
    if let Ok(path) = std::env::var("P14_UI_PROBE") {
        let outputs = view::current_outputs(&w);
        let rows = view::rows(&w);
        let mut details = serde_json::Map::new();
        for r in &rows {
            details.insert(
                r.code.clone(),
                json!(view::detail(&w, &r.code, None, &outputs).unwrap()),
            );
        }
        let mut maps = serde_json::Map::new();
        for (code, _) in view::trade_map(&w, "ALL").unwrap().options {
            maps.insert(code.clone(), json!(view::trade_map(&w, &code).unwrap()));
        }
        let data = json!({"countries":crate::countries::COUNTRIES,"config":w.config,"world":w.summary(),"investor":crate::investor_view::snapshot(&w),"supply":rows,"supply_details":details,"trade_maps":maps});
        std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    }
}
