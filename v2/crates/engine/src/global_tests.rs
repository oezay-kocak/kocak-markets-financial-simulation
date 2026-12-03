use crate::{
    finance_chart, global_view as view, world_config::WorldGenerationConfig,
    world_start::initialize_genesis,
};
use serde_json::{Value, json};
fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/v1-global-view.json")).unwrap()
}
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
#[test]
fn p13_original_global_changes_and_display_units() {
    let f = fixture();
    for c in f["changes"].as_array().unwrap() {
        let h: Vec<f64> = serde_json::from_value(c["history"].clone()).unwrap();
        let key = c["key"].as_str().unwrap();
        compare(&json!(view::change(&h, 1, key).unwrap()), &c["daily"]);
        compare(&json!(view::change(&h, 30, key).unwrap()), &c["monthly"]);
    }
    assert!(view::change(&[], 1, "unknown").is_err());
}
#[test]
fn p13_original_global_views_calendar_and_short_report_run_are_read_only() {
    let mut w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let f = fixture();
    for phase in ["genesis", "report"] {
        if phase == "report" {
            for _ in 0..16 {
                crate::daily::step(&mut w).unwrap();
            }
        }
        let before = serde_json::to_vec(&w).unwrap();
        let overview = view::overview(&w);
        assert_eq!(overview.rows.len(), 22);
        assert_eq!(overview.kpis.len(), 6);
        compare(
            &serde_json::to_value(&overview.rows).unwrap(),
            &f[phase]["rows"],
        );
        for expected in f[phase]["details"].as_array().unwrap() {
            let key = expected["key"].as_str().unwrap();
            let d = view::detail(&w, key, 0, None).unwrap();
            let v = &expected["data"];
            assert_eq!(d.name, v["name"].as_str().unwrap());
            compare(&json!(d.daily), &v["aenderung"]);
            let values: Vec<_> = d.chart.points.iter().map(|p| p.value).collect();
            let actual: Vec<_> = v["historie"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p[0].as_f64().unwrap())
                .collect();
            compare(&json!(values), &json!(actual));
            if d.curve {
                assert_eq!(
                    d.chart
                        .points
                        .iter()
                        .map(|p| p.date.as_str())
                        .collect::<Vec<_>>(),
                    vec!["3Y", "5Y", "10Y"]
                );
            }
        }
        let calendar = view::calendar(&w).unwrap();
        assert_eq!(calendar.len(), 80);
        assert!(calendar.iter().all(|r| r.history.is_empty()));
        let expected = f[phase]["calendar"].as_array().unwrap();
        if phase=="report" {assert!(expected.iter().any(|r|!r["actual"].is_null()));}
        for (row, want) in calendar.iter().zip(expected) {
            let full = view::calendar_detail(&w, &row.history_key).unwrap();
            compare(&serde_json::to_value(&full).unwrap(), want);
        }
        assert!(view::detail(&w, "unknown", 132, None).is_err());
        assert!(view::detail(&w, "vix", 13, None).is_err());
        assert!(view::calendar_detail(&w, "unknown").is_err());
        assert_eq!(before, serde_json::to_vec(&w).unwrap());
    }
    // The production provider has priority even when no past archive exists.
    let empty = view::detail(&w, "vix", 132, Some(vec![])).unwrap();
    assert!(empty.fallback);
    assert_eq!(empty.chart.points.len(), 2);
    for c in f["display"].as_array().unwrap() {
        let p = &c["history"][0];
        let v = |k: &str| p[k].as_f64().unwrap();
        let point = finance_chart::ChartPoint {
            date: p["date"].as_str().unwrap().into(),
            value: v("value"),
            open: v("open"),
            high: v("high"),
            low: v("low"),
            close: v("close"),
            ohlc: true,
        };
        let d = view::detail(
            &w,
            c["key"].as_str().unwrap(),
            0,
            Some(vec![point.clone(), point]),
        )
        .unwrap();
        let p = &d.chart.points[0];
        compare(
            &json!({"value":p.value,"open":p.open,"high":p.high,"low":p.low,"close":p.close}),
            &json!({"value":c["expected"][0]["value"],"open":c["expected"][0]["open"],"high":c["expected"][0]["high"],"low":c["expected"][0]["low"],"close":c["expected"][0]["close"]}),
        );
    }
    if let Ok(path) = std::env::var("P13_UI_PROBE") {
        // A calendar line needs two published reports. Advance this RAM-only
        // probe to the second report; no save or additional history archive.
        for _ in 16..47 {crate::daily::step(&mut w).unwrap();}
        let mut details = serde_json::Map::new();
        for m in view::definitions() {
            for range in [0, 22, 132, 264] {
                details.insert(
                    format!("{}:{range}", m.key),
                    serde_json::to_value(view::detail(&w, &m.key, range, None).unwrap()).unwrap(),
                );
            }
        }
        let rows = view::calendar(&w).unwrap();
        let mut calendar_details = serde_json::Map::new();
        for row in &rows {
            calendar_details.insert(
                row.history_key.clone(),
                serde_json::to_value(view::calendar_detail(&w, &row.history_key).unwrap()).unwrap(),
            );
        }
        let data = json!({"countries":crate::countries::COUNTRIES,"config":w.config,"world":w.summary(),"investor":crate::investor_view::snapshot(&w),"macro":crate::country_view::overview(&w),"global":view::overview(&w),"global_details":details,"calendar":rows,"calendar_details":calendar_details});
        std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    }
}
