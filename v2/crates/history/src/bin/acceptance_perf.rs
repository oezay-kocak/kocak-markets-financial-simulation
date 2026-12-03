//! Bounded, opt-in headless acceptance measurements; never opens user saves.
#[path = "../persistence_measure.rs"]
mod persistence_measure;
#[path = "../chart_measure.rs"]
mod chart_measure;
#[path = "../daily_measure.rs"]
mod daily_measure;
use chrono::Datelike;
use kocak_engine::{
    daily, finance_view,
    history::SemanticType,
    investor_trading as trade,
    world_config::{WorldGenerationConfig, WorldMode},
    world_start::{GenesisWorld, initialize_genesis},
};
use kocak_history::{
    generation::{self, Request},
    runtime::ApplicationSession,
    series::SeriesRequest,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, time::Instant};
fn stats(v: &[f64]) -> Value {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    if v.is_empty() {
        return json!({"count":0});
    }
    json!({"count":v.len(),"mean_ms":v.iter().sum::<f64>()/v.len()as f64,"median_ms":v[v.len()/2],"p95_ms":v[((v.len()as f64*0.95).ceil()as usize).saturating_sub(1)],"max_ms":v[v.len()-1],"total_ms":v.iter().sum::<f64>()})
}
fn memory() -> Value {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Counters {
            cb: u32,
            faults: u32,
            fields: [usize; 8],
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn K32GetProcessMemoryInfo(
                p: *mut std::ffi::c_void,
                c: *mut Counters,
                size: u32,
            ) -> i32;
        }
        let mut c = Counters {
            cb: std::mem::size_of::<Counters>() as u32,
            faults: 0,
            fields: [0; 8],
        };
        // SAFETY: current-process pseudo handle and initialized, exact Win32 layout.
        if unsafe {
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut c,
                std::mem::size_of::<Counters>() as u32,
            )
        } != 0
        {
            return json!({"peak_working_set_bytes":c.fields[0],"working_set_bytes":c.fields[1],"commit_bytes":c.fields[6],"peak_commit_bytes":c.fields[7]});
        }
    }
    json!(null)
}
fn file_bytes(root: &Path) -> u64 {
    fs::read_dir(root)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| {
            let m = e.metadata().unwrap();
            if m.is_dir() {
                file_bytes(&e.path())
            } else {
                m.len()
            }
        })
        .sum()
}
fn probe(w: &GenesisWorld) -> Value {
    json!({"world":w.summary(),"rng":w.rng,"investor":kocak_engine::investor_view::snapshot(w),"companies":w.finance.market.companies.iter().map(|r|json!([r.ticker,r.asset.kurs,r.asset.cash_reserves,r.asset.debt,r.asset.free_cash_flow,r.asset.revenue,r.asset.rating])).collect::<Vec<_>>(),"macro":kocak_engine::country_view::overview(w),"funds":w.finance.funds.iter().map(|r|json!([r.ticker,r.asset.kurs,r.asset.aum])).collect::<Vec<_>>()})
}
fn core(day_count: usize) -> Result<Value, String> {
    let start = Instant::now();
    let mut w = initialize_genesis(WorldGenerationConfig {
        world_id: "p18-core-perf".into(),
        ..Default::default()
    })?;
    let init = start.elapsed().as_secs_f64() * 1000.;
    let mut days = vec![];
    let mut monthly = vec![];
    let mut monthend = vec![];
    let mut annual = vec![];
    let mut phases: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut milestones = vec![];
    let mut matched_800_world = Value::Null;
    for i in 0..day_count {
        let date = daily::today(&w);
        let started = Instant::now();
        daily::step(&mut w)?;
        let elapsed = started.elapsed().as_secs_f64() * 1000.;
        days.push(elapsed);
        if date.day() == 15 {
            monthly.push(elapsed);
        }
        if date.succ_opt().unwrap().month() != date.month() {
            monthend.push(elapsed);
        }
        if date.month() == 1 && date.day() == 3 {
            annual.push(elapsed);
        }
        if i+1 == 800 { matched_800_world = json!(w.summary()); }
        for (name, ms) in &w.daily.phase_timings {
            phases.entry(name.clone()).or_default().push(*ms);
        }
        if [1, 65, 365, 730, 800, 900, 1000, 1200].contains(&(i + 1)) {
            let points: usize = w
                .finance
                .market
                .companies
                .iter()
                .map(|r| r.asset.historie.len())
                .sum();
            let observed_memory = memory();
            let shape = daily_measure::shape(&w);
            let full_state_sha256 = if [65,800,1200].contains(&(i+1)) { Some(daily_measure::fingerprint(&w)) } else { None };
            milestones.push(json!({"day":i+1,"date":w.finance.opening.datum,"memory":observed_memory,"company_price_points":points,"shape":shape,"full_state_sha256":full_state_sha256}));
            println!(
                "{}",
                json!({"stage":"core","day":i+1,"mean_ms":days.iter().sum::<f64>()/days.len()as f64})
            );
        }
    }
    Ok(
        json!({"seed":1729,"days":day_count,"initialization_ms":init,"first_65_days":stats(&days[..65]),"all_days":stats(&days),"matched_first_800_days":stats(&days[..800]),"last_65_days":stats(&days[days.len()-65..]),"monthly_report_days":stats(&monthly),"month_end_days":stats(&monthend),"annual_issue_days":stats(&annual),"phases":phases.into_iter().map(|(k,v)|(k,stats(&v))).collect::<BTreeMap<_,_>>(),"milestones":milestones,"final_world":w.summary(),"matched_800_world":matched_800_world,"memory":memory()}),
    )
}
fn archive(root: &Path, library: &Path) -> Result<Value, String> {
    let bundle = root.join("world");
    let config = WorldGenerationConfig {
        mode: WorldMode::Established,
        prehistory_years: 50,
        world_id: "p18-archive-perf".into(),
        world_name: "P18 measured world".into(),
        ..Default::default()
    };
    let mut progress = vec![];
    let start = Instant::now();
    let entry = generation::generate(
        &Request {
            bundle: bundle.clone(),
            library: library.to_owned(),
            config,
            burn_in_days: 365,
        },
        |p| {
            if p.stage != "coarse_history" || p.completed % 60 == 0 {
                println!(
                    "{}",
                    json!({"stage":p.stage,"completed":p.completed,"elapsed_seconds":p.elapsed_seconds})
                );
            }
            progress.push(json!(p));
            Ok(())
        },
    )?;
    let generation_ms = start.elapsed().as_secs_f64() * 1000.;
    let mut app = ApplicationSession::new(bundle.clone(), library.to_owned());
    let start = Instant::now();
    app.load()?;
    let load_ms = start.elapsed().as_secs_f64() * 1000.;
    let id = entry.world_id.clone();
    let mut queries = vec![];
    let mut query_counts = vec![];
    for kind in [
        "Stock",
        "Commodity",
        "Crypto",
        "Fund",
        "Index",
        "Derivative",
    ] {
        let page = finance_view::markets(
            app.investor_world(&id)?,
            &finance_view::MarketRequest {
                kind: kind.into(),
                ..Default::default()
            },
        );
        let ticker = page.rows[0].quote.ticker.clone();
        let t = Instant::now();
        let chart = app.financial_chart(&id, kind, &ticker, 0)?;
        queries.push(t.elapsed().as_secs_f64() * 1000.);
        query_counts.push(json!({"kind":kind,"points":chart.points.len()}));
    }
    let symbol = app.investor_world(&id)?.finance.bonds.bonds[0]
        .symbol
        .clone();
    let t = Instant::now();
    let bond = app.financial_chart(&id, "Bond", &symbol, 0)?;
    queries.push(t.elapsed().as_secs_f64() * 1000.);
    query_counts.push(json!({"kind":"Bond","points":bond.points.len()}));
    let request = SeriesRequest {
        table: "portfolio_daily".into(),
        key_column: "date".into(),
        key: "WORLD".into(),
        value_column: "net_worth".into(),
        semantic_type: SemanticType::Level,
        from_date: None,
        to_date: None,
        pixel_budget: Some(1200),
    };
    for _ in 0..5 {
        let t = Instant::now();
        let rows = app.history_series(&id, &request)?;
        if rows.len() > 1200 {
            return Err("Unbounded history".into());
        }
        queries.push(t.elapsed().as_secs_f64() * 1000.);
    }
    let ticker = app
        .investor_world(&id)?
        .finance
        .market
        .companies
        .iter()
        .find(|r| {
            trade::preview(app.investor_world(&id).unwrap(), &r.ticker, "BUY", 1., 1)
                .validation
                .is_valid
        })
        .ok_or("No affordable stock")?
        .ticker
        .clone();
    app.investor_order(
        &id,
        trade::InvestorOrder::Spot {
            ticker,
            side: "BUY".into(),
            quantity: 1.,
        },
    )?;
    let mut active = vec![];
    for _ in 0..3 {
        let day = app.summary().unwrap().trading_days;
        let t = Instant::now();
        app.advance(&id, day, false)?;
        active.push(t.elapsed().as_secs_f64() * 1000.);
    }
    let t = Instant::now();
    app.save(&id)?;
    let save_ms = t.elapsed().as_secs_f64() * 1000.;
    let day = app.summary().unwrap().trading_days;
    app.advance(&id, day, false)?;
    let expected = probe(app.investor_world(&id)?);
    drop(app);
    let mut app = ApplicationSession::new(bundle.clone(), library.to_owned());
    let t = Instant::now();
    let restored = app.load()?;
    let reload_ms = t.elapsed().as_secs_f64() * 1000.;
    app.advance(&id, restored.trading_days, false)?;
    if expected != probe(app.investor_world(&id)?) {
        return Err("Release archived save/resume continuation differs".into());
    }
    let manifest = &app.history.as_ref().unwrap().manifest;
    let parts = manifest.parts.len();
    let manifest_bytes: u64 = manifest.parts.iter().map(|p| p.bytes).sum();
    Ok(
        json!({"entry":entry,"generation_ms":generation_ms,"progress":progress,"initial_load_ms":load_ms,"save_ms":save_ms,"reload_ms":reload_ms,"active_days_including_history":stats(&active),"query_latency":stats(&queries),"query_counts":query_counts,"save_resume_exact":true,"history_parts":parts,"manifest_bytes":manifest_bytes,"folder_bytes":file_bytes(&bundle),"checkpoint_bytes":fs::metadata(bundle.join("current-world.sqlite")).map_err(|e|e.to_string())?.len(),"memory":memory()}),
    )
}

// Same archived corpus without copying it: immutable content-addressed Parquet
// files are hard-linked into this run; all SQLite writes target the new root.
fn archive_reference(root: &Path, library: &Path, source: &Path) -> Result<Value, String> {
    use kocak_engine::checkpoint;
    use kocak_history::store::{HistoryStore, Manifest};
    use sha2::{Digest, Sha256};
    let original_save = source.join("current-world.sqlite");
    let original_hash = format!("{:x}", Sha256::digest(fs::read(&original_save).map_err(|e|e.to_string())?));
    let t = Instant::now();
    let (world, metadata) = checkpoint::inspect_readonly(&original_save)?;
    let load_ms = t.elapsed().as_secs_f64()*1000.;
    let mut metadata = metadata.ok_or("Reference has no analytical history")?;
    let source_history = generation::history_directory(source, &metadata)?;
    metadata.as_object_mut().ok_or("Invalid reference metadata")?.remove("directory");
    let manifest: Manifest = serde_json::from_value(metadata).map_err(|e|e.to_string())?;
    let bundle=root.join("world"); let history=bundle.join("history");
    if bundle.exists() { return Err("Reference output already exists".into()); }
    fs::create_dir_all(&history).map_err(|e|e.to_string())?;
    for part in &manifest.parts {
        if part.file != format!("{}-{}.parquet",part.table,part.sha256) {return Err("Invalid reference part".into());}
        let destination=history.join(&part.file);
        if !destination.exists() { fs::hard_link(source_history.join(&part.file),destination).map_err(|e|e.to_string())?; }
    }
    let id=world.config.world_id.clone();
    let mut app=ApplicationSession::new(bundle.clone(),library.to_owned());
    let mut store=HistoryStore::open(&history,library,&bundle.join("current-world.sqlite"))?;
    store.restore(manifest.clone(),&id)?;
    app.world.world=Some(world);app.history=Some(store);
    let mut queries=vec![];let mut query_counts=vec![];
    for kind in ["Stock","Commodity","Crypto","Fund","Index","Derivative"] {
        let page=finance_view::markets(app.investor_world(&id)?,&finance_view::MarketRequest{kind:kind.into(),..Default::default()});
        let ticker=page.rows[0].quote.ticker.clone();let t=Instant::now();
        let chart=app.financial_chart(&id,kind,&ticker,0)?;queries.push(t.elapsed().as_secs_f64()*1000.);
        query_counts.push(json!({"kind":kind,"points":chart.points.len()}));
    }
    let symbol=app.investor_world(&id)?.finance.bonds.bonds[0].symbol.clone();let t=Instant::now();
    let chart=app.financial_chart(&id,"Bond",&symbol,0)?;queries.push(t.elapsed().as_secs_f64()*1000.);
    query_counts.push(json!({"kind":"Bond","points":chart.points.len()}));
    let request=SeriesRequest{table:"portfolio_daily".into(),key_column:"date".into(),key:"WORLD".into(),value_column:"net_worth".into(),semantic_type:SemanticType::Level,from_date:None,to_date:None,pixel_budget:Some(1200)};
    for _ in 0..5 {let t=Instant::now();let points=app.history_series(&id,&request)?;if points.len()>1200{return Err("Unbounded history".into());}queries.push(t.elapsed().as_secs_f64()*1000.);}
    // Compare the complete serialized original world to its saved restoration,
    // apart from the exact V1 display pruning already covered by checkpoint tests.
    let before=probe(app.investor_world(&id)?);
    let t=Instant::now();app.save(&id)?;let save_ms=t.elapsed().as_secs_f64()*1000.;
    let day=app.summary().unwrap().trading_days;app.advance(&id,day,false)?;
    let expected=probe(app.investor_world(&id)?);drop(app);
    let mut app=ApplicationSession::new(bundle.clone(),library.to_owned());let t=Instant::now();
    let restored=app.load()?;let reload_ms=t.elapsed().as_secs_f64()*1000.;
    if before!=probe(app.investor_world(&id)?){return Err("Original archive restoration differs".into());}
    let t=Instant::now();app.advance(&id,restored.trading_days,false)?;let active_ms=t.elapsed().as_secs_f64()*1000.;
    if expected!=probe(app.investor_world(&id)?){return Err("Archive continuation differs".into());}
    if original_hash!=format!("{:x}",Sha256::digest(fs::read(&original_save).map_err(|e|e.to_string())?)){return Err("Reference save changed".into());}
    for part in &manifest.parts {
        let bytes=fs::read(source_history.join(&part.file)).map_err(|e|e.to_string())?;
        if bytes.len()as u64!=part.bytes||format!("{:x}",Sha256::digest(&bytes))!=part.sha256{return Err("Reference Parquet changed".into());}
    }
    Ok(json!({"source":source,"source_save_sha256":original_hash,"source_unchanged":true,"shared_readonly_parquet_parts":manifest.parts.len(),"initial_load_ms":load_ms,"first_save_ms":save_ms,"reload_ms":reload_ms,"active_day_ms":active_ms,"query_latency":stats(&queries),"query_counts":query_counts,"save_resume_exact":true,"checkpoint_bytes":fs::metadata(bundle.join("current-world.sqlite")).map_err(|e|e.to_string())?.len(),"memory":memory(),"limits":"One first save into a fresh SQLite file; P18 measured replacement of an existing save. The source is the P18 saved world, three days later than its initial chart measurements; no new prehistory generation."}))
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).map(String::as_str)==Some("--lifetime-archive") {
        let root=Path::new(args.get(2).ok_or("Lifetime root missing")?);
        let source=Path::new(args.get(3).ok_or("Mature reference missing")?);
        let report=root.join("mature.json");if report.exists(){return Err("Preserve existing lifetime evidence".into());}
        fs::create_dir_all(root).map_err(|e|e.to_string())?;
        let library=std::env::current_exe().map_err(|e|e.to_string())?.parent().unwrap().join("duckdb.dll");
        let result=archive_reference(root,&library,source)?;
        fs::write(report,serde_json::to_vec_pretty(&result).unwrap()).map_err(|e|e.to_string())?;
        println!("{}",json!({"passed":true,"source_unchanged":result["source_unchanged"],"save_resume_exact":result["save_resume_exact"],"save_ms":result["first_save_ms"],"active_day_ms":result["active_day_ms"]}));return Ok(());
    }
    if args.get(1).map(String::as_str)==Some("--day-path") {
        let root=Path::new(args.get(2).ok_or("Daily-path root missing")?);
        let phase=args.get(3).ok_or("Daily-path phase missing")?;
        if !["before","after"].contains(&phase.as_str()) {return Err("Invalid daily-path phase".into());}
        let output=root.join(format!("{phase}.json"));if output.exists(){return Err("Preserve existing measurement".into());}
        let session=root.join(phase);if session.exists(){return Err("Preserve existing test session".into());}
        let library=std::env::current_exe().map_err(|e|e.to_string())?.parent().unwrap().join("duckdb.dll");
        let mut app=ApplicationSession::new(session,library);
        app.start(WorldGenerationConfig{world_id:"p28-day-path".into(),..Default::default()})?;
        let ticker=app.investor_world("p28-day-path")?.finance.market.companies[0].ticker.clone();
        app.investor_order("p28-day-path",trade::InvestorOrder::Spot{ticker,side:"BUY".into(),quantity:1.})?;
        let mut days=vec![];let mut phases:BTreeMap<String,Vec<f64>>=BTreeMap::new();let mut milestones=vec![];
        for day in 0..90 {
            let t=Instant::now();app.advance("p28-day-path",day,false)?;days.push(t.elapsed().as_secs_f64()*1000.);
            let w=app.investor_world("p28-day-path")?;
            for (name,ms) in &w.daily.phase_timings{phases.entry(name.clone()).or_default().push(*ms);}
            if [30,60,90].contains(&(day+1)) {
                let mut facts=kocak_history::facts::project(w,false)?;facts.tables.remove("phase_metric_daily");
                use sha2::{Digest,Sha256};
                milestones.push(json!({"day":day+1,"memory":memory(),"shape":daily_measure::shape(w),"full_state_sha256":daily_measure::fingerprint(w),"projected_facts_sha256":format!("{:x}",Sha256::digest(serde_json::to_vec(&facts).unwrap()))}));
            }
        }
        let t=Instant::now();let save=app.save("p28-day-path")?;let save_ms=t.elapsed().as_secs_f64()*1000.;
        let result=json!({"phase":phase,"seed":1729,"days":90,"all_days":stats(&days),"first_30_days":stats(&days[..30]),"last_30_days":stats(&days[60..]),"daily_ms":days,"core_phases":phases.into_iter().map(|(k,v)|(k,stats(&v))).collect::<BTreeMap<_,_>>(),"milestones":milestones,"save_ms":save_ms,"save_bytes":save.bytes,"memory":memory(),"boundary":"Actual ApplicationSession::advance including core/summary, fact projection, reliable pending write and bounded publication. Opt-in stage diagnostics enabled equally before/after; milestone fingerprints and final save excluded from day times. No WebView or charts."});
        if phase=="after" {
            let before:Value=serde_json::from_slice(&fs::read(root.join("before.json")).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            for(a,b)in before["milestones"].as_array().unwrap().iter().zip(result["milestones"].as_array().unwrap()) {
                if a["day"]!=b["day"]||a["full_state_sha256"]!=b["full_state_sha256"]||a["projected_facts_sha256"]!=b["projected_facts_sha256"]||a["shape"]!=b["shape"]{return Err("Daily-path state/facts differ".into());}
            }
        }
        fs::write(output,serde_json::to_vec_pretty(&result).unwrap()).map_err(|e|e.to_string())?;
        println!("{}",json!({"passed":true,"phase":phase,"all_days":result["all_days"],"save_ms":save_ms,"memory":result["memory"]}));return Ok(());
    }
    if args.get(1).map(String::as_str)==Some("--daily") {
        let root=Path::new(args.get(2).ok_or("Daily root missing")?);
        let phase=args.get(3).ok_or("Phase missing")?;
        if !["before","after"].contains(&phase.as_str()) { return Err("Invalid daily phase".into()); }
        fs::create_dir_all(root).map_err(|e|e.to_string())?;
        let path=root.join(format!("{phase}.json")); if path.exists() { return Err("Preserve previous daily measurements".into()); }
        let result=core(1200)?;
        if phase=="after" {
            let before:Value=serde_json::from_slice(&fs::read(root.join("before.json")).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            for (a,b) in before["milestones"].as_array().unwrap().iter().zip(result["milestones"].as_array().unwrap()) {
                if a["full_state_sha256"]!=b["full_state_sha256"] || a["shape"]["price_points"]!=b["shape"]["price_points"] || a["shape"]["dense_points"]!=b["shape"]["dense_points"] { return Err(format!("Daily state differs at day {}",a["day"])); }
            }
        }
        fs::write(path,serde_json::to_vec_pretty(&result).unwrap()).map_err(|e|e.to_string())?;
        println!("{}",json!({"passed":true,"phase":phase,"all_days":result["all_days"],"memory":result["memory"]}));
        return Ok(());
    }
    if args.get(1).map(String::as_str)==Some("--charts") {
        let root=Path::new(args.get(2).ok_or("Chart root missing")?);
        let source=Path::new(args.get(3).ok_or("Reference root missing")?);
        let phase=args.get(4).ok_or("Phase missing")?;
        let library=std::env::current_exe().map_err(|e|e.to_string())?.parent().unwrap().join("duckdb.dll");
        return chart_measure::run(root,source,phase,&library);
    }
    if args.get(1).map(String::as_str)==Some("--persistence") {
        let root=Path::new(args.get(2).ok_or("Persistence root missing")?);
        let source=Path::new(args.get(3).ok_or("Reference root missing")?);
        let phase=args.get(4).ok_or("Phase missing")?;
        let library=std::env::current_exe().map_err(|e|e.to_string())?.parent().unwrap().join("duckdb.dll");
        return persistence_measure::run(root,source,phase,&library);
    }
    let root = Path::new(args.get(1).ok_or("New output root required")?);
    let reference_only = args.get(2).map(String::as_str)==Some("--reference-only");
    if root.exists() && !reference_only { return Err("Output root exists".into()); }
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let library = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .unwrap()
        .join("duckdb.dll");
    let core = if reference_only { serde_json::from_slice(&fs::read(root.join("core.json")).map_err(|e|e.to_string())?).map_err(|e|e.to_string())? } else { core(if matches!(args.get(2).map(String::as_str),Some("--reference"|"--core-only")) {1200} else {800})? };
    fs::write(
        root.join("core.json"),
        serde_json::to_vec_pretty(&core).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    if args.get(2).map(String::as_str)==Some("--core-only") { println!("{}",json!({"passed_core":true,"days":core["days"],"matched_first_800":core["matched_first_800_days"],"memory":core["memory"]})); return Ok(()); }
    let archive = if matches!(args.get(2).map(String::as_str),Some("--reference"|"--reference-only")) {
        archive_reference(root, &library, Path::new(args.get(3).ok_or("Reference path missing")?))?
    } else { archive(root, &library)? };
    fs::write(
        root.join("archive.json"),
        serde_json::to_vec_pretty(&archive).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    println!(
        "{}",
        json!({"passed":true,"core_mean_ms":core["all_days"]["mean_ms"],"archive_generation_ms":archive["generation_ms"],"query_p95_ms":archive["query_latency"]["p95_ms"],"peak_memory":memory()})
    );
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
