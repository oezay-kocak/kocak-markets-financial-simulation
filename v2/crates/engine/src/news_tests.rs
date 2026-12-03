use crate::{
    news_view as view, world_config::WorldGenerationConfig, world_start::initialize_genesis,
};
use serde_json::{Value, json};
fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/v1-news-view.json")).unwrap()
}
fn compare(a: &Value, b: &Value) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, b) in b {
                compare(a.get(k).unwrap_or_else(|| panic!("Missing {k}")), b);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().zip(b) {
                compare(a, b);
            }
        }
        _ => assert_eq!(a, b),
    }
}
#[test]
fn p15_original_translation_classification_filters_and_visible_order() {
    let f = fixture();
    let raw: Vec<Value> = serde_json::from_value(f["raw"].clone()).unwrap();
    let actual = view::from_raw(&raw, &[], "", "All Categories", "All Priorities");
    compare(&json!(actual), &f["expected"]);
    for filter in f["filters"].as_array().unwrap() {
        let actual = view::from_raw(
            &raw,
            &[],
            filter["query"].as_str().unwrap(),
            filter["category"].as_str().unwrap(),
            filter["priority"].as_str().unwrap(),
        );
        compare(&json!(actual.visible), &filter["visible"]);
        assert_eq!(actual.kpis.len(), 6);
        assert_eq!(actual.kpis[0].1, raw.len());
    }
    for merge in f["merges"].as_array().unwrap() {
        let world: Vec<Value> = serde_json::from_value(merge["world"].clone()).unwrap();
        let player: Vec<Value> = serde_json::from_value(merge["player"].clone()).unwrap();
        compare(
            &json!(view::visible_raw(&world, &player)),
            &merge["expected"],
        );
    }
    let empty = view::from_raw(&[], &[], "query", "vanished category", "All Priorities");
    assert!(empty.rows.is_empty() && empty.visible.is_empty());
    assert_eq!(empty.category, "All Categories");
    assert!(empty.kpis.iter().all(|(_, v)| *v == 0));
    assert!(
        view::from_raw(
            &[json!(["date", "incomplete"])],
            &[],
            "",
            "All Categories",
            "All Priorities"
        )
        .rows
        .is_empty()
    );
}
#[test]
fn p15_original_genesis_and_report_news_are_read_only() {
    let f = fixture();
    let mut w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    for phase in ["genesis", "report"] {
        if phase == "report" {
            for _ in 0..16 {
                crate::daily::step(&mut w).unwrap();
            }
        }
        let before = serde_json::to_vec(&w).unwrap();
        let actual = view::overview(&w, "", "All Categories", "All Priorities");
        compare(&json!(actual), &f[phase]);
        compare(
            &json!(view::visible_raw(
                &w.finance.opening.status.news,
                &w.daily.player_news
            )),
            &f[format!("{phase}_raw")],
        );
        assert_eq!(before, serde_json::to_vec(&w).unwrap());
    }
    if let Ok(path) = std::env::var("P15_UI_PROBE") {
        let mut calendar_details = serde_json::Map::new();
        let calendar = crate::global_view::calendar(&w).unwrap();
        for row in &calendar {
            calendar_details.insert(
                row.history_key.clone(),
                json!(crate::global_view::calendar_detail(&w, &row.history_key).unwrap()),
            );
        }
        let bodies = [
            ("MARGIN CALL: Dein Nettovermögen ist aufgebraucht.", "ROT"),
            ("GEOPOLITISCHER KONFLIKT", "ROT"),
            ("ZENTRALBANK-ENTSCHEID", "ZENTRALBANK"),
            ("RECOVERY stabilizing", "POSITIVE"),
            ("Nothing  happens   yet", "WEISS"),
            ("IPO", "POSITIVE"),
        ];
        let raw: Vec<_> = bodies
            .iter()
            .map(|(body, category)| json!(["17.01.1990", body, category]))
            .collect();
        let data = json!({"countries":crate::countries::COUNTRIES,"config":w.config,"world":w.summary(),"investor":crate::investor_view::snapshot(&w),"news":view::overview(&w,"","All Categories","All Priorities"),"news_scenario":view::from_raw(&raw,&[],"","All Categories","All Priorities"),"news_empty":view::from_raw(&[],&[],"","All Categories","All Priorities"),"calendar":calendar,"calendar_details":calendar_details});
        std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    }
}
