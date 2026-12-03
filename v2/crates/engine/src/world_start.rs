//! Connected V1 Genesis initialization and the single in-memory world session.
use crate::{
    derivative_opening::{ListedDerivative, initialize_derivatives},
    finance_opening::FinanceOpening,
    python_random::PythonRandom,
    real_economy,
    real_state::{ExtractionCosts, Psychology},
    society_start, world_catalog,
    world_config::{WorldGenerationConfig, WorldMode},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GenesisWorld {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<crate::prehistory::GenerationMetadata>,
    pub daily: crate::daily::DailyState,
    pub config: WorldGenerationConfig,
    pub finance: FinanceOpening,
    pub derivatives: Vec<ListedDerivative>,
    pub market_regime: String,
    pub market_psychology: BTreeMap<String, f64>,
    pub politics_events: Vec<society_start::PoliticsEvent>,
    pub politics_calendar: Value,
    pub economic_shocks: Vec<crate::daily_types::Shock>,
    pub rng: PythonRandom,
}
fn labels(finance: &mut FinanceOpening) {
    for c in &mut finance.market.companies {
        c.asset.sector_code = Some(world_catalog::sector_code(&c.asset.branche));
    }
    for c in &mut finance.opening.commodities {
        c.asset.group_code = Some(world_catalog::group_code(&c.asset.kategorie));
    }
    for f in &mut finance.funds {
        f.asset.group_code = Some(world_catalog::sector_code(&f.asset.branche));
    }
    for i in &mut finance.market.indices {
        i.asset.sector_code = Some(world_catalog::sector_code(&i.asset.branche));
    }
}
pub(crate) fn regime(finance: &mut FinanceOpening) -> String {
    let countries = &finance.opening.countries;
    let n = countries.len() as f64;
    let growth = countries.iter().map(|c| c.values.bip_prozent).sum::<f64>() / n;
    let inflation = countries.iter().map(|c| c.values.inflation).sum::<f64>() / n;
    let unemployment = crate::macro_daily::global_nonemployment(countries);
    let debt = countries.iter().map(|c| c.values.debt_to_gdp).sum::<f64>() / n;
    let liquidity_score = crate::macro_daily::market_liquidity(finance);
    let global = &mut finance.opening.global_macro;
    let curve = global.get("yield_curve_3y10y").copied().unwrap_or(0.008);
    let vix = global.get("vix").copied().unwrap_or(18.0);
    let growth_score = ((growth - 0.012) / 0.035).clamp(-1.0, 1.0);
    let inflation_score = ((inflation - 0.025) / 0.075).clamp(-1.0, 1.0);
    let credit = ((debt - 0.75).max(0.0) * 1.4
        + (unemployment - 0.075).max(0.0) * 5.0
        + (-curve).max(0.0) * 16.0)
        .clamp(0.0, 1.0);
    let risk = (growth_score * 0.35 + liquidity_score * 0.35
        - credit * 0.45
        - (vix - 22.0).max(0.0) / 45.0)
        .clamp(-1.0, 1.0);
    for (key, value) in [
        ("regime_risk_score", risk),
        ("regime_inflation_score", inflation_score),
        ("regime_growth_score", growth_score),
        ("regime_liquidity_score", liquidity_score),
        ("regime_credit_stress", credit),
    ] {
        global.insert(key.into(), value);
    }
    if credit > 0.58 {
        "Credit Stress"
    } else if inflation_score > 0.40 && growth_score < -0.10 {
        "Stagflation"
    } else if growth_score < -0.35 && inflation_score < 0.20 {
        "Deflation Risk"
    } else if risk > 0.30 && liquidity_score > 0.10 {
        "Risk-On"
    } else if inflation_score > 0.35 {
        "Inflation Pressure"
    } else {
        "Balanced"
    }
    .into()
}

pub fn initialize_genesis(mut config: WorldGenerationConfig) -> Result<GenesisWorld, String> {
    if config.mode == WorldMode::Established {
        return Err(
            "Dieser Startmodus ist noch nicht portiert. Bitte Genesis World wählen.".into(),
        );
    }
    if !(0..=2147483647).contains(&config.seed) {
        return Err("Der Seed muss zwischen 0 und 2147483647 liegen.".into());
    }
    config.prehistory_years = 0;
    config.world_name = config.world_name.trim().into();
    let heterogeneous = config.mode == WorldMode::Heterogeneous;
    let roots = if heterogeneous && config.country_catalog_version==0 {
        Some(crate::heterogeneous::generate(config.seed)?)
    } else {
        None
    };
    let mut rng = PythonRandom::new(config.seed);
    if config.country_catalog_version>1 {return Err("Unbekannter Länderkatalog.".into());}
    let mut finance = if config.country_catalog_version==1 {crate::worldstart::initialize(&config,&mut rng)}
        else {crate::finance_opening::initialize_finance_with_roots(&mut rng, roots.as_ref())};
    crate::households::initialize(&mut finance);
    let mut derivatives = initialize_derivatives(&finance);
    labels(&mut finance);
    regime(&mut finance);
    for c in &mut finance.market.companies {
        c.asset.historie.clear();
    }
    for c in &mut finance.market.cryptos {
        c.asset.historie.clear();
    }
    for i in &mut finance.market.indices {
        i.asset.historie.clear();
    }
    for f in &mut finance.funds {
        f.asset.historie.clear();
    }
    for c in &mut finance.opening.commodities {
        c.asset.historie.clear();
    }
    real_economy::production_step(&mut finance);
    society_start::workforce(&mut finance);
    // Required economic fresh-runtime preparation from V1. Existing financial
    // defaults are already present; these calls initialize the missing layers.
    let mut occupied = std::collections::HashSet::new();
    let mut renamed = std::collections::HashMap::new();
    for company in finance
        .market
        .companies
        .iter_mut()
        .filter(|_| !heterogeneous)
    {
        let ticker = crate::companies::unique_ticker(&mut rng, &occupied, &company.asset.name);
        occupied.insert(ticker.clone());
        renamed.insert(company.ticker.clone(), ticker.clone());
        company.ticker = ticker;
    }
    for index in &mut finance.market.indices {
        for (ticker, _) in &mut index.asset.constituents.0 {
            if let Some(next) = renamed.get(ticker) {
                *ticker = next.clone();
            }
        }
    }
    for row in &mut derivatives {
        if row.asset.instrument_type == "Corporate Credit Default Swap" {
            let terms = &mut row.asset.terms;
            if let Some(ticker) = terms.underlying.as_ref().and_then(|old| renamed.get(old)) {
                terms.underlying = Some(ticker.clone());
            }
        }
    }
    for c in &mut finance.market.companies {
        c.asset.psychology = Some(Psychology::default());
        c.asset.rating = if c.asset.rating == "BB" {
            "BBB".into()
        } else {
            crate::ratings::normalize_rating(Some(&c.asset.rating)).into()
        };
    }
    for c in &mut finance.opening.countries {
        c.values.rating = crate::ratings::normalize_rating(Some(&c.values.rating)).into();
    }
    for c in &mut finance.opening.commodities {
        let cost = (c.asset.kurs * 0.42).max(20.0);
        c.asset.extraction = Some(ExtractionCosts {
            extraction_cost: cost,
            previous_extraction_cost: cost,
            extraction_cost_change: 0.0,
        });
        c.asset.psychology = Some(Psychology::default());
    }
    for c in &mut finance.market.cryptos {
        c.asset.psychology = Some(Psychology::default());
    }
    real_economy::production_step(&mut finance);
    labels(&mut finance);
    regime(&mut finance);
    initialize_hedges(&mut finance);
    // ensure_global_macro preserves the supplied defaults and records each
    // metric, replacing the existing point on the same date.
    for (key, value) in &finance.opening.global_macro {
        finance.opening.global_macro_history.insert(
            key.clone(),
            vec![(*value, "01.01.1990".into(), String::new())],
        );
    }
    labels(&mut finance);
    let market_regime = regime(&mut finance);
    crate::bond_opening::refresh_starting_quotes(
        &mut finance.bonds,
        &finance.market.companies,
        &finance.opening.countries,
        &mut rng,
    );
    if heterogeneous || config.country_catalog_version==1 {
        crate::heterogeneous::finalize(&mut finance);
    }
    society_start::initialize_workforce(&mut finance, config.seed, heterogeneous);
    if config.country_catalog_version==1 {crate::worldstart::fit_initial_workforce(&mut finance);}
    let politics_events = if heterogeneous {
        crate::politics_daily::initialize_heterogeneous(&mut finance, config.seed)
    } else {
        society_start::politics(&mut finance, config.seed)
    };
    let market_psychology = [
        "risk_appetite",
        "fear",
        "liquidity_confidence",
        "inflation_fear",
        "recession_fear",
        "speculation",
    ]
    .into_iter()
    .map(|key| (key.into(), 0.0))
    .collect();
    let mut world = GenesisWorld {
        generation: None,
        daily: Default::default(),
        config,
        finance,
        derivatives,
        market_regime,
        market_psychology,
        politics_events,
        politics_calendar: society_start::calendar(),
        economic_shocks: vec![],
        rng,
    };
    if heterogeneous {
        crate::derivative_daily::initial_marks(
            &mut world,
            chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap(),
        );
        crate::politics_daily::rebuild_calendar(&mut world);
    }
    crate::banking::initialize(&mut world.finance,chrono::NaiveDate::from_ymd_opt(1990,1,1).unwrap());
    crate::banking::validate(&world,chrono::NaiveDate::from_ymd_opt(1990,1,1).unwrap())?;
    if world.config.country_catalog_version==1 {world.daily.clock=Some(Default::default());}
    crate::energy::initialize(&mut world);
    if world.config.country_catalog_version==1 { crate::regional_supply::initialize(&mut world.finance, chrono::NaiveDate::from_ymd_opt(1990,1,1).unwrap()); }
    if world.config.country_catalog_version==1 {crate::demand_planning::initialize(&mut world.finance,chrono::NaiveDate::from_ymd_opt(1990,1,1).unwrap());}
    crate::prices::initialize(&mut world);
    if world.config.country_catalog_version==1 {crate::funded_companies::initialize(&mut world.finance);}
    if world.config.country_catalog_version==1 {crate::company_sales::initialize(&mut world.finance);}
    crate::property::initialize(&mut world);
    crate::releases::initialize(&mut world);
    crate::mergers::initialize(&mut world);
    crate::resources::initialize(&mut world);
    if matches!(world.config.economic_model_version.as_str(),"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1") && world.daily.clock.is_some(){crate::financial_distress::initialize(&mut world.finance,chrono::NaiveDate::from_ymd_opt(1990,1,1).unwrap());}
    crate::sovereign::initialize(&mut world);
    crate::bank_resolution::initialize(&mut world);
    crate::fiscal_policy::initialize(&mut world);
    crate::aggregate_activity::initialize(&mut world)?;
    if world.config.country_catalog_version == 1 {
        let date = crate::daily::today(&world);
        crate::macro_daily::public_headlines(&mut world);
        crate::macro_daily::project_yield_curve(&mut world, false);
        world.market_regime = regime(&mut world.finance);
        crate::macro_daily::global_histories(&mut world, date);
    }
    world.validate_start()?;
    Ok(world)
}

pub(crate) fn initialize_hedges(finance: &mut FinanceOpening) {
    use crate::real_state::{HedgeData, HedgeProfile};
    use std::collections::HashSet;
    let data = crate::opening_catalog::catalog();
    for company in &mut finance.market.companies {
        let a = &mut company.asset;
        let mut inputs = HashSet::new();
        for (code, _) in &a.production.output_mix.0 {
            if let Some(recipe) = data
                .recipes
                .iter()
                .find(|r| r.code == *code)
                .filter(|r| !r.inputs.is_empty())
            {
                inputs.extend(recipe.inputs.iter().map(|r| r.code.as_str()));
            } else if let Some(product) = data.products.iter().find(|p| p.code == *code) {
                inputs.extend(product.inputs.iter().map(String::as_str));
            }
        }
        let share = |watched: &[&str]| {
            if inputs.is_empty() {
                0.0
            } else {
                inputs.iter().filter(|c| watched.contains(c)).count() as f64 / inputs.len() as f64
            }
        };
        let energy = share(&["CL", "TTF", "NEWC", "FUEL", "FREIGHT", "SHIP", "AIRF"]);
        let metals = share(&["HG", "LIT", "COB", "NIK", "ALU", "STL", "XPD", "RHD", "XPT"]);
        let logistics = share(&["FREIGHT", "SHIP", "AIRF", "RAIL", "PORT", "WARE", "FUEL"]);
        let sector = a.branche.as_str();
        let base = match sector {
            "Transport und Logistik" => 0.44,
            "Automobil" => 0.36,
            "Chemie" => 0.34,
            "Maschinenbau" => 0.30,
            "Landwirtschaft" => 0.32,
            "Stromerzeuger" => 0.26,
            "Technologie" => 0.24,
            "Finanzen" => 0.42,
            "Immobilien" => 0.30,
            "Einzelhandel" => 0.24,
            _ => 0.16,
        };
        let v = &finance
            .opening
            .countries
            .iter()
            .find(|c| c.country == a.land)
            .unwrap()
            .values;
        let input = (base + energy * 0.22 + metals * 0.14 + logistics * 0.16).clamp(0.0, 0.62);
        let rates = ((if ["Finanzen", "Immobilien", "Stromerzeuger"].contains(&sector) {
            0.28
        } else {
            0.12
        }) + (v.zins - 0.04).max(0.0) * 2.5)
            .clamp(0.0, 0.55);
        let inflation =
            ((if ["Konsumgüter", "Einzelhandel", "Transport und Logistik"].contains(&sector) {
                0.18
            } else {
                0.10
            }) + (v.inflation - 0.03).max(0.0) * 2.0)
                .clamp(0.0, 0.46);
        let credit = ((if sector == "Finanzen" { 0.26 } else { 0.08 })
            + (v.credit.as_ref().map_or(0.02, |c| c.default_probability) - 0.04).max(0.0) * 2.2)
            .clamp(0.0, 0.50);
        let profile = HedgeProfile {
            input_cost: input,
            rates,
            inflation,
            credit,
            event: (input * 0.50 + rates * 0.18 + inflation * 0.20 + credit * 0.12)
                .clamp(0.0, 0.48),
            sector: (input.max(rates).max(inflation) * 0.65).clamp(0.0, 0.42),
            overall: ((input + rates + inflation + credit) / 4.0).clamp(0.0, 0.52),
        };
        let values = vec![
            ("Input Cost".to_owned(), input),
            ("Rates".into(), rates),
            ("Inflation".into(), inflation),
            ("Credit".into(), credit),
        ];
        let label = real_economy::best(&values).unwrap();
        let amount = real_economy::value(&values, label);
        a.hedge = Some(HedgeData {
            hedge_profile: profile,
            hedge_summary: format!("{label} hedge {:.0}%", amount * 100.0),
        });
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct WorldCounts {
    pub countries: usize,
    pub companies: usize,
    pub commodities: usize,
    pub products: usize,
    pub cryptos: usize,
    pub indices: usize,
    pub bonds: usize,
    pub funds: usize,
    pub derivatives: usize,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CountryStartView {
    pub name: String,
    pub population: f64,
    pub gdp: f64,
    pub inflation: f64,
    pub unemployment: f64,
    pub policy_rate: f64,
    pub labor_force: f64,
    pub labor_demand: f64,
    pub imports: f64,
    pub exports: f64,
    pub main_sector: String,
    pub main_bottleneck: String,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct WorldSummary {
    pub mode: WorldMode,
    pub prehistory_years: i32,
    pub world_id: String,
    pub running: bool,
    pub trading_days: u64,
    pub step:u64,
    pub hour:u8,
    pub last_completed: Option<String>,
    pub seed: i64,
    pub date: String,
    pub name: String,
    pub counts: WorldCounts,
    pub market_regime: String,
    pub player_cash_gd: f64,
    pub total_population: f64,
    pub countries: Vec<CountryStartView>,
}
impl GenesisWorld {
    pub fn summary(&self) -> WorldSummary {
        let f = &self.finance;
        WorldSummary {
            mode: self.config.mode,
            prehistory_years: self.config.prehistory_years,
            world_id: self.config.world_id.clone(),
            running: self.daily.running,
            trading_days: self.daily.trading_days,
            step:crate::world_clock::step_id(self),
            hour:self.daily.clock.as_ref().map_or(0,|c|c.hour),
            last_completed: self.daily.last_completed.clone(),
            seed: self.config.seed,
            date: f.opening.datum[..10].into(),
            name: self.config.world_name.clone(),
            counts: WorldCounts {
                countries: f.opening.countries.len(),
                companies: f.market.companies.len(),
                commodities: f.opening.commodities.len(),
                products: f.opening.products.len(),
                cryptos: f.market.cryptos.len(),
                indices: f.market.indices.len(),
                bonds: f.bonds.bonds.len(),
                funds: f.funds.len(),
                derivatives: self.derivatives.len(),
            },
            market_regime: self.market_regime.clone(),
            player_cash_gd: f
                .opening
                .player
                .forex_depot
                .get("GD")
                .copied()
                .unwrap_or(0.0),
            total_population: f
                .opening
                .countries
                .iter()
                .map(|c| c.values.bevoelkerung)
                .sum(),
            countries: f
                .opening
                .countries
                .iter()
                .map(|c| {
                    let v = &c.values;
                    let a = v.activity.as_ref().unwrap();
                    let wf = a.workforce.as_ref().unwrap();
                    CountryStartView {
                        name: c.country.clone(),
                        population: v.bevoelkerung,
                        gdp: v.bip_abs,
                        inflation: v.inflation,
                        unemployment: v.arbeitslosigkeit,
                        policy_rate: v.zins,
                        labor_force: wf.labor_force,
                        labor_demand: wf.demand.values().sum(),
                        imports: a.imports.values().sum(),
                        exports: a.exports.values().sum(),
                        main_sector: a.main_sector.clone(),
                        main_bottleneck: a.main_bottleneck.clone(),
                    }
                })
                .collect(),
        }
    }
    fn validate_start(&self) -> Result<(), String> {
        if self.config.country_catalog_version==1 {
            crate::worldstart::validate(self)?;
            let f=&self.finance;
            if f.opening.countries.len()!=crate::countries::real_countries().len()||f.opening.currencies.len()!=crate::countries::real_countries().len()+1||f.market.cryptos.len()!=32||f.funds.is_empty()||f.bonds.bonds.is_empty(){return Err("Unvollständige W01-Anfangsbestände.".into());}
        }else{
        let counts = &self.summary().counts;
        if counts.countries != 20
            || counts.companies != 1280
            || counts.commodities != 34
            || counts.products != 90
            || counts.cryptos != 32
            || counts.indices != 340
            || counts.funds != 271
            || counts.derivatives != 566
        {
            return Err(
                "Die V1-Anfangsbestände sind unvollständig. Die bisherige Welt bleibt erhalten."
                    .into(),
            );
        }
        }
        for q in self
            .finance
            .opening
            .products
            .iter()
            .map(|p| &p.asset.quantities)
            .chain(
                self.finance
                    .opening
                    .commodities
                    .iter()
                    .filter_map(|r| r.asset.quantities.as_ref()),
            )
        {
            if [q.supply, q.demand, q.inventories, q.price_index]
                .iter()
                .any(|v| !v.is_finite())
            {
                return Err("Ungültige wirtschaftliche Anfangswerte.".into());
            }
        }
        Ok(())
    }
    /// Development-only economic projection for V1 comparisons. Never a save format.
    #[doc(hidden)]
    pub fn comparison_snapshot(&self) -> Value {
        fn book<T: Serialize>(rows: &[T]) -> Value {
            let mut rows = serde_json::to_value(rows).unwrap();
            for row in rows.as_array_mut().unwrap() {
                if let Some(asset) = row["asset"].as_object_mut() {
                    for key in [
                        "_company_quantity_plan",
                        "_output_mix_normalized",
                        "_output_mix_version",
                        "_compiled_underlyings",
                        "_compiled_allocation_totals",
                        "_compiled_income_underlyings",
                        "_psychology_state",
                        "_psychology_ready",
                    ] {
                        asset.remove(key);
                    }
                }
            }
            rows
        }
        let f = &self.finance;
        let products: Vec<_> = f
            .opening
            .products
            .iter()
            .map(|p| json!({"ticker":p.code,"asset":p.asset}))
            .collect();
        json!({"companies":book(&f.market.companies),"commodities":book(&f.opening.commodities),"products":products,
            "cryptos":book(&f.market.cryptos),"indices":book(&f.market.indices),"funds":book(&f.funds),"derivatives":book(&self.derivatives),
            "countries":f.opening.countries.iter().map(|c|json!({"country":c.country,"values":c.values})).collect::<Vec<_>>(),
            "bonds":f.bonds.bonds,"global_macro":f.opening.global_macro,"global_macro_history":f.opening.global_macro_history,
            "market_regime":self.market_regime,"market_psychology":self.market_psychology,"politics_calendar":self.politics_calendar,
            "politics_events":self.politics_events,"economic_shocks":self.economic_shocks})
    }
}

#[derive(Default)]
pub struct WorldSession {
    pub world: Option<GenesisWorld>,
}
impl WorldSession {
    pub fn investor_world(&self, id: &str) -> Result<&GenesisWorld, String> {
        let w = self
            .world
            .as_ref()
            .ok_or("Bitte zuerst eine Welt erstellen.")?;
        if w.config.world_id != id {
            return Err("Diese Welt wurde inzwischen ersetzt.".into());
        }
        Ok(w)
    }
    pub fn investor_order(
        &mut self,
        id: &str,
        order: crate::investor_trading::InvestorOrder,
    ) -> Result<WorldSummary, String> {
        self.investor_world(id)?;
        let w = self.world.as_mut().unwrap();
        crate::daily::observer_guard(w)?;
        crate::investor_trading::execute(w, order)?;
        Ok(w.summary())
    }

    pub fn set_running(&mut self, world_id: &str, running: bool) -> Result<WorldSummary, String> {
        let w = self
            .world
            .as_mut()
            .ok_or("Bitte zuerst eine Welt erstellen.")?;
        if w.config.world_id != world_id {
            return Err("Diese Welt wurde inzwischen ersetzt.".into());
        }
        crate::daily::observer_guard(w)?;
        w.daily.running = running && w.finance.opening.status.active;
        Ok(w.summary())
    }
    pub fn advance_hour(&mut self,id:&str,expected_step:u64,automatic:bool)->Result<WorldSummary,String>{
        let w=self.world.as_mut().ok_or("Bitte zuerst eine Welt erstellen.")?;
        if w.config.world_id!=id||crate::world_clock::step_id(w)!=expected_step{return Err("Die Stunde wurde bereits verarbeitet oder die Welt ersetzt.".into());}
        if w.daily.clock.is_none(){return Err("Diese Welt besitzt keine Stundenzeit.".into());}
        if automatic&&!w.daily.running{return Ok(w.summary());}
        if !automatic&&w.daily.running{return Err("Für einen einzelnen Schritt bitte zuerst pausieren.".into());}
        if crate::stable_markets::enabled(w){
            let mut candidate=w.clone();candidate.finance.opening.status.spiel_pausiert=false;
            match crate::world_clock::hour(&mut candidate){Ok(())=>{*w=candidate;return Ok(w.summary());},Err(e)=>{w.daily.running=false;return Err(e);}}
        }
        if w.finance.opening.status.active{w.finance.opening.status.spiel_pausiert=false;}
        if let Err(e)=crate::world_clock::hour(w){w.daily.running=false;return Err(e);}
        Ok(w.summary())
    }
    pub fn advance(
        &mut self,
        world_id: &str,
        expected_day: u64,
        automatic: bool,
    ) -> Result<WorldSummary, String> {
        let w = self
            .world
            .as_mut()
            .ok_or("Bitte zuerst eine Welt erstellen.")?;
        if w.config.world_id != world_id {
            return Err("Diese Welt wurde inzwischen ersetzt.".into());
        }
        if w.daily.trading_days != expected_day {
            return Err(
                "Der Tag wurde bereits verarbeitet. Bitte den aktuellen Stand laden.".into(),
            );
        }
        if automatic && !w.daily.running {
            return Ok(w.summary());
        }
        if !automatic && w.daily.running {
            return Err("Für einen einzelnen Tag bitte zuerst pausieren.".into());
        }
        if crate::stable_markets::enabled(w){
            let mut candidate=w.clone();candidate.finance.opening.status.spiel_pausiert=false;
            let result=crate::daily::step(&mut candidate).and_then(|()|crate::stable_markets::validate(&candidate));
            match result{Ok(())=>{*w=candidate;return Ok(w.summary());},Err(e)=>{w.daily.running=false;return Err(e);}}
        }
        if w.finance.opening.status.active {
            w.finance.opening.status.spiel_pausiert = false;
        }
        if let Err(error) = crate::daily::step(w) {
            w.daily.running = false;
            return Err(error);
        }
        Ok(w.summary())
    }
    pub fn start(&mut self, config: WorldGenerationConfig) -> Result<WorldSummary, String> {
        let world = initialize_genesis(config)?;
        let summary = world.summary();
        self.world = Some(world);
        Ok(summary)
    }
    pub fn summary(&self) -> Option<WorldSummary> {
        self.world.as_ref().map(GenesisWorld::summary)
    }
}
