use super::*;
use std::sync::OnceLock;
fn fixture() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../tests/fixtures/v1-completion-edges.json")).unwrap()
    })
}
#[test]
fn p50_original_shock_decay_stacking_ties_and_retention() {
    for case in fixture()["shocks"].as_array().unwrap() {
        let mut shocks = serde_json::from_value(case["input"].clone()).unwrap();
        let date =
            chrono::NaiveDate::parse_from_str(case["date"].as_str().unwrap(), "%Y-%m-%d").unwrap();
        let actual = crate::events_daily::multiplier(&mut shocks, "supply", "CL", date);
        assert!(
            (actual - case["result"].as_f64().unwrap()).abs() < 1e-14,
            "{}: {actual} != {}",
            case["name"],
            case["result"]
        );
        let expected: Vec<crate::daily_types::Shock> =
            serde_json::from_value(case["retained"].clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&shocks).unwrap(),
            serde_json::to_value(expected).unwrap(),
            "{}",
            case["name"]
        );
    }
}
#[test]
fn p50_original_majority_minority_caretaker_cohabitation_and_ties() {
    for case in fixture()["governments"].as_array().unwrap() {
        let mut p = case["input"].clone();
        form(&mut p);
        assert_eq!(
            json!([
                p["government_ids"],
                p["supporter_ids"],
                p["government_status"],
                p["executive_id"]
            ]),
            case["result"],
            "{}",
            case["name"]
        );
        assert_eq!(
            p["parties"], case["input"]["parties"],
            "temporary ordering must not rewrite the saved party array"
        );
    }
}
#[test]
fn p50_original_creation_of_every_crisis_and_random_continuation() {
    let mut w = crate::world_start::initialize_genesis(Default::default()).unwrap();
    for case in fixture()["events"].as_array().unwrap() {
        w.rng = crate::python_random::PythonRandom::new(case["seed"].as_i64().unwrap());
        w.finance.opening.status.aktives_event = None;
        w.finance.opening.status.news.clear();
        w.daily.event_duration = None;
        w.economic_shocks.clear();
        crate::events_daily::run(&mut w, chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap());
        assert_eq!(
            serde_json::to_value(&w.finance.opening.status.aktives_event).unwrap(),
            case["event"]
        );
        assert_eq!(
            serde_json::to_value(w.daily.event_duration).unwrap(),
            case["duration"]
        );
        assert_eq!(
            serde_json::to_value(&w.economic_shocks).unwrap(),
            case["shocks"]
        );
        assert_eq!(json!(w.finance.opening.status.news), case["news"]);
        assert_eq!(
            json!((0..20).map(|_| w.rng.next_u32()).collect::<Vec<_>>()),
            case["rng_after"]
        );
    }
}
