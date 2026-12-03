import { invoke } from "./ipc";
import { preparedInvoke, advancePrepared, mutateDisplay, invalidateDisplay, restoredWorld } from "./display";
export interface TapeItem { ticker:string;asset_type:string;price:number;change:number;ranked:boolean }
export interface ShellView { date:string;cash_gd:number;tape:TapeItem[] }
export const shellView=(worldId:string,displayed:[string,string][])=>preparedInvoke<ShellView>("shell_view",{worldId,displayed});

export interface Country { name: string; currency_name: string; symbol: string; code: string; style: string }
export type WorldMode = "GENESIS" | "HETEROGENEOUS" | "ESTABLISHED";
export interface WorldConfig {
  country_catalog_version?:number;
  mode: WorldMode; seed: number; prehistory_years: number;
  economic_model_version: string; history_schema_version: number; generator_version: number;
  world_id: string; world_name: string; created_at: string;
}
export const countries = () => invoke<Country[]>("countries");
export const defaultWorldConfig = () => invoke<WorldConfig>("default_world_config");
export interface WorldCounts { countries: number; companies: number; commodities: number; products: number; cryptos: number; indices: number; bonds: number; funds: number; derivatives: number }
export interface CountryStartView { name: string; population: number; gdp: number; inflation: number; unemployment: number; policy_rate: number; labor_force: number; labor_demand: number; imports: number; exports: number; main_sector: string; main_bottleneck: string }
export interface WorldSummary { hour:number;step:number; mode?:WorldMode; prehistory_years?:number; world_id: string; running: boolean; trading_days: number; last_completed: string | null; seed: number; date: string; name: string; counts: WorldCounts; market_regime: string; player_cash_gd: number; total_population: number; countries: CountryStartView[] }
export const createWorld = (config: WorldConfig) => mutateDisplay(()=>invoke<WorldSummary>("create_world", { config }), true);
export const worldSummary = () => invoke<WorldSummary | null>("world_summary");
export const advanceWorld = advancePrepared;
export const setWorldRunning = (world: WorldSummary, running: boolean) => mutateDisplay(()=>invoke<WorldSummary>("set_world_running", { worldId: world.world_id, running }), true);
export interface SaveInfo { hour:number;step:number; world_id: string; name: string; date: string; trading_days: number; path: string; bytes: number }
export const saveWorld = (worldId: string) => mutateDisplay(()=>invoke<SaveInfo>("save_world", { worldId }));
export const loadWorld = () => mutateDisplay(()=>invoke<WorldSummary>("load_world"), true).then(restoredWorld);
export interface SeriesRequest { table: string; key_column: string; key: string; value_column: string; semantic_type: "price" | "level" | "rate" | "flow" | "event"; from_date?: string; to_date?: string; pixel_budget?: number }
export interface SeriesPoint { date: string; start?: string; value: number; open: number; high: number; low: number; close: number; resolution: string }
export const historySeries = (worldId: string, request: SeriesRequest) => invoke<SeriesPoint[]>("history_series", { worldId, request });

export interface InvestorQuote { ticker: string; name: string; asset_type: string; region: string; sector: string; price: number; change: number; spot_allowed: boolean; future_allowed: boolean }
export interface AssetPage { total: number; offset: number; rows: InvestorQuote[] }
export interface PositionView { ticker: string; name: string; quantity: number; average_price: number; last_price: number; value_local: number; cost_local: number; pnl_local: number; pnl_percent: number; region: string; sector: string; asset_type: string }
export interface FutureView { position_id: string; ticker: string; direction: string; leverage: number; margin: number; size: number; entry_price: number; last_price: number; pnl_local: number; region: string; liquidation_price: number; expires_at: string | null }
export interface CashView { can_exchange: boolean; currency: string; amount: number; debt: number; amount_gd: number; strength: number }
export interface InvestorView { net_worth_gd: number; total_value_gd: number; total_cost_gd: number; unrealized_pnl_gd: number; unrealized_pnl_percent: number; gross_exposure_gd: number; leveraged_exposure_gd: number; positions: PositionView[]; futures: FutureView[]; cash: CashView[]; bonds: { nominal: number; zins: number; resttage: number; land: string; typ: string; ticker?: string }[]; realized: [string, number][]; wealth_history: [number, string][]; news: [string, string, string][] }
export interface MarketRequest { kind: string; search: string; region: string; group: string; sort: string; descending: boolean; offset: number }
export interface MarketRow extends InvestorQuote { market_cap: number; filter_group: string; watchlist: boolean }
export interface MarketPage { rows: MarketRow[]; total: number; regions: string[]; groups: string[] }
export interface BriefSelection { kind: string; ticker: string }
export interface BriefQuote extends InvestorQuote { unit: string; market_cap_gd: number | null }
export interface MarketBriefData {
  world_id: string; step: number; benchmarks: BriefQuote[]; gainers: BriefQuote[];
  losers: BriefQuote[]; largest: BriefQuote[]; watchlist: BriefQuote[]; selected: BriefQuote | null;
}
export const financialMarketBrief = (worldId: string, selection?: BriefSelection) =>
  preparedInvoke<MarketBriefData>("financial_market_brief", { worldId, selection });
export interface Metric { label: string; value: string | number; unit: string; change: number | null; color: string | null }
export interface SupplyRow { role: string; code: string; name: string; share: number; company_qty: number; supply: number; demand: number; inventories: number; shortage: number; pressure: number; history: number[] }
export interface Allocation { ticker: string; name: string; asset_type: string; weight: number }
export interface ResourceReserves {at:string;known:number;production:number;finds:number;years:number|null;countries:{country:string;known:number;production:number;finds:number;years:number|null;reserve_share:number;production_share:number}[]}
export interface DistressView {status:string;label:string;since:string}
export interface AssetDetail { financial_distress:DistressView|null; resource_reserves?:ResourceReserves|null; corporate_action?:{buyer:string;target:string;buyer_name:string;target_name:string;price:number;total:number;closes:string;status:string}|null; quarterly_report?:{period:string;at:string;revenue:number;profit:number;cash_flow:number;acquisition_cash_flow?:number;final_report?:boolean;eps:number;cash:number;debt:number;equity:number|null;funded?:{investment:number;research:number;capacity:number;innovation:number}|null}|null;report_status?:string; market_status?:{open:boolean;local_time:string;zone:string;offset_minutes:number;next_open:string|null;last_price_at:string|null;nav:number|null}|null; ticker: string; kind: string; name: string; region: string; price: number; change: number; metrics: Metric[]; supply: SupplyRow[]; allocations: Allocation[]; long_interest: number; short_interest: number; long_share: number; short_share: number; squeeze_pressure: number }
export interface FinanceChartPoint { date: string; value: number; open: number; high: number; low: number; close: number; ohlc: boolean }
export interface FinanceChart { points: FinanceChartPoint[]; candles: FinanceChartPoint[]; interval: string; ema: Record<string, number[]>; candle_ema: Record<string, number[]>; performance: number | null }
export interface ForexRow { pair: string; base: string; quote: string; source_pair: string; rate: number; change_percent: number }
export interface BondOffer { symbol: string; issuer: string; issuer_type: string; category: string; region: string; rating: string; price: number; coupon: number; yield_to_maturity: number; maturity_years: number; duration: number; default_risk: number; liquidity: number; maturity_date: string }
export interface BondRequest { category: string; region: string; rating: string; maturity: string; sort: string; descending: boolean; offset: number }
export interface BondPage extends BondRequest { rows: BondOffer[]; total: number; categories: string[]; regions: string[]; ratings: string[]; maturities: string[]; average_yield: number; average_price: number; government: number; corporate: number }
export interface OwnedBondDetail { bond_type: string; issuer: string; region: string; nominal: number; market_value: number; coupon: number; remaining_years: number; duration: number; yield_to_maturity: number; rating: string; default_risk: number; meta: string }
export interface Exposure { bucket: string; name: string; value: number; share: number }
export interface PortfolioExtra { exposures: Exposure[]; region_chart: { name: string; value: number }[]; loans_gd: number; owned_bonds: OwnedBondDetail[]; positions: Record<string, { mode: string; expiry: string }>; futures: Record<string, { name: string; asset_type: string; sector: string; size: number; price: number; pnl: number; value: number }> }
export interface FinancialOverview { strengths: { code: string; region: string; relative: number }[]; labels: Record<string, string>; portfolio: PortfolioExtra }
export const financialMarkets = (worldId: string, request: MarketRequest) => preparedInvoke<MarketPage>("financial_markets", { worldId, request });
export const financialDetail = (worldId: string, kind: string, ticker: string) => preparedInvoke<AssetDetail>("financial_detail", { worldId, kind, ticker });
export const financialChart = (worldId: string, kind: string, ticker: string, range: number, quantity?: string) => preparedInvoke<FinanceChart>("financial_chart", { worldId, kind, ticker, range, quantity });
export interface ForexRequest { search: string; currency: string; sort: string; descending: boolean; offset: number }
export interface ForexPage { world_id: string; step: number; rows: ForexRow[]; total: number; currencies: string[]; strengths: { code: string; region: string; relative: number }[] }
export const financialForex = (worldId: string, request: ForexRequest) => preparedInvoke<ForexPage>("financial_forex", { worldId, request });
export const financialOverview = (worldId: string) => preparedInvoke<FinancialOverview>("financial_overview", { worldId });
export const financialBonds = (worldId: string, request: BondRequest) => preparedInvoke<BondPage>("financial_bonds", { worldId, request });
export interface MacroRow { growth_basis:string; inflation_basis?:string; region: string; gdp: number; growth: number | null; rate: number; inflation: number; unemployment: number; balance_sheet: number; rating: string; default_probability: number }
export interface MacroView { countries: MacroRow[]; average_growth: number | null; average_rate: number; average_inflation: number; average_unemployment: number; average_default_probability: number }
export interface ProductionRow { code: string; name: string; produced: number; demanded: number; gap: number }
export interface CountryTradeRow { code: string; name: string; exports: number; imports: number; net: number; partners: string[] }
export interface SectorRow { sector: string; name: string; focus: number; capacity: number; utilization: number; trend: number }
export interface SocietyView { population: number; birth_rate: number; death_rate: number; population_growth: number | null; population_interval_years: number; population_interval_end: string | null; population_growth_annualized: number | null; unemployment: number; last_aggregation_date: string; working_age: number; employed: number; not_employed: number; labor_demand: number; labor_coverage: number; net_income: number; price_index: number; liquid: number; estimated_deposits?: number; other_reserves?: number; monthly_income: number; planned_consumption: number; planned_savings: number; investment_potential: number; fulfilment: number; completed_month: { date: string; income: number; consumption: number; savings: number; investment_potential: number } | null }
export interface CountryParty { id: string; name: string; mandate_share: number; latest_vote_share: number | null }
export interface PoliticsView { system: string; system_code: string; stability: number; political_stability: number; macro_pressure: number; status: string; government_ids: string[]; executive_id: string | null; ideology: [number, number]; economic_label: string; social_label: string; next_election: string | null; next_review: string | null; result_date: string | null; result_type: string | null; parties: CountryParty[] }
export interface BankRow { financial_distress?:DistressView|null; ticker: string; corporate_loans: number; household_loans: number; deposits: number; equity: number; profit: number; losses: number; deposit_rate: number; corporate_rate: number; household_rate: number; capital_ratio: number | null; health: number }
export interface ResolutionView {corporate_loans:number;household_loans:number;deposits:number;loss:number;count:number;entry_capital:number;last:{ticker:string;name:string;at:string}|null}
export interface BankingView { resolution?:ResolutionView|null; model_version: number; last_report: string | null; month_fraction: number; climate: number; household_access: number; corporate_access: number; loans: number; equity: number; deposits: number; profit: number; build_up: boolean; banks: BankRow[] }
export interface PropertyMarket { stock:number; demand:number; occupied:number; rent:number; price:number; completions:number; construction:number }
export interface PropertyView {period:string;at:string;markets:PropertyMarket[];mortgages:number;mortgage_lgd:number}
export interface EnergyView {day:string|null;mix:number[];generation:number[];sources:string[];production:number;demand:number;imports:number;exports:number;coverage:number;import_dependency:number;price_index:number}
export interface SovereignView {status:string;label:string;last:string|null;buffer:number;need:number;financed:number;draw:number;coverage:number;episode:number;until:string|null;event:{episode:number;at:string;old_debt:number;new_debt:number}|null}
export interface FiscalBudget {effective_on:string;gdp:number;tax:number;planned_quote:number;revenue:number;interest_need:number;interest_paid:number;spending:number;deficit:number}
export interface FiscalPolicyView {effective_on:string;gdp:number;tax:number;revenue:number;spending:number;interest_need:number;interest_paid:number;deficit:number;infrastructure:number;education:number;sector:string|null;subsidy:number;pending:FiscalBudget|null}
export interface CountryDetail { fiscal_policy:FiscalPolicyView|null; sovereign:SovereignView|null; energy:EnergyView|null; property:PropertyView|null; prices?: {current_index:number;basis:string;published:{at:string;measurement:{period:string;index:number;monthly:number;annual:number;basis:string;days:number}}|null}; region: string; subtitle: string; rating: string; default_probability: number; trade_balance: number; import_dependency: number; debt_to_gdp: number; credit_growth: number; population: number; production: ProductionRow[]; trade: CountryTradeRow[]; sectors: SectorRow[]; society: Partial<SocietyView>; banking: BankingView; politics: Partial<PoliticsView> }
export interface CountryChart { key: string; title: string; color: string; unit: string; points: { date: string; value: number }[]; fallback: boolean }
export interface RegionalMetric { label: string; value: number; points: { date: string; value: number }[]; change: number; color: string }
export interface RegionalDetail { region: string; kind: string; code: string; name: string; partners: string[]; metrics: RegionalMetric[] }
export const macroOverview = (worldId: string) => invoke<MacroView>("macro_overview", { worldId });
export const countryDetail = (worldId: string, region: string) => invoke<CountryDetail>("country_detail", { worldId, region });
export const countryCharts = (worldId: string, region: string, range: number, property = false) => invoke<CountryChart[]>("country_charts", { worldId, region, range, property });
export const countryMetric = (worldId: string, region: string, kind: string, code: string) => invoke<RegionalDetail>("country_metric", { worldId, region, kind, code });
export interface GlobalRow { key: string; label: string; current: number; daily: number; monthly: number; display_value: string; daily_text: string; monthly_text: string; impact: string }
export interface GlobalOverview { rows: GlobalRow[]; kpis: GlobalRow[] }
export interface YieldCurveSnapshot { date: string; yields: [number, number, number]; modelled: boolean }
export interface MarketRegimeSnapshot { date: string; regime: string; modelled: boolean }
export interface GlobalDetail { key: string; name: string; current: number; display_value: string; daily: number; daily_text: string; curve: boolean; fallback: boolean; chart: FinanceChart; curve_history?: YieldCurveSnapshot[]; regime_history?: MarketRegimeSnapshot[] }
export interface CalendarItem { basis?:string; price_index?:number|null; monthly_change?:number|null; date: string; time: string; country: string; indicator: string; period: string; actual: number | null; previous: number | null; expected: number; unit: string; history_key: string; history: number[]; surprise: number | null }
export const globalOverview = (worldId: string) => invoke<GlobalOverview>("global_overview", { worldId });
export const globalDetail = (worldId: string, key: string, range: number) => invoke<GlobalDetail>("global_detail", { worldId, key, range });
export const economicCalendar = (worldId: string) => invoke<CalendarItem[]>("economic_calendar", { worldId });
export const calendarDetail = (worldId: string, historyKey: string) => invoke<CalendarItem>("calendar_detail", { worldId, historyKey });

export interface SupplyRow { code:string; name:string; type:string; category:string; supply:number; demand:number; inventories:number; shortage:number; surplus:number; imbalance:number; pressure:number; price:number }
export interface SupplyDetail { row:SupplyRow; produced:number[]; demanded:number[]; produced_change:number; demanded_change:number; countries:[string,number][]; hide_countries:boolean }
export interface TradeMap { geography?:string; countries:{name:string;balance:number;volume:number;position:[number,number]}[]; options:[string,string][]; flows:{source:string;target:string;value:number;direction:string}[]; code:string }
export const supplyRows = (worldId:string, kind:string, search:string) => invoke<SupplyRow[]>("supply_rows",{worldId,kind,search});
export const supplyDetail = (worldId:string, code:string) => invoke<SupplyDetail>("supply_detail",{worldId,code});
export const tradeMap = (worldId:string, code:string) => invoke<TradeMap>("trade_map",{worldId,code});

export interface NewsItem { date:string;topic:string;category:string;headline:string;body:string;priority:string;impact:string;search_text:string;tag:string;color:string|null;topic_color:string;display_headline:string;display_body:string;display_topic:string }
export interface NewsView { rows:NewsItem[];categories:string[];kpis:[string,number][];visible:number[];category:string }
export const newsView = (worldId:string,query:string,category:string,priority:string) => invoke<NewsView>("news_view",{worldId,query,category,priority});

export interface GenerationProgress { stage:string;percent:number;completed:number;total:number;simulation_date:string;elapsed_seconds:number;eta_seconds:number|null }
export interface GenerationJob {job_id:string;status:"running"|"ready"|"completed"|"cancelled"|"failed";progress:GenerationProgress|null;error:string|null;world:WorldSummary|null}
export const beginGeneration = (config:WorldConfig) => invoke<GenerationJob>("begin_generation",{config});
export const generationStatus = async (jobId:string) => {const job=await invoke<GenerationJob>("generation_status",{jobId});if(job.status==="completed")invalidateDisplay();return job;};
export const cancelGeneration = async (jobId:string) => {const job=await invoke<GenerationJob>("cancel_generation",{jobId});if(job.status==="completed")invalidateDisplay();return job;};
export interface TradePreview { ticker: string; side: string; price: number; quantity: number; notional: number; margin: number; leverage: number; region: string; reserve_cost: number | null; liquidation_price: number | null; contract_size: number | null; payout_hint: number | null; is_valid: boolean; message: string; required_amount: number; available_amount: number; max_quantity: number | null }
export type InvestorOrder = { action: "spot"; ticker: string; side: string; quantity: number } | { action: "future_open"; ticker: string; direction: string; leverage: number; margin: number } | { action: "future_close"; position_id: string } | { action: "currency_exchange"; source: string; target: string; amount: number } | { action: "bond_subscribe"; issuer_type:string; issuer:string; years:number; nominal:number } | { action:"loan_borrow" | "loan_repay"; country:string; amount:number };
export const investorView = (worldId: string) => preparedInvoke<InvestorView>("investor_view", { worldId });
export const investorAssets = (worldId: string, kind: string, search: string, offset: number) => invoke<AssetPage>("investor_assets", { worldId, kind, search, offset });
export const investorPreview = (worldId: string, ticker: string, side: string, quantity: number, leverage: number) => preparedInvoke<TradePreview>("investor_preview", { worldId, ticker, side, quantity, leverage });
export const investorOrder = (worldId: string, order: InvestorOrder,expectedStep?:number) => mutateDisplay(()=>invoke<WorldSummary>("investor_order", { worldId, order,expectedStep }));
export interface FinancingOffer { issuer_type: string; issuer: string; name: string; country: string; coupons: number[] }
export interface FinancingView { rows: FinancingOffer[]; total: number; loans: {country:string;available:number;debt:number;rate:number}[] }
export const financingView=(worldId:string,issuerType:string,region:string,search:string,offset:number)=>invoke<FinancingView>("financing_view",{worldId,issuerType,region,search,offset});

export const investorFxPreview = (worldId: string, source: string, target: string, amount: number) => preparedInvoke<number>("investor_fx_preview", { worldId, source, target, amount });
