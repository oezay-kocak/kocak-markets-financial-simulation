#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use kocak_engine::{
    countries::CountryDefinition,
    world_config::WorldGenerationConfig,
    world_start::WorldSummary,
};
use kocak_history::runtime::ApplicationSession as WorldSession;
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};
use tauri::Manager;
#[cfg(feature = "acceptance-checks")]
mod acceptance;
mod generation_job;
mod analysis;
mod hour_preparation;
use hour_preparation::{prepare_next_hour,publish_next_hour,discard_next_hour};
#[cfg(debug_assertions)]
mod shell_check;
fn stop_session(session: &mut WorldSession) {
    if let Some(w) = session.summary() {
        let _ = session.set_running(&w.world_id, false);
    }
    if let Err(error) = session.finish_retired_world() { eprintln!("{error}"); }
}

#[tauri::command]
fn countries(state:tauri::State<'_,Mutex<WorldSession>>) -> Result<Vec<CountryDefinition>,String> {
    let s=state.lock().map_err(|_|"Die Welt ist momentan nicht verfügbar.")?;
    match s.summary(){Some(w)=>Ok(kocak_engine::countries::for_finance(&s.investor_world(&w.world_id)?.finance)),None=>Ok(kocak_engine::countries::definitions(1))}
}

#[tauri::command]
fn default_world_config() -> WorldGenerationConfig {
    WorldGenerationConfig::new_world()
}
#[tauri::command(async)]
fn shell_view(
    world_id: String,
    displayed: Vec<(String, String)>,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::shell_view::ShellView, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    kocak_engine::shell_view::view(s.investor_world(&world_id)?, &displayed)
}

#[tauri::command(async)]
fn create_world(
    config: WorldGenerationConfig,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<WorldSummary, String> {
    let config = normalize_config(config)?;
    state
        .lock()
        .map_err(|_| "Die laufende Welt ist momentan nicht verfügbar.".to_owned())?
        .start(config)
}
fn normalize_config(config: WorldGenerationConfig) -> Result<WorldGenerationConfig, String> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    let config = config.normalized(
        || {
            format!(
                "world-{}-{}",
                now.as_nanos(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            )
        },
        || {
            chrono::DateTime::<chrono::Utc>::from_timestamp(
                now.as_secs() as i64,
                now.subsec_nanos(),
            )
            .unwrap()
            .to_rfc3339()
        },
    )?;
    Ok(config)
}
#[tauri::command(async)]
fn begin_generation(
    config: WorldGenerationConfig,
    jobs: tauri::State<'_, generation_job::Shared>,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<generation_job::Snapshot, String> {
    let config = normalize_config(config)?;
    let session = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    generation_job::begin(config, &jobs, &session)
}
#[tauri::command(async)]
fn generation_status(
    job_id: String,
    jobs: tauri::State<'_, generation_job::Shared>,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<generation_job::Snapshot, String> {
    let mut session = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    generation_job::status(&job_id, &jobs, &mut session)
}
#[tauri::command(async)]
fn cancel_generation(
    job_id: String,
    jobs: tauri::State<'_, generation_job::Shared>,
) -> Result<generation_job::Snapshot, String> {
    generation_job::cancel(&job_id, &jobs)
}

#[tauri::command]
fn world_summary(
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<Option<WorldSummary>, String> {
    Ok(state
        .lock()
        .map_err(|_| "Die laufende Welt ist momentan nicht verfügbar.".to_owned())?
        .summary())
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    #[cfg(debug_assertions)]
    if args.get(1).is_some_and(|s| s == "--check-shell-close") {
        std::process::exit(args.get(2).map_or(2, |p| shell_check::run(p)));
    }
    #[cfg(debug_assertions)]
    if args
        .get(1)
        .is_some_and(|s| s == "--check-generation-control" || s == "--check-generation-cancel")
    {
        let cancel = args[1] == "--check-generation-cancel";
        let code = args
            .get(2)
            .map_or(2, |path| generation_job::check_control(path, cancel));
        std::process::exit(code);
    }
    if args.get(1).is_some_and(|s| s == "--generate-world") {
        let code = args.get(2).map_or(2, |path| generation_job::worker(path));
        std::process::exit(code);
    }
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(feature = "acceptance-checks")]
    if let Err(e) = acceptance::configure(&args, &mut context) {
        eprintln!("{e}");
        std::process::exit(2);
    }
    tauri::Builder::default()
        .manage(std::sync::Arc::new(Mutex::new(
            generation_job::Control::default(),
        )))
        .setup(|app| {
            #[cfg(feature = "acceptance-checks")]
            let check_root = acceptance::session_root();
            #[cfg(not(feature = "acceptance-checks"))]
            let check_root: Option<std::path::PathBuf> = None;
            app.manage(analysis::Slots::default());
            app.manage(Mutex::new(hour_preparation::Control::default()));
            app.manage(Mutex::new(WorldSession::new(
                check_root.unwrap_or(app.path().app_data_dir()?),
                app.path().resource_dir()?.join("duckdb.dll"),
            )));
            #[cfg(feature = "acceptance-checks")]
            acceptance::build_window(app.handle())?;
            #[cfg(feature = "acceptance-checks")]
            acceptance::watchdog(app.handle().clone());
            Ok(())
        })
        .on_page_load(|webview, payload| {
            #[cfg(feature = "acceptance-checks")]
            acceptance::page_load(webview, payload);
            #[cfg(not(feature = "acceptance-checks"))]
            let _ = (webview, payload);
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                if let Err(e) = generation_job::shutdown(&window.state::<generation_job::Shared>())
                {
                    eprintln!("{e}");
                }
                if let Ok(mut session) = window.state::<Mutex<WorldSession>>().lock() {
                    stop_session(&mut session);
                }
            }
        })
        .invoke_handler({
            let standard:fn(tauri::ipc::Invoke<tauri::Wry>)->bool = tauri::generate_handler![
                countries,
                shell_view,
                default_world_config,
                create_world,
                world_summary,
                advance_world,
                advance_hour,
                advance_hour_display,
                prepare_next_hour,
                publish_next_hour,
                discard_next_hour,
                advance_display,
                set_world_running,
                investor_view,
                investor_assets,
                investor_preview,
                investor_order,
                investor_fx_preview,
                financing_view,
                save_world,
                load_world,
                history_series,
                financial_markets,
                financial_market_brief,
                financial_detail,
                financial_chart,
                financial_overview,
                financial_forex,
                financial_bonds,
                macro_overview,
                country_detail,
                country_charts,
                country_metric,
                global_overview,
                global_detail,
                economic_calendar,
                calendar_detail,
                supply_rows,
                supply_detail,
                trade_map,
                news_view,
                begin_generation,
                generation_status,
                cancel_generation
            ];
            move |invoke: tauri::ipc::Invoke<tauri::Wry>| {
                #[cfg(feature = "acceptance-checks")]
                if invoke.message.command() == "acceptance_report" {
                    return acceptance::handler(invoke);
                }
                standard(invoke)
            }
        })
        .run(context)
        .expect("Desktop application failed");
}

#[tauri::command(async)]
fn financial_markets(
    world_id: String,
    request: kocak_engine::finance_view::MarketRequest,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::finance_view::MarketPage, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::finance_view::markets(
        s.investor_world(&world_id)?,
        &request,
    ))
}
#[tauri::command(async)]
fn financial_market_brief(
    world_id: String,
    selection: Option<kocak_engine::finance_view::BriefSelection>,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::finance_view::MarketBrief, String> {
    let s = state.lock().map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::finance_view::market_brief(
        s.investor_world(&world_id)?,
        selection.as_ref(),
    ))
}

#[tauri::command(async)]
fn financial_detail(
    world_id: String,
    kind: String,
    ticker: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::finance_view::AssetDetail, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    kocak_engine::finance_view::detail(s.investor_world(&world_id)?, &kind, &ticker)
}
#[tauri::command]
async fn financial_chart(world_id:String,kind:String,ticker:String,range:usize,quantity:Option<String>,app:tauri::AppHandle)->Result<kocak_engine::finance_chart::ChartView,String>{
    analysis::run(app,move|s|s.prepare_financial(&world_id,&kind,&ticker,range,quantity.as_deref()),|p|p.execute()).await
}

#[tauri::command(async)]
fn financial_overview(
    world_id: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<serde_json::Value, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    let w = s.investor_world(&world_id)?;
    Ok(
        serde_json::json!({"strengths":kocak_engine::finance_view::currency_strengths(w),"portfolio":kocak_engine::finance_view::portfolio_extra(w),"labels":kocak_engine::finance_view::display_labels()}),
    )
}
#[tauri::command(async)]
fn financial_forex(
    world_id: String,
    request: kocak_engine::forex_view::Request,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::forex_view::Page, String> {
    let s = state.lock().map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::forex_view::page(s.investor_world(&world_id)?, &request))
}
#[tauri::command(async)]
fn financial_bonds(
    world_id: String,
    request: kocak_engine::finance_view::BondRequest,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<serde_json::Value, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::finance_view::bonds(
        s.investor_world(&world_id)?,
        &request,
    ))
}

#[tauri::command(async)]
fn macro_overview(
    world_id: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::country_view::MacroView, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::country_view::overview(
        s.investor_world(&world_id)?,
    ))
}
#[tauri::command(async)]
fn country_detail(
    world_id: String,
    region: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::country_view::CountryDetail, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    kocak_engine::country_view::detail(s.investor_world(&world_id)?, &region)
}
#[tauri::command]
async fn country_charts(world_id:String,region:String,range:usize,property:Option<bool>,app:tauri::AppHandle)->Result<Vec<kocak_engine::country_view::CountryChart>,String>{
    analysis::run(app,move|s|s.prepare_country(&world_id,&region,range).map(|p|p.select_property(property.unwrap_or(false))),|p|p.execute()).await
}

#[tauri::command(async)]
fn country_metric(
    world_id: String,
    region: String,
    kind: String,
    code: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::country_view::RegionalDetail, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    kocak_engine::country_view::regional_detail(s.investor_world(&world_id)?, &region, &kind, &code)
}

#[tauri::command(async)]
fn global_overview(
    world_id: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::global_view::GlobalOverview, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::global_view::overview(
        s.investor_world(&world_id)?,
    ))
}

#[tauri::command(async)]
fn news_view(
    world_id: String,
    query: String,
    category: String,
    priority: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::news_view::NewsView, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::news_view::overview(
        s.investor_world(&world_id)?,
        &query,
        &category,
        &priority,
    ))
}

#[tauri::command(async)]
fn supply_rows(
    world_id: String,
    kind: String,
    search: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<Vec<kocak_engine::supply_view::SupplyRow>, String> {
    if !["Commodity", "Processed Product", "Service", "Imbalance"].contains(&kind.as_str()) {
        return Err("Unbekannter Lieferkettenfilter.".into());
    }
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(
        kocak_engine::supply_view::rows(s.investor_world(&world_id)?)
            .into_iter()
            .filter(|r| kocak_engine::supply_view::matches(r, &kind, &search))
            .collect(),
    )
}
#[tauri::command]
async fn supply_detail(world_id:String,code:String,app:tauri::AppHandle)->Result<kocak_engine::supply_view::SupplyDetail,String>{
    analysis::run(app,move|s|s.prepare_supply(&world_id,&code),|p|p.execute()).await
}

#[tauri::command(async)]
fn trade_map(
    world_id: String,
    code: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::supply_view::TradeMap, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    kocak_engine::supply_view::trade_map(s.investor_world(&world_id)?, &code)
}
#[tauri::command]
async fn global_detail(world_id:String,key:String,range:usize,app:tauri::AppHandle)->Result<kocak_engine::global_view::GlobalDetail,String>{
    analysis::run(app,move|s|s.prepare_global(&world_id,&key,range),|p|p.execute()).await
}

#[tauri::command(async)]
fn economic_calendar(
    world_id: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<Vec<kocak_engine::calendar::EconomicCalendarItem>, String> {
    let s = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    kocak_engine::global_view::calendar(s.investor_world(&world_id)?)
}
#[tauri::command]
async fn calendar_detail(world_id:String,history_key:String,app:tauri::AppHandle)->Result<kocak_engine::calendar::EconomicCalendarItem,String>{
    analysis::run(app,move|s|s.prepare_calendar(&world_id,&history_key),|p|p.execute()).await
}

#[tauri::command(async)]
fn save_world(
    world_id: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::checkpoint::SaveInfo, String> {
    let mut session = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    session.save(&world_id)
}

#[tauri::command(async)]
fn load_world(state: tauri::State<'_, Mutex<WorldSession>>) -> Result<WorldSummary, String> {
    state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?
        .load()
}

#[tauri::command]
async fn history_series(world_id:String,request:kocak_history::series::SeriesRequest,app:tauri::AppHandle)->Result<Vec<kocak_history::series::SeriesPoint>,String>{
    analysis::run(app,move|s|s.prepare_history(&world_id,&[request]),|p|p.execute().map(|mut rows|rows.remove(0))).await
}

#[tauri::command(async)]
fn advance_hour(world_id:String,expected_step:u64,automatic:bool,state:tauri::State<'_,Mutex<WorldSession>>)->Result<WorldSummary,String>{state.lock().map_err(|_|"Die Welt ist momentan nicht verfügbar.")?.advance_hour(&world_id,expected_step,automatic)}
#[tauri::command]
async fn advance_hour_display(world_id:String,expected_step:u64,automatic:bool,requests:Vec<kocak_history::display::ViewRequest>,app:tauri::AppHandle)->Result<kocak_history::display::DayFrame,String>{analysis::advance_step_display(app,world_id,expected_step,automatic,requests,true,Some(expected_step)).await}

#[tauri::command(async)]
fn advance_world(
    world_id: String,
    expected_day: u64,
    expected_step:Option<u64>,
    automatic: bool,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<WorldSummary, String> {
    let mut session=state.lock().map_err(|_| "Die laufende Welt ist momentan nicht verfügbar.".to_owned())?;
    if let Some(step)=expected_step{if kocak_engine::world_clock::step_id(session.investor_world(&world_id)?)!=step{return Err("Der Zeitschritt gehört zu einem veralteten Stundenstand.".into());}}
    session.advance(&world_id, expected_day, automatic)
}
#[tauri::command]
async fn advance_display(world_id:String,expected_day:u64,expected_step:Option<u64>,automatic:bool,requests:Vec<kocak_history::display::ViewRequest>,app:tauri::AppHandle)->Result<kocak_history::display::DayFrame,String>{
    analysis::advance_display(app,world_id,expected_day,automatic,requests,expected_step).await
}
#[tauri::command(async)]
fn set_world_running(
    world_id: String,
    running: bool,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<WorldSummary, String> {
    state
        .lock()
        .map_err(|_| "Die laufende Welt ist momentan nicht verfügbar.".to_owned())?
        .set_running(&world_id, running)
}

#[tauri::command(async)]
fn investor_view(
    world_id: String,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::investor_view::InvestorView, String> {
    let session = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::investor_view::snapshot(
        session.investor_world(&world_id)?,
    ))
}
#[tauri::command(async)]
fn financing_view(world_id:String,issuer_type:String,region:String,search:String,offset:usize,state:tauri::State<'_,Mutex<WorldSession>>) -> Result<kocak_engine::investor_financing::FinancingView,String> {
    let session=state.lock().map_err(|_|"Die Welt ist momentan nicht verfügbar.")?;
    kocak_engine::investor_financing::view(session.investor_world(&world_id)?,&issuer_type,&region,&search,offset)
}
#[tauri::command(async)]
fn investor_assets(
    world_id: String,
    kind: String,
    search: String,
    offset: usize,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::investor_view::AssetPage, String> {
    let session = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::investor_view::assets(
        session.investor_world(&world_id)?,
        &kind,
        &search,
        offset,
    ))
}
#[tauri::command(async)]
fn investor_preview(
    world_id: String,
    ticker: String,
    side: String,
    quantity: f64,
    leverage: u32,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<kocak_engine::investor_trading::TradePreview, String> {
    let session = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    Ok(kocak_engine::investor_trading::preview(
        session.investor_world(&world_id)?,
        &ticker,
        &side,
        quantity,
        leverage,
    ))
}
#[tauri::command(async)]
fn investor_order(world_id:String,order:kocak_engine::investor_trading::InvestorOrder,expected_step:Option<u64>,state:tauri::State<'_,Mutex<WorldSession>>)->Result<WorldSummary,String>{
 let mut session=state.lock().map_err(|_|"Die Welt ist momentan nicht verfügbar.")?;
 if let Some(step)=expected_step{if kocak_engine::world_clock::step_id(session.investor_world(&world_id)?)!=step{return Err("Der Auftrag gehört zu einem veralteten Stundenstand.".into());}}
 session.investor_order(&world_id,order)
}

#[tauri::command(async)]
fn investor_fx_preview(
    world_id: String,
    source: String,
    target: String,
    amount: f64,
    state: tauri::State<'_, Mutex<WorldSession>>,
) -> Result<f64, String> {
    let session = state
        .lock()
        .map_err(|_| "Die Welt ist momentan nicht verfügbar.")?;
    kocak_engine::investor_trading::exchange_preview(
        session.investor_world(&world_id)?,
        &source,
        &target,
        amount,
    )
}
