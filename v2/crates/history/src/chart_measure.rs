//! Matched read-only chart workload on an existing mature world; no new save.
use super::{memory, probe, stats};
use kocak_engine::{checkpoint, finance_view};
use kocak_history::{generation, runtime::ApplicationSession, store::{HistoryStore, Manifest}};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, time::Instant};
fn error(e: impl std::fmt::Display) -> String { e.to_string() }
fn digest(path: &Path) -> Result<String, String> { Ok(format!("{:x}", Sha256::digest(fs::read(path).map_err(error)?))) }
pub fn run(root: &Path, source: &Path, phase: &str, library: &Path) -> Result<(), String> {
    if !["before", "after", "after-final", "ui"].contains(&phase) { return Err("Unknown chart phase".into()); }
    fs::create_dir_all(root).map_err(error)?;
    let report = root.join(format!("{phase}.json"));
    if report.exists() { return Err("Preserve existing chart measurements".into()); }
    let original = source.join("current-world.sqlite");
    let source_hash = digest(&original)?;
    let (world, metadata) = checkpoint::inspect_readonly(&original)?;
    let mut metadata = metadata.ok_or("Reference history missing")?;
    let source_history = generation::history_directory(source, &metadata)?;
    metadata.as_object_mut().ok_or("Invalid reference")?.remove("directory");
    let manifest: Manifest = serde_json::from_value(metadata).map_err(error)?;
    let history = root.join("history"); fs::create_dir_all(&history).map_err(error)?;
    for p in &manifest.parts {
        if p.file != format!("{}-{}.parquet", p.table, p.sha256) { return Err("Invalid reference part".into()); }
        let target = history.join(&p.file);
        if !target.exists() { fs::hard_link(source_history.join(&p.file), &target).map_err(error)?; }
    }
    let id = world.config.world_id.clone(); let before = probe(&world);
    let mut app = ApplicationSession::new(root.to_owned(), library.to_owned());
    let mut store = HistoryStore::open(&history, library, &root.join("unused-save.sqlite"))?;
    store.restore(manifest.clone(), &id)?; app.world.world = Some(world); app.history = Some(store);
    if phase == "ui" {
        let markets = finance_view::markets(app.investor_world(&id)?, &finance_view::MarketRequest::default());
        let mut details = serde_json::Map::new(); let mut charts = serde_json::Map::new(); let mut previews = serde_json::Map::new();
        for row in markets.rows.iter().take(3) {
            let kind = &row.quote.asset_type; let ticker = &row.quote.ticker;
            details.insert(format!("{kind}:{ticker}"), serde_json::to_value(finance_view::detail(app.investor_world(&id)?, kind, ticker)?).map_err(error)?);
            for range in [132,0] {
                charts.insert(format!("{kind}:{ticker}:{range}:"), serde_json::to_value(app.financial_chart(&id,kind,ticker,range)?).map_err(error)?);
            }
            if row.quote.spot_allowed {
                previews.insert(ticker.clone(), serde_json::to_value(kocak_engine::investor_trading::preview(app.investor_world(&id)?,ticker,"BUY",1.,1)).map_err(error)?);
            }
        }
        let w=app.investor_world(&id)?;
        let output=json!({"countries":kocak_engine::countries::COUNTRIES,"config":kocak_engine::world_config::WorldGenerationConfig::default(),"world":w.summary(),"shell":kocak_engine::shell_view::view(w,&[])?,"markets":markets,"investor":kocak_engine::investor_view::snapshot(w),"overview":{"forex":finance_view::forex(w),"strengths":finance_view::currency_strengths(w),"portfolio":finance_view::portfolio_extra(w),"labels":finance_view::display_labels()},"details":details,"charts":charts,"previews":previews});
        fs::write(root.join("UI_PROBE.json"),serde_json::to_vec(&output).map_err(error)?).map_err(error)?;
        if digest(&original)? != source_hash { return Err("Reference save changed".into()); }
        let proof=json!({"passed":true,"read_only_reference":true,"source_sha256":source_hash,"world_id":id,"exported_instruments":3,"no_save_created":!root.join("unused-save.sqlite").exists()});
        fs::write(report,serde_json::to_vec_pretty(&proof).map_err(error)?).map_err(error)?;println!("{proof}");return Ok(());
    }
    let mut assets = vec![];
    for kind in ["Stock", "Commodity", "Crypto", "Fund", "Index", "Derivative"] {
        let page = finance_view::markets(app.investor_world(&id)?, &finance_view::MarketRequest { kind: kind.into(), ..Default::default() });
        assets.push((kind.to_owned(), page.rows[0].quote.ticker.clone()));
    }
    assets.push(("Bond".into(), app.investor_world(&id)?.finance.bonds.bonds[0].symbol.clone()));
    assets.push(("Forex".into(), finance_view::forex(app.investor_world(&id)?)[0].source_pair.clone()));
    let mut samples = vec![]; let mut expected = serde_json::Map::new();
    for round in 0..2 {
        let mut results = serde_json::Map::new();
        for (kind, ticker) in &assets {
            for range in if kind == "Stock" { vec![0, 132] } else { vec![0] } {
                let key = format!("{kind}:{ticker}:{range}"); let t = Instant::now();
                let result = app.financial_chart(&id, kind, ticker, range)?;
                samples.push(json!({"case":key,"round":round,"ms":t.elapsed().as_secs_f64()*1000.}));
                results.insert(key, serde_json::to_value(result).map_err(error)?);
            }
        }
        for range in [0, 365] {
            let key = format!("country:Ameron:{range}"); let t = Instant::now();
            let result = app.country_charts(&id, "Ameron", range)?;
            samples.push(json!({"case":key,"round":round,"ms":t.elapsed().as_secs_f64()*1000.}));
            results.insert(key, serde_json::to_value(result).map_err(error)?);
        }
        for key in ["global_m2", "global_cpi"] {
            let t = Instant::now(); let result = app.global_detail(&id, key, 0)?;
            samples.push(json!({"case":key,"round":round,"ms":t.elapsed().as_secs_f64()*1000.}));
            results.insert(key.into(), serde_json::to_value(result).map_err(error)?);
        }
        if round == 0 { expected = results; } else if expected != results { return Err("Read-only chart results changed on repetition".into()); }
        println!("{}", json!({"phase":phase,"round":round,"completed_cases":expected.len()}));
    }
    let outputs = root.join("before-output.json");
    if phase == "before" { fs::write(&outputs, serde_json::to_vec(&expected).map_err(error)?).map_err(error)?; }
    else {
        let original: Value = serde_json::from_slice(&fs::read(&outputs).map_err(error)?).map_err(error)?;
        if original != Value::Object(expected) { return Err("Optimized chart values differ from baseline".into()); }
    }
    if probe(app.investor_world(&id)?) != before || root.join("unused-save.sqlite").exists() { return Err("Read-only charts changed the world or created a save".into()); }
    if digest(&original)? != source_hash { return Err("Reference save changed".into()); }
    for p in &manifest.parts { if digest(&source_history.join(&p.file))? != p.sha256 { return Err("Reference Parquet changed".into()); } }
    let times: Vec<_> = samples.iter().map(|v| v["ms"].as_f64().unwrap()).collect();
    let result = json!({"phase":phase,"samples":samples,"latency":stats(&times),"same_results_across_rounds":true,"baseline_results_equal":phase!="before","source_unchanged":true,"source_sha256":source_hash,"parquet_parts":manifest.parts.len(),"world_unchanged":true,"no_save_created":true,"memory":memory(),"method":"Same mature reference, same local access, two rounds of thirteen chart calls including two eight-series country pages; no chart result cache, no new prehistory or save."});
    fs::write(report, serde_json::to_vec_pretty(&result).map_err(error)?).map_err(error)?;
    println!("{}", json!({"phase":phase,"passed":true,"latency":result["latency"]})); Ok(())
}
