//! Isolated V1 prehistory generation and bounded handoff to the existing session.
use crate::{
    facts,
    runtime::ApplicationSession,
    store::{HistoryStore, Manifest, PrehistoryWriter},
};
use kocak_engine::{
    checkpoint,
    history::{SemanticType, parse_date},
    prehistory,
    world_config::{FAST_PREHISTORY_YEARS, SUPPORTED_PREHISTORY_YEARS, WorldGenerationConfig, WorldMode},
    world_start::{GenesisWorld, WorldSession, WorldSummary},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
    time::Instant,
};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Progress {
    pub stage: String,
    pub percent: f64,
    pub completed: usize,
    pub total: usize,
    pub simulation_date: String,
    pub elapsed_seconds: f64,
    pub eta_seconds: Option<f64>,
}
#[derive(Serialize, Deserialize)]
pub struct Request {
    pub bundle: PathBuf,
    pub library: PathBuf,
    pub config: WorldGenerationConfig,
    #[serde(default = "default_burn")]
    pub burn_in_days: i64,
}
/// Detailed recent history after the existing coarse annual/monthly steps.
pub const DEFAULT_BURN_IN_DAYS: i64 = 90;
fn default_burn() -> i64 {
    DEFAULT_BURN_IN_DAYS
}
pub fn validate_config(c: &WorldGenerationConfig) -> Result<(), String> {
    if !(0..=2147483647).contains(&c.seed) || c.world_id.is_empty() {
        return Err("Ungültige Weltkennung oder Seed.".into());
    }
    if c.economic_model_version != kocak_engine::world_config::ECONOMIC_MODEL_VERSION
        || c.history_schema_version != kocak_engine::world_config::HISTORY_SCHEMA_VERSION
        || c.country_catalog_version>1
        || c.generator_version != if c.country_catalog_version==1 {kocak_engine::world_config::REAL_WORLD_GENERATOR_VERSION}else{kocak_engine::world_config::GENERATOR_VERSION}
    {
        return Err("Unbekannte Version der Weltgenerierung.".into());
    }
    if c.mode != WorldMode::Established || !SUPPORTED_PREHISTORY_YEARS.contains(&c.prehistory_years) {
        return Err("Unsupported Established World duration.".into());
    }
    Ok(())
}
pub fn history_directory(root: &Path, metadata: &Value) -> Result<PathBuf, String> {
    let relative = metadata
        .get("directory")
        .map(|v| v.as_str().ok_or("Ungültiger Historienpfad."))
        .transpose()?
        .unwrap_or("history");
    let path = Path::new(relative);
    if relative.is_empty()
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("Ungültiger Historienpfad.".into());
    }
    let mut resolved = root.to_owned();
    for component in path.components() {
        resolved.push(component.as_os_str());
        if let Ok(m) = fs::symlink_metadata(&resolved) {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    return Err("Verknüpfte Historienpfade werden nicht übernommen.".into());
                }
            }
            if m.file_type().is_symlink() {
                return Err("Verknüpfte Historienpfade werden nicht übernommen.".into());
            }
        }
    }
    Ok(resolved)
}
fn append_fast_forex_closes(
    writer: &mut PrehistoryWriter,
    world: &GenesisWorld,
    final_month: &prehistory::Bucket,
) -> Result<(), String> {
    let mut closes: BTreeMap<_, Vec<prehistory::AggregateValue>> = BTreeMap::new();
    for series in &world.finance.opening.forex_history {
        if !series.pair.ends_with("/GD") {
            continue;
        }
        for (price, label, _) in &series.points {
            let date = parse_date(label)?;
            // The monthly close already covers its calendar end date.
            if (final_month.start..final_month.end).contains(&date) {
                closes.entry(date).or_default().push((
                    "forex_daily".into(), series.pair.clone(), "rate".into(), SemanticType::Price, *price,
                ));
            }
        }
    }
    for (date, mut rates) in closes {
        // The neutral leg also serves historical GD/foreign-currency charts.
        rates.push(("forex_daily".into(), "GD/GD".into(), "rate".into(), SemanticType::Price, 1.0));
        writer.append(&prehistory::Bucket { resolution: final_month.resolution, start: date, end: date }, rates)?;
    }
    Ok(())
}

pub fn generate(
    request: &Request,
    mut progress: impl FnMut(Progress) -> Result<(), String>,
) -> Result<WorldSummary, String> {
    validate_config(&request.config)?;
    if request.bundle.exists() {
        return Err("Das Ziel der Weltgenerierung existiert bereits.".into());
    }
    fs::create_dir_all(&request.bundle).map_err(|e| e.to_string())?;
    let started = Instant::now();
    let mut stage_started = Instant::now();
    let mut previous_stage = String::new();
    let mut emit = |stage: &str, percent: f64, completed: usize, total: usize, date: String| {
        if previous_stage != stage {
            previous_stage = stage.to_owned();
            stage_started = Instant::now();
        }
        let elapsed = started.elapsed().as_secs_f64();
        progress(Progress {
            stage: stage.into(),
            percent,
            completed,
            total,
            simulation_date: date,
            elapsed_seconds: elapsed,
            eta_seconds: if stage == "daily_burn_in" && completed > 0 {
                Some(
                    stage_started.elapsed().as_secs_f64() / completed as f64
                        * total.saturating_sub(completed) as f64,
                )
            } else {
                None
            },
        })
    };
    emit("initialization", 0.0, 0, 1, String::new())?;
    let mut initial = request.config.clone();
    initial.mode = if initial.country_catalog_version==1{WorldMode::Heterogeneous}else{WorldMode::Genesis};
    initial.prehistory_years = 0;
    let mut session = WorldSession::default();
    session.start(initial)?;
    let w = session.world.as_mut().unwrap();
    w.generation = Some(prehistory::GenerationMetadata {
        strategy: "fast_history_v3".into(),
        ..Default::default()
    });
    let mut store = HistoryStore::open(
        &request.bundle.join("history"),
        &request.library,
        &request.bundle.join("current-world.sqlite"),
    )?;
    if FAST_PREHISTORY_YEARS.contains(&request.config.prehistory_years) {
        w.generation.as_mut().unwrap().strategy = "aggregate_market_v1".into();
        let mut writer = store.prehistory_writer()?;
        let products: std::collections::HashSet<_> = w.finance.opening.products.iter().map(|r| r.code.clone()).collect();
        let mut product_history = Vec::new();
        let mut closing_curve = Vec::new();
        let plan = prehistory::coarse_history(w, request.config.prehistory_years, 0, |w, bucket, done, total| {
            let mut other = prehistory::fast_bucket_values(w, bucket.resolution);
            let mut product_prices = Vec::with_capacity(products.len());
            other.retain(|row| {
                let (table, code, field, _, _) = row;
                if table == "product_daily" && field == "price" && products.contains(code) {
                    product_prices.push(row.clone());
                    false
                } else if done == total && table == "global_macro_daily" &&
                    (kocak_engine::global_view::GOVERNMENT_YIELD_KEYS.contains(&code.as_str()) || code == kocak_engine::global_view::YIELD_CURVE_KEY) {
                    closing_curve.push(row.clone());
                    false
                } else { true }
            });
            product_history.push((*bucket, product_prices));
            writer.append(bucket, other)?;
            let meta = w.generation.as_mut().unwrap();
            meta.household_months.clear();
            meta.bank_months.clear();
            emit("coarse_history", 5. + 65. * done as f64 / total as f64, done, total, bucket.end.to_string())
        })?;
        // Keep just the small product-price series in memory until the live
        // price references are available. Scale all points by the same factor.
        let (last_bucket, latest) = product_history.last().ok_or("Missing historical product prices.")?;
        let last_date = last_bucket.end;
        let last_bucket = *last_bucket;
        let terminal = latest.iter().map(|(_, code, _, _, value)| (code.clone(), *value))
            .collect::<std::collections::HashMap<_, _>>();
        let opening = w.finance.opening.products.iter().map(|r| (r.code.as_str(), r.asset.quantities.price_index))
            .collect::<std::collections::HashMap<_, _>>();
        if terminal.len() != opening.len() || terminal.values().chain(opening.values()).any(|v| !v.is_finite() || *v <= 0.0) {
            return Err("Invalid historical product price basis.".into());
        }
        for (bucket, mut rows) in product_history {
            for (_, code, _, _, value) in &mut rows {
                let live = opening[code.as_str()];
                *value = if bucket.end == last_date { live } else { live * (*value / terminal[code]) };
            }
            writer.append(&bucket, rows)?;
        }
        // Reconcile the final period with the successor sovereign book,
        // which is seeded from this period's country and policy values.
        for (_, key, _, _, value) in &mut closing_curve {
            *value = w.finance.opening.global_macro[key];
        }
        for (bucket, rows) in prehistory::fast_contract_history(w)? {
            writer.append(&bucket, rows)?;
        }
        append_fast_forex_closes(&mut writer, w, &last_bucket)?;
        writer.append(&last_bucket, closing_curve)?;
        prehistory::reset_player(w);
        w.config = request.config.clone();
        emit("compaction", 75., 0, 1, plan.target.to_string())?;
        let gate = prehistory::sanity_gate(w);
        if gate["passed"] != true {
            return Err(format!("Established World failed sanity gate: {}", gate["errors"]));
        }
        store.start(w)?;
        store.publish_prehistory(writer)?;
        store.flush()?;
        store.validate_manifest(&store.manifest, &w.config.world_id)?;
        emit("checkpoint", 98., 0, 1, plan.target.to_string())?;
        let prepared = checkpoint::prepare(w).map_err(|err| format!("Initial save validation: {err}"))?;
        prepared.commit_with_history(
            &request.bundle.join("current-world.sqlite"),
            &serde_json::to_value(&store.manifest).map_err(|e| e.to_string())?,
        )?;
        fs::write(request.bundle.join("READY.json"), serde_json::to_vec(&json!({
            "version":1,"world_id":w.config.world_id,"config":w.config,"sanity_gate":gate,
            "strategy":"aggregate_market_v1","daily_burn_in_days":0,
        })).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        emit("completed", 100., 1, 1, plan.target.to_string())?;
        return Ok(w.summary());
    }
    store.start(w)?;
    let mut chunk = vec![];
    let mut household_chunk = vec![];
    let mut bank_chunk = vec![];
    let mut group: Option<(String, i32)> = None;
    use chrono::Datelike;
    let plan = prehistory::coarse_history(
        w,
        request.config.prehistory_years,
        request.burn_in_days,
        |w, b, done, total| {
            let key = (b.resolution.to_owned(), b.start.year());
            if group.as_ref().is_some_and(|g| g != &key) {
                let (r, y) = group.as_ref().unwrap();
                store.seed_household_months(&household_chunk)?;
                store.seed_bank_months(&bank_chunk)?;
                store.seed_aggregate_chunk(r, *y, &chunk)?;
                chunk.clear();
                household_chunk.clear();
                bank_chunk.clear();
            }
            household_chunk.append(&mut w.generation.as_mut().unwrap().household_months);
            bank_chunk.append(&mut w.generation.as_mut().unwrap().bank_months);
            for (table, entity, field, semantic, value) in
                prehistory::bucket_values(w, b.resolution)
            {
                chunk.push(vec![
                    json!(table),
                    json!(entity),
                    json!(field),
                    json!(semantic),
                    json!(b.resolution),
                    json!(b.start.to_string()),
                    json!(b.end.to_string()),
                    json!(value),
                    json!(value),
                    json!(value),
                    json!(value),
                    json!(value),
                    json!(0.0),
                    json!(1),
                ]);
            }
            group = Some(key);
            emit(
                "coarse_history",
                done as f64 / total.max(1) as f64 * 35.0,
                done,
                total,
                b.end.to_string(),
            )
        },
    )?;
    if let Some((r, y)) = group {
        store.seed_household_months(&household_chunk)?;
        store.seed_bank_months(&bank_chunk)?;
        store.seed_aggregate_chunk(&r, y, &chunk)?;
    }
    drop(chunk);
    drop(household_chunk);
    drop(bank_chunk);
    store.record(&facts::project(w, true)?)?;
    w.politics_events.clear();
    w.daily.politics_months.clear();
    if let Some(s)=&mut w.daily.prices{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.property{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.energy{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.resources{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.mergers{s.events.clear();s.past_rows.clear();}
    if let Some(s)=&mut w.daily.releases{s.events.clear();s.quarters.clear();}
    emit(
        "daily_burn_in",
        35.0,
        0,
        plan.daily_days as usize,
        w.finance.opening.datum[..10].into(),
    )?;
    for day in 1..=plan.daily_days {
        kocak_engine::daily::step(w)?;
        prehistory::record_extreme_tails(w);
        store.record(&facts::project(w, false)?)?;
        w.politics_events.clear();
        w.daily.politics_months.clear();
    if let Some(s)=&mut w.daily.prices{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.property{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.energy{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.resources{s.publications.clear();}
            if let Some(s)=&mut w.finance.opening.mergers{s.events.clear();s.past_rows.clear();}
        if let Some(s)=&mut w.daily.releases{s.events.clear();s.quarters.clear();}
        if day % 30 == 0 || day == plan.daily_days {
            emit(
                "daily_burn_in",
                35.0 + day as f64 / plan.daily_days as f64 * 63.0,
                day as usize,
                plan.daily_days as usize,
                w.finance.opening.datum[..10].into(),
            )?;
        }
    }
    emit(
        "compaction",
        99.0,
        1,
        1,
        w.finance.opening.datum[..10].into(),
    )?;
    store.flush()?;
    let gate = prehistory::sanity_gate(w);
    if gate["passed"] != true {
        return Err(format!(
            "Established World failed sanity gate: {}",
            gate["errors"]
        ));
    }
    emit(
        "validation",
        99.2,
        1,
        1,
        w.finance.opening.datum[..10].into(),
    )?;
    prehistory::reset_player(w);
    w.config = request.config.clone();
    store.record(&facts::project(w, true)?)?;
    store.flush()?;
    store.validate_manifest(&store.manifest, &w.config.world_id)?;
    emit(
        "checkpoint",
        99.5,
        1,
        1,
        w.finance.opening.datum[..10].into(),
    )?;
    checkpoint::save_with_history(
        &request.bundle.join("current-world.sqlite"),
        w,
        &serde_json::to_value(&store.manifest).map_err(|e| e.to_string())?,
    )?;
    let summary = w.summary();
    fs::write(request.bundle.join("READY.json"),serde_json::to_vec(&json!({"version":1,"world_id":w.config.world_id,"config":w.config,"sanity_gate":gate,"strategy":"fast_history_v3","daily_burn_in_days":plan.daily_days})).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    emit(
        "completed",
        100.0,
        1,
        1,
        w.finance.opening.datum[..10].into(),
    )?;
    Ok(summary)
}
impl ApplicationSession {
    pub fn generation_paths(&self) -> (PathBuf, PathBuf) {
        (self.root.clone(), self.library.clone())
    }
    pub fn adopt_generated(
        &mut self,
        bundle: &Path,
        world_id: &str,
    ) -> Result<WorldSummary, String> {
        self.finish_retired_world()?;
        let relative = bundle
            .strip_prefix(&self.root)
            .map_err(|_| "Fremdes Generierungsverzeichnis.")?
            .to_string_lossy()
            .replace('\\', "/");
        let safe = history_directory(&self.root, &json!({"directory":relative}))?;
        let ready: Value =
            serde_json::from_slice(&fs::read(safe.join("READY.json")).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if ready["version"] != 1 || ready["world_id"] != world_id {
            return Err("Die Weltgenerierung ist nicht vollständig.".into());
        }
        let (candidate, metadata) =
            checkpoint::load_with_history(&safe.join("current-world.sqlite"))?;
        validate_config(&candidate.config)?;
        if candidate.config.world_id != world_id {
            return Err("Abweichende Weltkennung.".into());
        }
        let mut metadata = metadata.ok_or("Historienbindung fehlt.")?;
        let directory = history_directory(&safe, &metadata)?;
        metadata
            .as_object_mut()
            .ok_or("Ungültige Historienbindung.")?
            .remove("directory");
        let manifest: Manifest = serde_json::from_value(metadata).map_err(|e| e.to_string())?;
        let mut history = HistoryStore::open(
            &directory,
            &self.library,
            &self.root.join("current-world.sqlite"),
        )?;
        if manifest.latest.as_deref() != Some(&candidate.finance.opening.datum[..10]) {
            return Err("Spielstand und Historienende passen nicht zusammen.".into());
        }
        history.restore(manifest, world_id)?;
        let summary = candidate.summary();
        self.world.world = Some(candidate);
        self.history = Some(history);
        self.clear_generation_pending();
        Ok(summary)
    }
}
