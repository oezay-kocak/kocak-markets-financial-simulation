use crate::{
    shell_view as s, world_config::WorldGenerationConfig, world_start::initialize_genesis,
};
use serde_json::{Value, json};
fn compare(a: &Value, b: &Value, path: &str) {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            let a = a.as_f64().unwrap();
            let b = b.as_f64().unwrap();
            assert!(
                (a - b).abs() <= 1e-12_f64.max(b.abs() * 1e-12),
                "{path}: {a} != {b}"
            );
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, b) in b {
                compare(
                    a.get(k).unwrap_or_else(|| panic!("{path}.{k}")),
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
        _ => assert_eq!(a, b, "{path}"),
    }
}
fn sorted_extras(mut v: Value) -> Value {
    let a = v.as_array_mut().unwrap();
    let split = a
        .iter()
        .position(|x| x["ranked"] == false)
        .unwrap_or(a.len());
    a[split..].sort_by_key(|x| format!("{}:{}", x["asset_type"], x["ticker"]));
    v
}
#[test]
fn p17_original_shell_tape_cash_and_read_only_projection() {
    let f: Value = serde_json::from_str(include_str!("../tests/fixtures/v1-shell.json")).unwrap();
    let mut w = initialize_genesis(WorldGenerationConfig {
        world_id: "p17-shell".into(),
        ..Default::default()
    })
    .unwrap();
    let displayed = vec![("Stock".into(), w.finance.market.companies[0].ticker.clone())];
    for day in 0..=16 {
        if day == 0 || day == 16 {
            let before = serde_json::to_vec(&w).unwrap();
            let actual = s::view(&w, &displayed).unwrap();
            let expected = &f["cases"][if day == 0 { 0 } else { 1 }];
            compare(
                &sorted_extras(json!(actual.tape)),
                &sorted_extras(expected["items"].clone()),
                "tape",
            );
            compare(&json!(actual.cash_gd), &expected["cash"], "cash");
            assert_eq!(before, serde_json::to_vec(&w).unwrap());
        }
        if day < 16 {
            crate::daily::step(&mut w).unwrap();
        }
    }
    let before = serde_json::to_vec(&w).unwrap();
    assert!(s::view(&w, &vec![("Stock".into(), "x".into()); 2049]).is_err());
    assert_eq!(before, serde_json::to_vec(&w).unwrap());
    if let Ok(path) = std::env::var("P17_UI_PROBE") {
        use crate::finance_view as v;
        let page = v::markets(&w, &v::MarketRequest::default());
        let mut details = serde_json::Map::new();
        let mut charts = serde_json::Map::new();
        for row in page.rows.iter().take(3) {
            let q = &row.quote;
            details.insert(
                format!("{}:{}", q.asset_type, q.ticker),
                json!(v::detail(&w, &q.asset_type, &q.ticker).unwrap()),
            );
            charts.insert(
                format!("{}:{}", q.asset_type, q.ticker),
                json!(
                    crate::finance_chart::chart(
                        v::recent_history(&w, &q.asset_type, &q.ticker).unwrap(),
                        0
                    )
                    .unwrap()
                ),
            );
        }
        let calendar = crate::global_view::calendar(&w).unwrap();
        let calendar_details: serde_json::Map<String, Value> = calendar
            .iter()
            .map(|r| {
                (
                    r.history_key.clone(),
                    json!(crate::global_view::calendar_detail(&w, &r.history_key).unwrap()),
                )
            })
            .collect();
        let mut later = w.clone();
        let mut shown: Vec<_> = s::view(&w, &[])
            .unwrap()
            .tape
            .into_iter()
            .map(|r| (r.asset_type, r.ticker))
            .collect();
        let mut continuations = vec![];
        for _ in 0..2 {
            crate::daily::step(&mut later).unwrap();
            let bar = s::view(&later, &shown).unwrap();
            for r in &bar.tape {
                let id = (r.asset_type.clone(), r.ticker.clone());
                if r.ranked && !shown.contains(&id) {
                    shown.push(id);
                }
            }
            continuations.push(json!({"world":later.summary(),"shell":bar}));
        }
        let data = json!({"continuations":continuations,"global":crate::global_view::overview(&w),"calendar":calendar,"calendar_details":calendar_details,"supply":crate::supply_view::rows(&w),"trade_maps":{"ALL":crate::supply_view::trade_map(&w,"ALL").unwrap()},"countries":crate::countries::COUNTRIES,"config":w.config,"world":w.summary(),"shell":s::view(&w,&[]).unwrap(),"investor":crate::investor_view::snapshot(&w),"markets":page,"overview":{"forex":v::forex(&w),"strengths":v::currency_strengths(&w),"labels":v::display_labels(),"portfolio":v::portfolio_extra(&w)},"bonds":v::bonds(&w,&v::BondRequest::default()),"macro":crate::country_view::overview(&w),"details":details,"charts":charts,"news":crate::news_view::overview(&w,"","All Categories","All Priorities")});
        std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    }
    let p = &mut w.finance.opening.player;
    p.forex_depot = [
        ("GD".into(), 100.0),
        ("Ameron".into(), 50.0),
        ("Unknown".into(), -10.0),
    ]
    .into_iter()
    .collect();
    p.bargeld = 25.0;
    w.finance
        .opening
        .waehrungen_staerke
        .insert("Ameron".into(), 4.0);
    w.finance
        .opening
        .commodities
        .iter_mut()
        .find(|r| r.ticker == "XAU")
        .unwrap()
        .asset
        .kurs = 200.0;
    compare(
        &json!(s::view(&w, &[]).unwrap().cash_gd),
        &f["controlled"]["cash"],
        "mixed-cash",
    );
    w.finance
        .opening
        .commodities
        .iter_mut()
        .find(|r| r.ticker == "XAU")
        .unwrap()
        .asset
        .kurs = 0.0;
    compare(
        &json!(s::view(&w, &[]).unwrap().cash_gd),
        &f["controlled"]["zero_gold_cash"],
        "zero-gold",
    );
    let point: crate::daily_types::PricePoint = (10.0, "01.01.1990".into(), String::new()).into();
    let commodity = w.finance.opening.commodities[0].clone();
    w.finance.opening.commodities = [
        ("XAU", 200.0, -4.0, vec![]),
        (
            "ZERO",
            8.0,
            0.0,
            vec![(0.0, String::new(), String::new()).into(); 7],
        ),
        ("UP", 12.0, 0.0, vec![point.clone(); 7]),
    ]
    .into_iter()
    .map(|(ticker, price, change, h)| {
        let mut r = commodity.clone();
        r.ticker = ticker.into();
        r.asset.kurs = price;
        r.asset.aenderung = change;
        r.asset.historie = h;
        r
    })
    .collect();
    w.finance.market.cryptos.truncate(1);
    let k = &mut w.finance.market.cryptos[0];
    k.ticker = "K".into();
    k.asset.kurs = 10.0;
    k.asset.aenderung = 3.0;
    k.asset.historie = vec![point.clone(); 6];
    w.finance.market.companies.truncate(6);
    for (i, r) in w.finance.market.companies.iter_mut().enumerate() {
        r.ticker = format!("S{i}");
        r.asset.kurs = 12.0;
        r.asset.historie = vec![point.clone(); 7];
    }
    let index = w.finance.market.indices[0].clone();
    w.finance.market.indices = (0..1003)
        .map(|i| {
            let mut r = index.clone();
            r.ticker = format!("I{i}");
            r.asset.kurs = 10.0;
            r.asset.aenderung = 0.0;
            r.asset.historie.clear();
            r
        })
        .collect();
    let ids = vec![
        ("Stock".into(), "S5".into()),
        ("Stock".into(), "S5".into()),
        ("Stock".into(), "gone".into()),
        ("Product".into(), "P".into()),
    ];
    compare(
        &sorted_extras(json!(s::view(&w, &ids).unwrap().tape)),
        &sorted_extras(f["controlled"]["items"].clone()),
        "stable-rank-and-limit",
    );
}
