use super::*;
use crate::{facts::{Facts, Tables}, store::Manifest};
use kocak_engine::finance_chart::{self, ChartPoint};
use serde_json::json;

fn displayed(points: Vec<SeriesPoint>, range: usize) -> Value {
    let mut recent = vec![ChartPoint { date: "2019-10-27".into(), value: 123., open: 120., high: 125., low: 118., close: 123., ohlc: true }];
    let mut next = recent[0].clone(); next.date = "2019-10-28".into(); next.value = 124.; next.close = 124.; recent.push(next);
    let older = points.into_iter().map(|p| ChartPoint { date:p.date, value:p.value, open:p.open, high:p.high, low:p.low, close:p.close, ohlc:p.resolution!="raw" }).collect();
    serde_json::to_value(finance_chart::chart(finance_chart::merge(older, recent), range).unwrap()).unwrap()
}

#[test]
fn p32_finite_chart_tail_matches_complete_series_and_safe_fallbacks() {
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let plan = workspace.join(std::env::var("KM_STORAGE_PLAN").expect("declare a storage plan"));
    let path = plan.parent().unwrap().join("checks/p32-tail");
    std::fs::create_dir_all(&path).unwrap();
    let library = workspace.join(".cache/duckdb/1.4.4/duckdb.dll");
    let mut store = HistoryStore::open(&path, &library, &path.join("unused.sqlite")).unwrap();
    store.manifest = Manifest { version:1, world_id:"tail".into(), history_id:"test-tail".into(), parts:vec![], last_monthly:None, last_yearly:None, latest:None };
    for year in 1970..1979 {
        store.seed_aggregate_chunk("yearly", year, &[vec![json!("asset_daily"),json!("Stock:A"),json!("price"),json!("price"),json!("yearly"),json!(format!("{year}-01-01")),json!(format!("{year}-12-31")),json!(1.),json!(4.),json!(0.5),json!(3.),json!(2.),json!(0.),json!(1)]]).unwrap();
    }
    let start = parse_date("2019-01-01").unwrap();
    let pending: Vec<_> = (0..300).map(|i| {
        let date = (start + Duration::days(i)).to_string();
        let mut tables = Tables::new();
        tables.insert("asset_daily".into(), vec![vec![json!(date),json!("A"),json!("Stock"),json!("A Ω"),json!("GD"),json!("Test"),json!(0.010000000000000002 + i as f64 * 0.1),json!(0.),json!(1e9),json!(0.),json!(0.),json!("AAA")]]);
        Facts { date, report:false, tables }
    }).collect();
    let floor = parse_date("1970-02-01").unwrap();
    let request = SeriesRequest { table:"asset_daily".into(), key_column:"ticker".into(), key:"Stock:A".into(), value_column:"price".into(), semantic_type:SemanticType::Price, from_date:Some(floor.to_string()), to_date:None, pixel_budget:Some(2000) };
    let duck = store.query_database_for_series(&store.manifest, &pending, &["asset_daily","history_aggregate"], std::slice::from_ref(&request)).unwrap();
    assert!(financial_tail_from(&duck, &request, 264).unwrap().is_some(), "dense window must exercise the optimized path");
    drop(duck);
    for facts in [&pending[..], &pending[..5]] {
        for range in [0,22,132,264] {
            let full = store.series_many_data(std::slice::from_ref(&request), Some(floor), facts).unwrap().remove(0);
            let actual = store.financial_tail_data(&request, floor, facts, range).unwrap();
            assert_eq!(displayed(full,range),displayed(actual,range),"all points, genuine recent OHLC, candles, EMA and return; range {range}, raw {}",facts.len());
        }
    }
    let mut sampled = request.clone(); sampled.pixel_budget=Some(2);
    let full = store.series_many_data(std::slice::from_ref(&sampled),Some(floor),&pending).unwrap().remove(0);
    assert_eq!(displayed(full,22),displayed(store.financial_tail_data(&sampled,floor,&pending,22).unwrap(),22),"pixel sampling must force the complete path");
    let mut duplicates = pending.clone(); duplicates.push(pending[0].clone());
    let duck = store.query_database_for_series(&store.manifest,&duplicates,&["asset_daily","history_aggregate"],std::slice::from_ref(&request)).unwrap();
    assert!(financial_tail_from(&duck,&request,22).unwrap().is_none(),"duplicate dates retain original last-write ordering");
    drop(duck);
    for facts in &pending[..25] { store.record(facts).unwrap(); }
    store.flush().unwrap();
    let old = store.read_snapshot(&["asset_daily","history_aggregate"]).unwrap();
    let original = old.financial_tail(&request,floor,22).unwrap();
    let mut other = pending[24].clone(); other.tables.get_mut("asset_daily").unwrap()[0][1]=json!("B");
    store.record(&other).unwrap(); store.record(&pending[25]).unwrap();
    let current = store.read_snapshot(&["asset_daily","history_aggregate"]).unwrap();
    let expected = store.series_many_data(std::slice::from_ref(&request),Some(floor),&store.pending().unwrap()).unwrap().remove(0);
    assert_eq!(displayed(current.financial_tail(&request,floor,22).unwrap(),22),displayed(expected,22),"cached fragments must apply the complete pending replacement mask");
    for range in [22, 132, 264] {
        let full = store.series_many_data(std::slice::from_ref(&sampled),Some(floor),&store.pending().unwrap()).unwrap().remove(0);
        assert_eq!(displayed(current.financial_tail(&sampled,floor,range).unwrap(),range),displayed(full,range),"selected pending cache preserves the full fallback and pixel rules");
    }
    assert_eq!(displayed(old.financial_tail(&request,floor,22).unwrap(),22),displayed(original.clone(),22),"captured readers retain their exact old day");
    store.flush().unwrap();
    let expected = store.series_many_data(std::slice::from_ref(&request),Some(floor),&[]).unwrap().remove(0);
    let current = store.read_snapshot(&["asset_daily","history_aggregate"]).unwrap();
    assert_eq!(displayed(current.financial_tail(&request,floor,22).unwrap(),22),displayed(expected,22),"publication prewarming must preserve the new file contents");
    let epoch = store.view_cache.stats().epoch;
    store.restore(store.manifest.clone(),"tail").unwrap();
    assert_eq!(store.view_cache.stats().epoch,epoch+1);
    assert_eq!(displayed(old.financial_tail(&request,floor,22).unwrap(),22),displayed(original,22));
    assert_eq!(store.view_cache.stats().entries,0,"an old reader cannot refill a replacement generation's cache");
    assert!(!path.join("unused.sqlite").exists());
}
