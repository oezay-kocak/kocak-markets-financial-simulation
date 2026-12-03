//! One explicit, transactionally replaced SQLite save. No automatic trade journal.
use crate::{daily_types::EmaCache, real_state::MetricHistory, world_start::GenesisWorld};
use flate2::{Compression, write::GzEncoder};
#[cfg(test)]
use flate2::read::GzDecoder;
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
#[cfg(test)]
use std::io::Read;

#[path = "checkpoint_models.rs"]
mod models;
#[path = "checkpoint_rows.rs"]
mod rows;
#[path = "checkpoint_compact.rs"]
mod compact;

thread_local! {
    // RawValue rows are valid only inside our borrowed JSON worker. Ordinary
    // serde/Value consumers continue to use the unchanged derived model reader.
    static FAST_ROWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    #[cfg(test)]
    static REFERENCE_ROWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
struct RowReadScope(bool);
impl RowReadScope {
    fn new(enabled: bool) -> Self { Self(FAST_ROWS.with(|v| v.replace(enabled))) }
}
impl Drop for RowReadScope {
    fn drop(&mut self) { FAST_ROWS.with(|v| v.set(self.0)); }
}

const VERSION: i32 = 1;
const HISTORY_FILE_VERSION: i32 = 2;
const COMPACT_FILE_VERSION: i32 = 3;
const COMPACT_HISTORY_FILE_VERSION: i32 = 4;
fn supported_version(v:i32)->bool{matches!(v,VERSION|HISTORY_FILE_VERSION|COMPACT_FILE_VERSION|COMPACT_HISTORY_FILE_VERSION)}
fn history_required(v:i32)->bool{matches!(v,HISTORY_FILE_VERSION|COMPACT_HISTORY_FILE_VERSION)}
const APPLICATION: i32 = 0x4b4d5332; // KMS2, separate from V1.
const MAX_COMPRESSED: usize = 128 * 1024 * 1024;
const MAX_EXPANDED: u64 = 512 * 1024 * 1024;

fn profile(phase: &str, started: Instant) {
    if std::env::var_os("KM_CHECKPOINT_PROFILE").is_some() {
        eprintln!("{}", serde_json::json!({"checkpoint_phase":phase,"ms":started.elapsed().as_secs_f64()*1000.0}));
    }
}

// Public V1-shaped serialization omits these caches and flattens quantity
// histories. This small, explicit sidecar preserves their numerical authority.
#[derive(Serialize, Deserialize)]
struct Runtime {
    company_ema: Vec<Option<EmaCache>>,
    crypto_ema: Vec<Option<EmaCache>>,
    commodity_ema: Vec<Option<EmaCache>>,
    commodity_histories: Vec<Option<MetricHistory>>,
    product_histories: Vec<MetricHistory>,
    derivative_live_present: Vec<bool>,
}
impl Runtime {
    #[cfg(test)]
    fn capture(w: &GenesisWorld) -> Self {
        let f = &w.finance;
        Self {
            company_ema: f
                .market
                .companies
                .iter()
                .map(|r| r.asset.live.as_ref().and_then(|v| v.ema20.clone()))
                .collect(),
            crypto_ema: f
                .market
                .cryptos
                .iter()
                .map(|r| r.asset.live.as_ref().and_then(|v| v.ema20.clone()))
                .collect(),
            commodity_ema: f
                .opening
                .commodities
                .iter()
                .map(|r| r.asset.live.as_ref().and_then(|v| v.ema20.clone()))
                .collect(),
            commodity_histories: f
                .opening
                .commodities
                .iter()
                .map(|r| r.asset.quantities.as_ref().map(|v| (*v.histories).clone()))
                .collect(),
            product_histories: f
                .opening
                .products
                .iter()
                .map(|r| (*r.asset.quantities.histories).clone())
                .collect(),
            derivative_live_present: w
                .derivatives
                .iter()
                .map(|r| r.asset.live.is_some())
                .collect(),
        }
    }
    fn restore(self, w: &mut GenesisWorld) -> Result<(), String> {
        let f = &mut w.finance;
        if self.company_ema.len() != f.market.companies.len()
            || self.crypto_ema.len() != f.market.cryptos.len()
            || self.commodity_ema.len() != f.opening.commodities.len()
            || self.commodity_histories.len() != f.opening.commodities.len()
            || self.product_histories.len() != f.opening.products.len()
            || self.derivative_live_present.len() != w.derivatives.len()
        {
            return Err("Unvollständige Rechenzustände im Spielstand.".into());
        }
        macro_rules! ema {
            ($rows:expr, $values:expr) => {
                for (r, value) in $rows.iter_mut().zip($values) {
                    if let Some(live) = &mut r.asset.live {
                        live.ema20 = value;
                    } else if value.is_some() {
                        return Err("Ungültiger EMA-Zustand.".into());
                    }
                }
            };
        }
        ema!(f.market.companies, self.company_ema);
        ema!(f.market.cryptos, self.crypto_ema);
        ema!(f.opening.commodities, self.commodity_ema);
        for (r, history) in f
            .opening
            .commodities
            .iter_mut()
            .zip(self.commodity_histories)
        {
            match (&mut r.asset.quantities, history) {
                (Some(q), Some(h)) => q.histories = h.into(),
                (None, None) => (),
                _ => return Err("Ungültige Mengenhistorie.".into()),
            }
        }
        for (r, h) in f.opening.products.iter_mut().zip(self.product_histories) {
            r.asset.quantities.histories = h.into();
        }
        for (r, present) in w.derivatives.iter_mut().zip(self.derivative_live_present) {
            if !present {
                r.asset.live = None;
            } else if r.asset.live.is_none() {
                return Err("Fehlender Derivatzustand.".into());
            }
        }
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnedCheckpoint {
    version: i32,
    world: GenesisWorld,
    runtime: Runtime,
}
// Borrow complete JSON blocks rather than building an intermediate Value tree.
// The market/opening blocks run on workers while the caller reads daily state
// with one optional hour helper. Join all before restoring or validating state.
// Ordinary world serialization/deserialization and the save format stay intact.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckpointBlocks<'a> {
    version: i32,
    #[serde(borrow)]
    world: WorldBlocks<'a>,
    runtime: Runtime,
}
#[derive(Deserialize)]
struct WorldBlocks<'a> {
    generation: Option<crate::prehistory::GenerationMetadata>,
    #[serde(borrow)]
    daily: &'a serde_json::value::RawValue,
    config: crate::world_config::WorldGenerationConfig,
    #[serde(borrow)]
    finance: FinanceBlocks<'a>,
    derivatives: Vec<crate::derivative_opening::ListedDerivative>,
    market_regime: String,
    market_psychology: std::collections::BTreeMap<String, f64>,
    politics_events: Vec<crate::society_start::PoliticsEvent>,
    politics_calendar: serde_json::Value,
    economic_shocks: Vec<crate::daily_types::Shock>,
    rng: crate::python_random::PythonRandom,
}
#[derive(Deserialize)]
struct FinanceBlocks<'a> {
    #[serde(borrow)]
    opening: &'a serde_json::value::RawValue,
    #[serde(borrow)]
    market: &'a serde_json::value::RawValue,
    #[serde(borrow)]
    bonds: &'a serde_json::value::RawValue,
    #[serde(borrow)]
    funds: &'a serde_json::value::RawValue,
    fund_universe_complete: bool,
    fund_runtime_cache_dirty: bool,
}
// Optional measurement only. Propagate the same origin to scoped readers so
// overlapping wall-clock intervals can be distinguished from sequential work.
thread_local! {
    static JSON_ORIGIN: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}
struct JsonReadProfile(Option<Instant>);
impl JsonReadProfile {
    fn new(origin: Option<Instant>) -> Self { Self(JSON_ORIGIN.with(|v| v.replace(origin))) }
}
impl Drop for JsonReadProfile {
    fn drop(&mut self) { JSON_ORIGIN.with(|v| v.set(self.0)); }
}
fn json_start() -> Option<Instant> {
    JSON_ORIGIN.with(|v| v.get().map(|_| Instant::now()))
}
fn json_profile(phase: &str, started: Option<Instant>, bytes: Option<usize>) {
    if let (Some(origin), Some(started)) = (JSON_ORIGIN.with(|v| v.get()), started) {
        let ended = Instant::now();
        eprintln!("{}", serde_json::json!({"json_phase":phase,
            "start_ms":started.duration_since(origin).as_secs_f64()*1000.,
            "end_ms":ended.duration_since(origin).as_secs_f64()*1000.,
            "ms":ended.duration_since(started).as_secs_f64()*1000.,"bytes":bytes}));
    }
}
macro_rules! measured_json_reader {
    ($name:ident, $kind:ty, $phase:literal) => {
        pub(crate) fn $name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<$kind, D::Error> {
            let started = json_start();
            let result = <$kind>::deserialize(d);
            json_profile($phase, started, None);
            result
        }
    };
}
pub(crate) fn load_company_json<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<crate::companies::ListedCompany>, D::Error> {
    let started = json_start();
    let result = if FAST_ROWS.with(|v| v.get()) { rows::companies(d) } else { Vec::deserialize(d) };
    json_profile("companies", started, None);
    result
}
measured_json_reader!(load_crypto_json, Vec<crate::market_opening::ListedCrypto>, "cryptos");
measured_json_reader!(load_index_json, Vec<crate::market_opening::ListedIndex>, "indices");
measured_json_reader!(load_prices_json, Option<crate::prices::State>, "daily_prices");
measured_json_reader!(load_releases_json, Option<crate::releases::State>, "daily_releases");
measured_json_reader!(load_fund_cache_json, crate::fund_daily::FundCache, "daily_fund_cache");
pub(crate) fn load_country_json<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<crate::opening::CountryOpening>, D::Error> {
    let started = json_start();
    let result = if FAST_ROWS.with(|v| v.get()) { rows::countries(d) } else { Vec::deserialize(d) };
    json_profile("opening_countries", started, None);
    result
}
measured_json_reader!(load_commodity_json, Vec<crate::goods_opening::ListedCommodity>, "opening_commodities");
measured_json_reader!(load_product_json, Vec<crate::goods_opening::ListedProduct>, "opening_products");
measured_json_reader!(load_forex_json, Vec<crate::opening::ForexHistory>, "opening_forex");
thread_local! {
    // Enabled only by the borrowed JSON checkpoint reader on its calling thread.
    // Ordinary serde/Value readers keep Clock's original derived deserializer.
    static SPLIT_CLOCK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
struct ClockReadScope(bool);
impl ClockReadScope {
    fn new() -> Self { Self(SPLIT_CLOCK.with(|v| v.replace(true))) }
}
impl Drop for ClockReadScope {
    fn drop(&mut self) { SPLIT_CLOCK.with(|v| v.set(self.0)); }
}
#[derive(Deserialize)]
struct ClockBlocks<'a> {
    version: u32,
    hour: u8,
    step: u64,
    begun: bool,
    #[serde(borrow)]
    hours: Vec<&'a serde_json::value::RawValue>,
    day: std::collections::BTreeMap<String, crate::world_clock::Bar>,
    fund_base: std::collections::BTreeMap<String, crate::world_clock::FundBase>,
    nav: std::collections::BTreeMap<String, f64>,
    receivables: std::collections::BTreeMap<String, f64>,
    #[serde(default)]
    fund_dividends: std::collections::BTreeMap<String, f64>,
}
pub(crate) fn load_clock<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<crate::world_clock::Clock>, D::Error> {
    if !SPLIT_CLOCK.with(|v| v.get()) {
        return Option::<crate::world_clock::Clock>::deserialize(deserializer);
    }
    let clock_started = json_start();
    let prepare_started = json_start();
    let Some(blocks) = Option::<ClockBlocks<'de>>::deserialize(deserializer)? else { return Ok(None); };
    let bytes: usize = blocks.hours.iter().map(|v| v.get().len()).sum();
    let mut half = 0;
    let split = blocks.hours.iter().position(|v| { half += v.get().len(); half >= bytes / 2 }).map_or(0, |i| i + 1);
    json_profile("clock_prepare", prepare_started, Some(bytes));
    let read = |rows: &[&serde_json::value::RawValue]| {
        rows.iter().map(|raw| serde_json::from_str::<crate::shared_state::Shared<crate::world_clock::Hour>>(raw.get()))
            .collect::<Result<Vec<_>, _>>()
    };
    // The market and opening readers use two helpers. At most one more helper
    // reads this large clock, keeping the existing four-thread ceiling overall.
    let hours = if bytes >= 8 * 1024 * 1024 && split > 0 && split < blocks.hours.len() {
        std::thread::scope(|scope| {
            let (left, right) = blocks.hours.split_at(split);
            let origin = JSON_ORIGIN.with(|v| v.get());
            match std::thread::Builder::new().name("checkpoint-hours".into()).spawn_scoped(scope, move || {
                let _profile = JsonReadProfile::new(origin);
                let started = json_start();
                let result = read(left);
                json_profile("clock_hours_head", started, Some(left.iter().map(|r| r.get().len()).sum()));
                result
            }) {
                Ok(worker) => {
                    let started = json_start();
                    let tail = read(right);
                    json_profile("clock_hours_tail", started, Some(right.iter().map(|r| r.get().len()).sum()));
                    // Always join, including if a later hour is invalid.
                    let started = json_start();
                    let head = worker.join().map_err(|_| "Stundenhistorie konnte nicht vollständig eingelesen werden.".to_string())?;
                    json_profile("clock_join_wait", started, None);
                    let mut hours = head.map_err(data_error)?;
                    hours.extend(tail.map_err(data_error)?);
                    Ok(hours)
                }
                Err(_) => read(&blocks.hours).map_err(data_error),
            }
        }).map_err(serde::de::Error::custom)?
    } else { read(&blocks.hours).map_err(serde::de::Error::custom)? };
    let clock = Some(crate::world_clock::Clock {
        version: blocks.version, hour: blocks.hour, step: blocks.step, begun: blocks.begun,
        hours: hours.into(), day: blocks.day, fund_base: blocks.fund_base, nav: blocks.nav,
        receivables: blocks.receivables, fund_dividends: blocks.fund_dividends,
    });
    json_profile("clock_total", clock_started, Some(bytes));
    Ok(clock)
}
fn parallel_checkpoint(bytes: &[u8]) -> Result<OwnedCheckpoint, String> {
    let use_fast_rows = true;
    #[cfg(test)]
    let use_fast_rows = use_fast_rows && !REFERENCE_ROWS.with(|v| v.get());
    let origin = std::env::var_os("KM_CHECKPOINT_PROFILE").map(|_| Instant::now());
    let _profile = JsonReadProfile::new(origin);
    let total_started = json_start();
    let started = json_start();
    let blocks: CheckpointBlocks<'_> = serde_json::from_slice(bytes).map_err(data_error)?;
    json_profile("envelope_and_blocks", started, Some(bytes.len()));
    let result = std::thread::scope(|scope| {
        fn worker<'scope, 'env: 'scope, T: serde::de::DeserializeOwned + Send + 'scope>(
            scope: &'scope std::thread::Scope<'scope, 'env>,
            raw: &'scope serde_json::value::RawValue,
            phase: &'static str,
            origin: Option<Instant>,
            use_fast_rows: bool,
        ) -> Result<std::thread::ScopedJoinHandle<'scope, Result<T, serde_json::Error>>, String> {
            std::thread::Builder::new().name("checkpoint-read".into())
                .spawn_scoped(scope, move || {
                    let _profile = JsonReadProfile::new(origin);
                    let started = json_start();
                    // The original borrowed block is already available here.
                    // Read typed rows directly; do not rescan/capture every row.
                    let fast = use_fast_rows && rows::usual_numbers(raw.get());
                    let result = {
                        let _rows = RowReadScope::new(fast);
                        serde_json::from_str(raw.get())
                    };
                    let result = if fast && result.is_err() {
                        if origin.is_some() { eprintln!("{}",serde_json::json!({"row_fallback":phase})); }
                        let _rows = RowReadScope::new(false);
                        serde_json::from_str(raw.get())
                    } else { result };
                    json_profile(phase, started, Some(raw.get().len()));
                    result
                }).map_err(data_error)
        }
        fn join<T>(handle: std::thread::ScopedJoinHandle<'_, Result<T, serde_json::Error>>) -> Result<T, String> {
            handle.join().map_err(|_| "Spielstand konnte nicht vollständig eingelesen werden.".to_string())?.map_err(data_error)
        }
        let opening = worker(scope, blocks.world.finance.opening, "opening", origin, use_fast_rows)?;
        let market = worker(scope, blocks.world.finance.market, "market", origin, use_fast_rows)?;
        let started = json_start();
        let daily = {
            let _clock = ClockReadScope::new();
            serde_json::from_str(blocks.world.daily.get()).map_err(data_error)
        };
        json_profile("daily_total", started, Some(blocks.world.daily.get().len()));
        // Join every worker even if a different block is invalid. No work or
        // borrowed payload survives this call, and no partial world is exposed.
        let started = json_start();
        let bonds = serde_json::from_str(blocks.world.finance.bonds.get()).map_err(data_error);
        json_profile("bonds", started, Some(blocks.world.finance.bonds.get().len()));
        let started = json_start();
        let funds = serde_json::from_str(blocks.world.finance.funds.get()).map_err(data_error);
        json_profile("funds", started, Some(blocks.world.finance.funds.get().len()));
        let started = json_start();
        let opening = join(opening);
        json_profile("opening_join_wait", started, None);
        let started = json_start();
        let market = join(market);
        json_profile("market_join_wait", started, None);
        Ok(OwnedCheckpoint {
            version: blocks.version,
            runtime: blocks.runtime,
            world: GenesisWorld {
                generation: blocks.world.generation,
                daily: daily?, config: blocks.world.config,
                finance: crate::finance_opening::FinanceOpening {
                    opening: opening?, market: market?, bonds: bonds?, funds: funds?,
                    fund_universe_complete: blocks.world.finance.fund_universe_complete,
                    fund_runtime_cache_dirty: blocks.world.finance.fund_runtime_cache_dirty,
                },
                derivatives: blocks.world.derivatives,
                market_regime: blocks.world.market_regime,
                market_psychology: blocks.world.market_psychology,
                politics_events: blocks.world.politics_events,
                politics_calendar: blocks.world.politics_calendar,
                economic_shocks: blocks.world.economic_shocks,
                rng: blocks.world.rng,
            },
        })
    });
    json_profile("json_total", total_started, Some(bytes.len()));
    result
}
#[derive(Serialize)]
struct Checkpoint<'a> {
    version: i32,
    world: &'a GenesisWorld,
    runtime: RuntimeRef<'a>,
}

#[derive(Serialize)]
struct RuntimeRef<'a> {
    company_ema: Vec<Option<&'a EmaCache>>,
    crypto_ema: Vec<Option<&'a EmaCache>>,
    commodity_ema: Vec<Option<&'a EmaCache>>,
    commodity_histories: Vec<Option<&'a MetricHistory>>,
    product_histories: Vec<&'a MetricHistory>,
    derivative_live_present: Vec<bool>,
}
impl<'a> RuntimeRef<'a> {
    fn capture(w:&'a GenesisWorld)->Self {
        let f=&w.finance;
        Self {
            company_ema:f.market.companies.iter().map(|r|r.asset.live.as_ref().and_then(|v|v.ema20.as_ref())).collect(),
            crypto_ema:f.market.cryptos.iter().map(|r|r.asset.live.as_ref().and_then(|v|v.ema20.as_ref())).collect(),
            commodity_ema:f.opening.commodities.iter().map(|r|r.asset.live.as_ref().and_then(|v|v.ema20.as_ref())).collect(),
            commodity_histories:f.opening.commodities.iter().map(|r|r.asset.quantities.as_ref().map(|v|&*v.histories)).collect(),
            product_histories:f.opening.products.iter().map(|r|&*r.asset.quantities.histories).collect(),
            derivative_live_present:w.derivatives.iter().map(|r|r.asset.live.is_some()).collect(),
        }
    }
}

// V1 core/checkpoints.py: only these display topologies are reduced on save.
// Price/lookback histories and runtime caches remain complete. This test oracle
// checks the scoped borrowed production projection against the original view.
#[cfg(test)]
pub(crate) fn prune_display(v: &mut serde_json::Value) {
    fn recent(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => m.values_mut().for_each(recent),
            serde_json::Value::Array(points) => {
                if points.len() > 2 {
                    points.drain(..points.len() - 2);
                }
                // Points are V1 tuples; retain all their components.
            }
            _ => (),
        }
    }
    match v {
        serde_json::Value::Object(m) => {
            for (key, value) in m {
                if matches!(
                    key.as_str(),
                    "regional_history" | "company_output_history" | "company_input_history"
                ) {
                    recent(value);
                } else {
                    prune_display(value);
                }
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(prune_display),
        _ => (),
    }
}

fn data_error(e: impl std::fmt::Display) -> String {
    format!("Spielstand konnte nicht verarbeitet werden: {e}")
}

fn validate(w: &mut GenesisWorld) -> Result<(), String> {
    crate::daily::observer_guard(w)?;
    if w.config.world_id.is_empty() || !(0..=2147483647).contains(&w.config.seed) {
        return Err("Ungültige Weltkennung oder Seed im Spielstand.".into());
    }
    let date = chrono::NaiveDateTime::parse_from_str(&w.finance.opening.datum, "%Y-%m-%dT%H:%M:%S")
        .map_err(data_error)?;
    if let Some(last) = &w.daily.last_completed {
        let last =
            chrono::NaiveDateTime::parse_from_str(last, "%Y-%m-%dT%H:%M:%S").map_err(data_error)?;
        if last.date().succ_opt() != Some(date.date()) || w.daily.trading_days == 0 {
            return Err("Unstimmige Tagesgrenze im Spielstand.".into());
        }
    } else if w.daily.trading_days != 0 {
        return Err("Fehlende Tagesgrenze im Spielstand.".into());
    }
    let stage = Instant::now();
    crate::worldstart::validate(w)?;
    profile("checkpoint_validate_worldstart", stage);
    let definitions=crate::countries::definitions(w.config.country_catalog_version);
    if w.finance.opening.countries.len() != definitions.len()
        || w.finance
            .opening
            .countries
            .iter()
            .zip(definitions)
            .any(|(a, b)| a.country != b.name || a.values.activity.is_none())
    {
        return Err("Ungültiger Länderbestand im Spielstand.".into());
    }
    let stage = Instant::now();
    models::validate(w, date.date())?;
    profile("checkpoint_validate_models", stage);
    macro_rules! unique {
        ($items:expr, $field:ident) => {{
            let mut ids = HashSet::new();
            if $items
                .iter()
                .any(|r| r.$field.is_empty() || !ids.insert(&r.$field))
            {
                return Err("Doppelte oder leere Kennungen im Spielstand.".into());
            }
        }};
    }
    unique!(w.finance.market.companies, ticker);
    unique!(w.finance.market.cryptos, ticker);
    unique!(w.finance.market.indices, ticker);
    unique!(w.finance.funds, ticker);
    unique!(w.finance.bonds.bonds, symbol);
    unique!(w.finance.opening.commodities, ticker);
    unique!(w.finance.opening.products, code);
    unique!(w.derivatives, ticker);
    for b in &w.finance.bonds.bonds {
        chrono::NaiveDateTime::parse_from_str(&b.issue_date, "%Y-%m-%dT%H:%M:%S")
            .map_err(data_error)?;
        chrono::NaiveDateTime::parse_from_str(&b.maturity_date, "%Y-%m-%dT%H:%M:%S")
            .map_err(data_error)?;
    }
    // Rebuild the cheap search index, never a second copy of the bond book.
    w.finance.bonds.by_symbol = w
        .finance
        .bonds
        .bonds
        .iter()
        .enumerate()
        .map(|(i, b)| (b.symbol.clone(), i))
        .collect();
    w.daily.fund_cache.validate()?;
    Ok(())
}

fn decode_json(bytes: &[u8]) -> Result<GenesisWorld, String> {
    let stage = Instant::now();
    // Small saves keep the direct reader. At most three additional threads;
    // no persistent pool or decoded-world cache and no speculative simulation.
    let mut checkpoint: OwnedCheckpoint = if bytes.len() >= 8 * 1024 * 1024
        && std::thread::available_parallelism().is_ok_and(|n| n.get() >= 4) {
        parallel_checkpoint(bytes)?
    } else {
        serde_json::from_slice(bytes).map_err(data_error)?
    };
    profile("checkpoint_json_deserialize", stage);
    if checkpoint.version != VERSION {
        return Err("Diese Spielstandversion wird nicht unterstützt.".into());
    }
    let stage = Instant::now();
    checkpoint.runtime.restore(&mut checkpoint.world)?;
    profile("checkpoint_runtime_restore", stage);
    validate(&mut checkpoint.world)?;
    Ok(checkpoint.world)
}
#[cfg(test)]
pub(crate) fn encode(w: &GenesisWorld) -> Result<Vec<u8>, String> {
    if !w.daily.player_events.is_empty() {
        return Err("Bitte erst die Tagesabrechnung abschließen.".into());
    }
    let stage = Instant::now();
    let runtime=RuntimeRef::capture(w);
    profile("save_snapshot", stage);
    let stage = Instant::now();
    let json = crate::checkpoint_view::to_vec(&Checkpoint {
        version: VERSION,
        world:w,
        runtime,
    })
    .map_err(data_error)?;
    profile("save_json", stage);
    if json.len() as u64 > MAX_EXPANDED {
        return Err("Der Spielstand überschreitet die unterstützte Größe.".into());
    }
    // Also refuse non-finite/incomplete state before opening the existing save.
    let stage = Instant::now();
    decode_json(&json)?;
    profile("save_roundtrip_validation", stage);
    let stage = Instant::now();
    let compress = |level| -> Result<Vec<u8>, String> {
        let mut encoder = GzEncoder::new(Vec::new(), level);
        encoder.write_all(&json).map_err(data_error)?;
        encoder.finish().map_err(data_error)
    };
    let mut compressed = compress(Compression::fast())?;
    // Preserve the existing supported save-size boundary when fast compression
    // alone cannot fit a world that the previous encoding could still save.
    if compressed.len() > MAX_COMPRESSED { compressed = compress(Compression::default())?; }
    if compressed.len() > MAX_COMPRESSED {
        return Err("Der Spielstand überschreitet die unterstützte Größe.".into());
    }
    profile("save_compression", stage);
    Ok(compressed)
}

#[derive(Serialize, Deserialize, Debug)]
pub struct SaveInfo {
    pub hour:u8,
    pub step:u64,
    pub world_id: String,
    pub name: String,
    pub date: String,
    pub trading_days: u64,
    pub path: String,
    pub bytes: u64,
}

/// A completely encoded and read-back-validated checkpoint. The borrow binds
/// its payload to the exact immutable world until the atomic commit completes.
/// Fields are private: callers cannot install an unvalidated or mismatched blob.
pub struct PreparedSave<'a> {
    world: &'a GenesisWorld,
    days: i64,
    payload: Vec<u8>,
}
#[cfg(test)]
#[path="checkpoint_prepare_tests.rs"]
mod prepare_tests;
pub fn prepare(w: &GenesisWorld) -> Result<PreparedSave<'_>, String> {
    let days = i64::try_from(w.daily.trading_days).map_err(data_error)?;
    Ok(PreparedSave { world:w, days, payload:compact::encode(w)? })
}
impl PreparedSave<'_> {
    /// The history adapter must durably publish its metadata before this call.
    /// Preparation itself never opens or changes the existing SQLite save.
    pub fn commit_with_history(self, path:&Path, metadata:&serde_json::Value) -> Result<SaveInfo,String> {
        commit_prepared(path,self,Some(metadata), |_| ())
    }
}

#[derive(Clone, Copy)]
enum SavePhase {
    BeforeCommit,
    Committed,
}

pub fn save(path: &Path, w: &GenesisWorld) -> Result<SaveInfo, String> {
    save_inner(path, w, |_| ())
}
fn save_inner(
    path: &Path,
    w: &GenesisWorld,
    hook: impl FnMut(SavePhase),
) -> Result<SaveInfo, String> {
    save_transaction(path, w, None, hook)
}
/// Metadata is committed with the world; the history adapter publishes and
/// synchronizes its immutable files before calling this boundary.
pub fn save_with_history(
    path: &Path,
    w: &GenesisWorld,
    metadata: &serde_json::Value,
) -> Result<SaveInfo, String> {
    save_transaction(path, w, Some(metadata), |_| ())
}
fn save_transaction(
    path: &Path,
    w: &GenesisWorld,
    metadata: Option<&serde_json::Value>,
    hook: impl FnMut(SavePhase),
) -> Result<SaveInfo, String> {
    commit_prepared(path,prepare(w)?,metadata,hook)
}
fn commit_prepared(
    path:&Path,
    prepared:PreparedSave<'_>,
    metadata:Option<&serde_json::Value>,
    mut hook:impl FnMut(SavePhase),
) -> Result<SaveInfo,String> {
    let PreparedSave {world:w,days,payload}=prepared;
    let file_version = if metadata.is_some() {
        COMPACT_HISTORY_FILE_VERSION
    } else {
        COMPACT_FILE_VERSION
    };
    let stage = Instant::now();
    let hash = Sha256::digest(&payload).to_vec();
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(data_error)?;
    db.busy_timeout(Duration::from_secs(2))
        .map_err(data_error)?;
    let app: i32 = db
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(data_error)?;
    let version: i32 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(data_error)?;
    let tables: i64 = db
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            [],
            |r| r.get(0),
        )
        .map_err(data_error)?;
    if !(app == APPLICATION && supported_version(version)
        || app == 0 && version == 0 && tables == 0)
    {
        return Err("Fremdes oder nicht unterstütztes Spielstandformat; Datei unverändert.".into());
    }
    // Rollback journal is removed by SQLite after commit; no growing WAL chain.
    db.pragma_update(None, "journal_mode", "DELETE")
        .map_err(data_error)?;
    db.pragma_update(None, "synchronous", "EXTRA")
        .map_err(data_error)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(data_error)?;
    tx.pragma_update(None, "application_id", APPLICATION)
        .map_err(data_error)?;
    tx.pragma_update(None, "user_version", file_version)
        .map_err(data_error)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS current_save (slot INTEGER PRIMARY KEY CHECK(slot=1), version INTEGER NOT NULL, world_id TEXT NOT NULL, date TEXT NOT NULL, trading_days INTEGER NOT NULL, checksum BLOB NOT NULL, payload BLOB NOT NULL);").map_err(data_error)?;
    tx.execute("INSERT INTO current_save VALUES(1,?1,?2,?3,?4,?5,?6) ON CONFLICT(slot) DO UPDATE SET version=excluded.version,world_id=excluded.world_id,date=excluded.date,trading_days=excluded.trading_days,checksum=excluded.checksum,payload=excluded.payload", params![file_version,w.config.world_id,w.finance.opening.datum,days,hash,payload]).map_err(data_error)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS history_binding (slot INTEGER PRIMARY KEY CHECK(slot=1),payload TEXT NOT NULL,checksum BLOB NOT NULL); DELETE FROM history_binding;").map_err(data_error)?;
    if let Some(metadata) = metadata {
        let text = serde_json::to_string(metadata).map_err(data_error)?;
        tx.execute(
            "INSERT INTO history_binding VALUES(1,?1,?2)",
            params![text, Sha256::digest(text.as_bytes()).to_vec()],
        )
        .map_err(data_error)?;
    }
    hook(SavePhase::BeforeCommit);
    tx.commit().map_err(data_error)?;
    hook(SavePhase::Committed);
    profile("save_checksum_sqlite_commit", stage);
    Ok(SaveInfo {
        hour:w.daily.clock.as_ref().map_or(0,|c|c.hour),
        step:crate::world_clock::step_id(w),
        world_id: w.config.world_id.clone(),
        name: w.config.world_name.clone(),
        date: w.finance.opening.datum[..10].into(),
        trading_days: w.daily.trading_days,
        path: path.display().to_string(),
        bytes: std::fs::metadata(path).map_or(0, |m| m.len()),
    })
}
pub fn load(path: &Path) -> Result<GenesisWorld, String> {
    load_with_history(path).map(|(world, _)| world)
}
pub fn load_with_history(path: &Path) -> Result<(GenesisWorld, Option<serde_json::Value>), String> {
    load_with_access(path, false)
}
/// Inspect an immutable reference without SQLite recovery writes. Normal user
/// loading still uses the recovery-capable path above.
pub fn inspect_readonly(path: &Path) -> Result<(GenesisWorld, Option<serde_json::Value>), String> {
    load_with_access(path, true)
}
// This decoder is local to loading saves. The writer and history compression
// still use flate2, so existing gzip bytes and archive behavior stay unchanged.
fn inflate_save(payload: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    inflate_save_inner(payload,limit,false)
}
fn inflate_save_exact(payload:&[u8],limit:usize)->Result<Vec<u8>,String>{inflate_save_inner(payload,limit,true)}
fn inflate_save_inner(payload: &[u8], limit: usize, exact:bool) -> Result<Vec<u8>, String> {
    let hint=payload.get(payload.len().saturating_sub(4)..)
        .and_then(|v|<[u8;4]>::try_from(v).ok()).map(u32::from_le_bytes).unwrap_or(0) as usize;
    // ISIZE is only an allocation hint. Never trust it for completion, CRC or
    // the expanded-size limit, including when it is forged or wraps at4GiB.
    let capacity=if hint<=limit && hint<=payload.len().saturating_mul(4) {hint.saturating_add(1)} else {64*1024};
    let ceiling=limit.saturating_add(1);
    let mut output=vec![0;capacity.max(1).min(ceiling)];
    let mut decoder=zlib_rs::Inflate::new(true,31);
    loop {
        let consumed=decoder.total_in() as usize;
        let written=decoder.total_out() as usize;
        let status=decoder.decompress(&payload[consumed..],&mut output[written..],zlib_rs::InflateFlush::Finish)
            .map_err(|e|data_error(e.as_str()))?;
        let next=decoder.total_out() as usize;
        if next>limit {return Err("Der Spielstand überschreitet die unterstützte Größe.".into());}
        if status==zlib_rs::Status::StreamEnd {
            if exact&&decoder.total_in()as usize!=payload.len(){return Err(data_error("Zusätzliche Daten nach komprimiertem Block."));}
            // Gzip CRC and ISIZE have been verified by the decoder. As with
            // GzDecoder, stop at the first member; do not interpret trailing data.
            output.truncate(next);return Ok(output);
        }
        if decoder.total_in() as usize==consumed && next==written {
            return Err(data_error("Unvollständiger Gzip-Spielstand."));
        }
        if next==output.len() {
            output.resize(output.len().saturating_mul(2).max(64*1024).min(ceiling),0);
        }
    }
}
fn load_with_access(path: &Path, readonly: bool) -> Result<(GenesisWorld, Option<serde_json::Value>), String> {
    let total = Instant::now();
    let stage = Instant::now();
    if !path.is_file() {
        return Err("Kein gespeicherter Spielstand vorhanden.".into());
    }
    // Read/write without CREATE permits SQLite's hot-journal recovery after a
    // killed writer. Loading never starts a transaction that replaces the save.
    let db = Connection::open_with_flags(
        path,
        (if readonly { OpenFlags::SQLITE_OPEN_READ_ONLY } else { OpenFlags::SQLITE_OPEN_READ_WRITE }) | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(data_error)?;
    db.busy_timeout(Duration::from_secs(2))
        .map_err(data_error)?;
    db.execute_batch("BEGIN").map_err(data_error)?;
    let app: i32 = db
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(data_error)?;
    let version: i32 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(data_error)?;
    if app != APPLICATION || !supported_version(version) {
        return Err("Diese Spielstandversion wird nicht unterstützt.".into());
    }
    let file_version = version;
    enum Expanded { Json(Vec<u8>), Compact([Vec<u8>;3]) }
    let (id,date,days,expanded) = {
        let mut query=db.prepare("SELECT version,world_id,date,trading_days,checksum,payload FROM current_save WHERE slot=1 AND length(payload)<=?1").map_err(data_error)?;
        let mut rows=query.query([MAX_COMPRESSED as i64]).map_err(data_error)?;
        let row=rows.next().map_err(data_error)?.ok_or_else(||data_error("Kein vollständiger Spielstand vorhanden."))?;
        let version:i32=row.get(0).map_err(data_error)?;
        let id:String=row.get(1).map_err(data_error)?;let date:String=row.get(2).map_err(data_error)?;let days:i64=row.get(3).map_err(data_error)?;
        let hash=row.get_ref(4).map_err(data_error)?.as_blob().map_err(data_error)?;
        let payload=row.get_ref(5).map_err(data_error)?.as_blob().map_err(data_error)?;
        profile("load_sqlite", stage);
        let stage=Instant::now();
        if version!=file_version || Sha256::digest(payload).as_slice()!=hash {
            return Err("Beschädigter oder nicht unterstützter Spielstand.".into());
        }
        profile("load_checksum",stage);
        let stage=Instant::now();
        let expanded=if matches!(file_version,COMPACT_FILE_VERSION|COMPACT_HISTORY_FILE_VERSION){Expanded::Compact(compact::expand(payload)?)}else{Expanded::Json(inflate_save(payload,MAX_EXPANDED as usize)?)};
        profile("load_decompression",stage);
        (id,date,days,expanded)
        // The borrowed SQLite blob and its statement are released here, before
        // constructing the world; no second owned compressed blob is allocated.
    };
    let stage = Instant::now();
    let mut w = match &expanded {Expanded::Json(json)=>decode_json(json)?,Expanded::Compact(blocks)=>compact::decode(blocks)?};
    profile("load_json_validation", stage);
    let stage=Instant::now();drop(expanded);profile("load_release_json",stage);
    let stage=Instant::now();
    if w.config.world_id != id
        || w.finance.opening.datum != date
        || i64::try_from(w.daily.trading_days).ok() != Some(days)
    {
        return Err("Widersprüchlicher Spielstand.".into());
    }
    // UI pause is separate from the economic engine's margin-call halt flag.
    w.daily.running = false;
    let metadata = history_metadata(&db)?;
    if history_required(file_version) && metadata.is_none() {
        return Err("Die erforderliche Historienbindung fehlt im Spielstand.".into());
    }
    profile("load_envelope_history",stage);
    profile("load_total",total);
    Ok((w, metadata))
}

fn history_metadata(db: &Connection) -> Result<Option<serde_json::Value>, String> {
    let table: i64 = db
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='history_binding'",
            [],
            |r| r.get(0),
        )
        .map_err(data_error)?;
    if table == 0 {
        return Ok(None);
    }
    let mut q = db
        .prepare("SELECT payload,checksum FROM history_binding WHERE slot=1")
        .map_err(data_error)?;
    let mut rows = q.query([]).map_err(data_error)?;
    let Some(row) = rows.next().map_err(data_error)? else {
        return Ok(None);
    };
    let text: String = row.get(0).map_err(data_error)?;
    let hash: Vec<u8> = row.get(1).map_err(data_error)?;
    if Sha256::digest(text.as_bytes()).as_slice() != hash {
        return Err("Beschädigte Historienbindung im Spielstand.".into());
    }
    serde_json::from_str(&text).map(Some).map_err(data_error)
}
pub fn read_history_metadata(path: &Path) -> Result<Option<serde_json::Value>, String> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(data_error)?;
    db.busy_timeout(Duration::from_secs(2))
        .map_err(data_error)?;
    db.execute_batch("BEGIN").map_err(data_error)?;
    let app: i32 = db
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(data_error)?;
    let version: i32 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(data_error)?;
    if app != APPLICATION || !supported_version(version) {
        return Err("Unbekannter Spielstand; Historienbereinigung ausgesetzt.".into());
    }
    let metadata = history_metadata(&db)?;
    if history_required(version) && metadata.is_none() {
        return Err("Die erforderliche Historienbindung fehlt im Spielstand.".into());
    }
    Ok(metadata)
}

pub(crate) mod key_map {
    use serde::{Deserialize, Serialize};
    use std::collections::HashMap;
    type Key = (String, String);
    pub fn serialize<S: serde::Serializer>(
        map: &HashMap<Key, u64>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        let mut entries: Vec<_> = map.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        entries.serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<HashMap<Key, u64>, D::Error> {
        let entries = Vec::<(Key, u64)>::deserialize(d)?;
        let len = entries.len();
        let map: HashMap<_, _> = entries.into_iter().collect();
        if map.len() != len {
            return Err(serde::de::Error::custom("Doppelte Fondsreferenz."));
        }
        Ok(map)
    }
}

impl crate::world_start::WorldSession {
    pub fn save(&self, id: &str, path: &Path) -> Result<SaveInfo, String> {
        save(path, self.investor_world(id)?)
    }
    pub fn load(&mut self, path: &Path) -> Result<crate::world_start::WorldSummary, String> {
        let candidate = load(path)?;
        let summary = candidate.summary();
        self.world = Some(candidate);
        Ok(summary)
    }
}

#[cfg(test)]
#[path = "checkpoint_tests.rs"]
mod tests;

// W83 isolated format experiment; never included in the desktop/application.
#[cfg(test)]
#[path = "checkpoint_compact_prototype.rs"]
mod compact_prototype;
