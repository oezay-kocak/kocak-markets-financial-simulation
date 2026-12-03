//! V1 ordered world evolution followed by isolated player accounting.
use crate::{world_config::WorldMode, world_start::GenesisWorld};
use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DailyState {
    #[serde(default,skip_serializing_if="Option::is_none",deserialize_with="crate::checkpoint::load_prices_json")]
    pub prices:Option<crate::prices::State>,
    #[serde(default,skip_serializing_if="Option::is_none",deserialize_with="crate::checkpoint::load_releases_json")]
    pub releases:Option<crate::releases::State>,
    #[serde(default,skip_serializing_if="Option::is_none",deserialize_with="crate::checkpoint::load_clock")]
    pub clock:Option<crate::world_clock::Clock>,
    #[serde(skip)]
    pub phase_timings: Vec<(String, f64)>,
    #[serde(skip)]
    phase_started: Option<std::time::Instant>,
    pub running: bool,
    pub trading_days: u64,
    pub last_completed: Option<String>,
    pub event_duration: Option<i64>,
    pub bond_refresh_cursor: Option<usize>,
    pub phases: Vec<String>,
    pub retired_companies: HashSet<String>,
    #[serde(deserialize_with="crate::checkpoint::load_fund_cache_json")]
    pub fund_cache: crate::fund_daily::FundCache,
    pub politics_months: Vec<Value>,
    pub player_news: Vec<Value>,
    pub player_rng: Option<crate::python_random::PythonRandom>,
    #[serde(default)]
    pub player_events: Vec<crate::investor_types::PlayerEvent>,
    pub bond_archive: Vec<Value>,
    pub bond_archive_count: u64,
}
pub fn today(world: &GenesisWorld) -> NaiveDate {
    NaiveDate::parse_from_str(&world.finance.opening.datum[..10], "%Y-%m-%d").expect("V1 date")
}
pub fn date_label(date: NaiveDate) -> String {
    date.format("%d.%m.%Y").to_string()
}
pub fn date_time(date: NaiveDate) -> String {
    format!("{date}T00:00:00")
}
pub fn add_news(world: &mut GenesisWorld, text: String, category: &str) {
    if text.contains("Gewinn") || text.contains("Verlust") {
        return;
    }
    let date = date_label(today(world));
    let news = &mut world.finance.opening.status.news;
    news.insert(0, json!([date, text, category]));
    news.truncate(50);
}
fn phase(world: &mut GenesisWorld, name: &str) {
    let now = std::time::Instant::now();
    if let Some(start) = world.daily.phase_started.replace(now) {
        world.daily.phase_timings.push((
            name.into(),
            now.duration_since(start).as_secs_f64() * 1000.0,
        ));
    }
    world.daily.phases.push(name.into());
}
pub fn observer_guard(world: &GenesisWorld) -> Result<(), String> {
    if world.config.mode==WorldMode::Established&&!crate::world_config::SUPPORTED_PREHISTORY_YEARS.contains(&world.config.prehistory_years) {return Err("Ungültige Vorgeschichte.".into());}
    let p = &world.finance.opening.player;
    if !p.bargeld.is_finite()
        || p.forex_depot
            .values()
            .chain(p.kredite.values())
            .any(|v| !v.is_finite())
        || p.depot
            .values()
            .any(|p| !p.stueck.is_finite() || !p.kaufkurs.is_finite())
        || p.perpetuals.values().any(|p| {
            !p.margin.is_finite()
                || !p.groesse.is_finite()
                || !p.einstiegskurs.is_finite()
                || p.hebel == 0
        })
    {
        return Err("Ungültige Anlegerbestände; die Welt wurde nicht verändert.".into());
    }
    Ok(())
}
pub fn open_day(world: &mut GenesisWorld) -> Result<(), String> {
    observer_guard(world)?;
    if !world.finance.opening.status.active || world.finance.opening.status.spiel_pausiert {
        return Ok(());
    }
    let date = today(world);
    crate::fiscal_policy::begin_day(&mut world.finance,date);
    crate::resources::begin_day(&mut world.finance,date);
    crate::energy::begin_day(&mut world.finance,date);
    world.daily.phase_timings.clear();
    world.daily.phase_started = Some(std::time::Instant::now());
    world.daily.phases.clear();
    let factors=world.daily.prices.as_ref().map(|s|s.countries.iter().map(|c|c.cpi/100.).collect::<Vec<_>>());
    crate::households::begin_day_with_prices(&mut world.finance,date,factors.as_deref())?;
    phase(world,"households_begin");
    world.daily.player_events.clear();
    if world
        .politics_calendar
        .get("next_due")
        .and_then(Value::as_str)
        .is_some_and(|due| date.to_string().as_str() >= due)
    {
        crate::politics_daily::process_due(world, date);
        phase(world, "political_events");
    }
    let marker = world.finance.opening.status.last_report_month;
    let key = date.year() * 100 + date.month() as i32;
    let monthly = date.day() == 15
        && marker != key
        && !(date.year() <= 1990 && marker == date.month() as i32);
    if monthly {
        world.finance.opening.status.last_report_month = key;
        if world.daily.releases.is_none(){crate::macro_daily::monthly(world, date);}
        phase(world, "monthly_macro");
        crate::politics_daily::monthly(world, date);
        phase(world, "monthly_politics");
        let reactions=crate::releases::private_begin(world);
        crate::company_daily::monthly(world, date);
        phase(world, "monthly_companies");
        crate::banking::monthly(world,date)?;
        phase(world,"monthly_banking");
        crate::financial_distress::announce(world,date);
        crate::company_daily::lifecycle(world, date);
        phase(world, "monthly_company_lifecycle");
        crate::energy::invest(&mut world.finance,date);
        let growth = crate::python_numeric::sum(
            world
                .finance
                .opening
                .countries
                .iter()
                .map(|c| crate::stable_markets::growth(&c.values)),
        ) / world.finance.opening.countries.len().max(1) as f64;
        let rate = crate::python_numeric::sum(
            world
                .finance
                .opening
                .countries
                .iter()
                .map(|c| c.values.zins),
        ) / world.finance.opening.countries.len().max(1) as f64;
        crate::company_daily::commodities(world, growth);
        phase(world, "monthly_commodities");
        crate::crypto_daily::production_inputs(world);
        crate::real_economy::update(&mut world.finance, date, true, &mut world.economic_shocks);
        crate::company_daily::production_news(world, date);
        phase(world, "monthly_production");
        crate::society_start::workforce_on(&mut world.finance, date, false);
        phase(world, "monthly_workforce");
        crate::crypto_daily::monthly(world, growth, rate);
        phase(world, "monthly_crypto");
        crate::crypto_daily::lifecycle(world, date);
        phase(world, "monthly_crypto_lifecycle");
        crate::releases::private_end(world,reactions);
    }
    phase(world, "monthly_report");
    let old = world.finance.opening.status.aktives_event.clone();
    let changed = crate::events_daily::run(world, date);
    phase(world, "events");
    if changed {
        crate::politics_daily::crisis_changed(world, date, old.as_ref());
        phase(world, "political_pressure");
    }
    crate::macro_daily::global(world, date);
    world.market_regime = crate::world_start::regime(&mut world.finance);
    phase(world, "global_macro");
    if !monthly {
        crate::crypto_daily::production_inputs(world);
        crate::real_economy::update(&mut world.finance, date, false, &mut world.economic_shocks);
        phase(world, "daily_production");
    }
    crate::company_sales::observe(world,date);
    crate::aggregate_activity::observe(world,date);
    phase(world,"company_sales");
    Ok(())
}
pub fn close_day(world:&mut GenesisWorld)->Result<(),String>{
    let date=today(world);
    let credit_rates = world
        .finance
        .opening
        .countries
        .iter()
        .map(|c| (c.country.clone(), c.values.zins))
        .collect();
    let settlement_marks = world
        .derivatives
        .iter()
        .map(|r| (r.ticker.clone(), r.asset.kurs))
        .collect();
    crate::derivative_daily::roll(world, date);
    phase(world, "derivative_rolls");
    if world.daily.releases.is_none() && (date + Duration::days(1)).month() != date.month()
        && world.finance.opening.status.last_policy_date.as_deref() != Some(&date_time(date))
    {
        world.finance.opening.status.last_policy_date = Some(date_time(date));
        crate::macro_daily::policy(world, date);
    }
    crate::investor_accounting::apply_events(world);
    crate::investor_accounting::credit_interest(world, &credit_rates);
    phase(world, "credit_interest");
    crate::investor_accounting::spot_settlements(world);
    phase(world, "spot_derivative_settlements");
    crate::investor_accounting::future_settlements(world, &settlement_marks);
    phase(world, "future_settlements");
    crate::investor_accounting::liquidations(world);
    phase(world, "perpetuals");
    crate::investor_accounting::bonds(world);
    phase(world, "bond_portfolio");
    let worth = crate::investor_market::net_worth(world);
    if worth <= 0.0 {
        world.finance.opening.status.active = false;
        world.finance.opening.status.spiel_pausiert = true;
        world.daily.running = false;
        world.daily.player_news.insert(
            0,
            json!([
                date_label(date),
                " MARGIN CALL: Your net worth is depleted.",
                "ROT"
            ]),
        );
        world.daily.player_news.truncate(50);
    }
    phase(world,"player_value");
    crate::households::finish_day(&mut world.finance,date)?;
    phase(world,"households_flows");
    world.daily.trading_days += 1;
    let history = &mut world.finance.opening.player.wealth_history;
    crate::history_buffer::push(history,(worth,date_label(date)),520);
    world.daily.last_completed = Some(date_time(date));
    world.finance.opening.datum = date_time(date + Duration::days(1));
    Ok(())
}

pub fn event_countries(event: Option<&Value>, country: &str) -> bool {
    event
        .and_then(|e| e.get("laender"))
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(country)))
}
pub fn event_number(event: Option<&Value>, key: &str) -> f64 {
    event
        .and_then(|v| v.get(key))
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}

// Opt-in reference path for paired, headless measurements. No economic state.
pub(crate) fn parallel_economy() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("KM_ECONOMY_SERIAL").is_none())
}
// Opt-in same-program control; no saved state or economic mode.
pub(crate) fn prepared_day_lookups() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("KM_P46_REFERENCE").is_none())
}

pub fn step(world:&mut GenesisWorld)->Result<(),String>{
    if world.daily.clock.is_some(){for _ in 0..(24-world.daily.clock.as_ref().unwrap().hour){crate::world_clock::hour(world)?;}return Ok(());}
    open_day(world)?;
    if !world.finance.opening.status.active||world.finance.opening.status.spiel_pausiert{return Ok(());}
    let date=today(world);
    let investment=crate::investment_impulse::DayImpulses::capture(&world.finance,date);
    phase(world,"investment_impulses");
    crate::bond_daily::update_with_investment(world, date, &investment);
    phase(world, "bond_market");
    crate::market_daily::update_with_investment(world, date, &investment);
    phase(world, "asset_market");
    crate::derivative_daily::update(world, date);
    phase(world, "derivatives");
    close_day(world)
}
