use crate::{
    country_view as view, world_config::WorldGenerationConfig, world_start::initialize_genesis,
};
use serde_json::{Value, json};
fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/v1-country-view.json")).unwrap()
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
fn p12_original_twelve_days_preserve_macro_and_trade_values() {
    let mut w=initialize_genesis(WorldGenerationConfig::default()).unwrap();let f=fixture();
    for _ in 0..12 {crate::daily::step(&mut w).unwrap();}
    compare(&serde_json::to_value(view::overview(&w)).unwrap(),&f["daily_macro"]);
    for c in f["daily_details"].as_array().unwrap() {
        let d=view::detail(&w,c["region"].as_str().unwrap()).unwrap();
        for (a,b) in d.production.iter().zip(c["tables"]["production"].as_array().unwrap()) {compare(&json!([a.name,a.produced,a.demanded,a.gap]),b);}
        for (a,b) in d.trade.iter().zip(c["tables"]["trade"].as_array().unwrap()) {compare(&json!([a.name,a.exports,a.imports,a.net,a.partners.join(", ")]),b);}
    }
}
#[test]
fn p12_original_macro_countries_tables_and_regional_metrics_are_read_only() {
    let w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let f = fixture();
    let before = serde_json::to_vec(&w).unwrap();
    compare(
        &serde_json::to_value(view::overview(&w)).unwrap(),
        &f["macro"],
    );
    for c in f["details"].as_array().unwrap() {
        let region = c["region"].as_str().unwrap();
        let d = view::detail(&w, region).unwrap();
        assert_eq!(
            d.production.len(),
            c["tables"]["production"].as_array().unwrap().len()
        );
        for (actual, expected) in d
            .production
            .iter()
            .zip(c["tables"]["production"].as_array().unwrap())
        {
            compare(
                &json!([actual.name, actual.produced, actual.demanded, actual.gap]),
                expected,
            );
        }
        assert_eq!(
            d.trade.len(),
            c["tables"]["trade"].as_array().unwrap().len()
        );
        for (actual, expected) in d.trade.iter().zip(c["tables"]["trade"].as_array().unwrap()) {
            compare(
                &json!([
                    actual.name,
                    actual.exports,
                    actual.imports,
                    actual.net,
                    actual.partners.join(", ")
                ]),
                expected,
            );
        }
        assert_eq!(
            d.sectors.len(),
            c["tables"]["sectors"].as_array().unwrap().len()
        );
        for (actual, expected) in d
            .sectors
            .iter()
            .zip(c["tables"]["sectors"].as_array().unwrap())
        {
            compare(
                &json!([
                    actual.name,
                    format!("{:.2}x", actual.focus),
                    actual.capacity,
                    actual.utilization * 100.0,
                    actual.trend * 100.0
                ]),
                expected,
            );
        }
        compare(&d.society, &c["society"]);
        compare(&d.politics, &c["politics"]);
        for metric in c["metrics"].as_array().unwrap() {
            let a = view::regional_detail(
                &w,
                region,
                metric["kind"].as_str().unwrap(),
                metric["code"].as_str().unwrap(),
            )
            .unwrap();
            assert_eq!(a.metrics.len(), 3);
            for (a, b) in a.metrics.iter().zip(metric["metrics"].as_array().unwrap()) {
                compare(
                    &json!({"label":a.label,"value":a.value,"history":a.points.iter().map(|p|p.value).collect::<Vec<_>>(),"color":a.color,"change":a.change}),
                    b,
                );
            }
        }
        assert!(d.production.len() <= 80 && d.trade.len() <= 80);
    }
    assert!(view::detail(&w, "unknown").is_err());
    assert!(view::regional_detail(&w, "Ameron", "trade", "unknown").is_err());
    assert!(view::regional_detail(&w, "Ameron", "unknown", "XAU").is_err());
    assert_eq!(before, serde_json::to_vec(&w).unwrap());
    if let Ok(path) = std::env::var("P12_UI_PROBE") {
        let mut w = w;
        for _ in 0..3 {
            crate::daily::step(&mut w).unwrap();
        }
        let mut details = serde_json::Map::new();
        let mut charts = serde_json::Map::new();
        let mut metrics = serde_json::Map::new();
        for c in &w.finance.opening.countries {
            let region = &c.country;
            let d = view::detail(&w, region).unwrap();
            for range in [365, 1825, 0] {
                charts.insert(
                    format!("{region}:{range}"),
                    serde_json::to_value(
                        view::CHARTS
                            .iter()
                            .map(|s| {
                                view::chart_with_provider(&w, region, s.0, range, vec![]).unwrap()
                            })
                            .collect::<Vec<_>>(),
                    )
                    .unwrap(),
                );
            }
            for kind in ["production", "trade"] {
                let code = if kind == "production" {
                    d.production.first().map(|r| &r.code)
                } else {
                    d.trade.first().map(|r| &r.code)
                };
                if let Some(code) = code {
                    metrics.insert(
                        format!("{region}:{kind}:{code}"),
                        serde_json::to_value(
                            view::regional_detail(&w, region, kind, code).unwrap(),
                        )
                        .unwrap(),
                    );
                }
            }
            details.insert(region.clone(), serde_json::to_value(d).unwrap());
        }
        let data = json!({"countries":crate::countries::COUNTRIES,"config":w.config,"world":w.summary(),"investor":crate::investor_view::snapshot(&w),"macro":view::overview(&w),"details":details,"charts":charts,"metrics":metrics,"observed_society":f["observed_society"],"politics_cases":f["politics_cases"].as_array().unwrap().iter().map(|c|c["expected"].clone()).collect::<Vec<_>>()});
        std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    }
}
#[test]
fn p12_original_society_politics_and_history_fallbacks() {
    let mut w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let f = fixture();
    for c in f["politics_cases"].as_array().unwrap() {
        compare(&view::politics(Some(&c["input"])), &c["expected"]);
    }
    assert_eq!(view::politics(None), json!({}));
    assert_eq!(view::politics(Some(&json!({}))), json!({}));
    for c in f["history_cases"].as_array().unwrap() {
        let a = &mut w.finance.opening.countries[0].values;
        a.inflation = c["current"].as_f64().unwrap();
        let source: Vec<(f64, String, String)> =
            serde_json::from_value(c["fallback_history"].clone()).unwrap();
        w.finance
            .opening
            .macro_history
            .insert("Ameron_INF".into(), source);
        let provider = c["provider"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| view::PlotPoint {
                date: p["date"].as_str().unwrap().into(),
                value: p["value"].as_f64().unwrap(),
            })
            .collect();
        let chart = view::chart_with_provider(
            &w,
            "Ameron",
            "inflation",
            c["range"].as_u64().unwrap() as usize,
            provider,
        )
        .unwrap();
        compare(
            &json!(chart.points.iter().map(|p| p.value).collect::<Vec<_>>()),
            &c["values"],
        );
        if !c["dates"].as_array().unwrap().is_empty() {
            compare(
                &json!(
                    chart
                        .points
                        .iter()
                        .map(|p| p.date.clone())
                        .collect::<Vec<_>>()
                ),
                &c["dates"],
            );
        }
    }
    assert!(view::chart_with_provider(&w, "Ameron", "inflation", 5, vec![]).is_err());
    let m = &mut w.finance.opening.countries[0].values;
    let wf = m.activity.as_mut().map(|a|a.make_mut()).unwrap().workforce.as_mut().unwrap();
    wf.population_interval_years = 0.25;
    wf.population_growth_annualized = -0.02;
    m.population_growth = -0.01;
    let society = view::society(m);
    compare(&society, &f["observed_society"]);
    assert_eq!(view::policy_signal(0.02, 0.05, -0.01), "Behind Curve");
    assert_eq!(view::policy_signal(0.06, 0.04, 0.01), "Tight");
    assert_eq!(view::policy_signal(0.02, 0.01, -0.01), "Easing");
    assert_eq!(view::risk_signal(0.02, -0.01, 0.09), "Recession Risk");
}
