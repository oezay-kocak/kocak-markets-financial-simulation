//! Actual V1 pre-production opening components. This is not a finished world.
use crate::{
    countries::{COUNTRIES, RESERVE_CURRENCY, RESERVE_CURRENCY_SYMBOL},
    goods_opening::{ListedCommodity, ListedProduct, initialize_commodities, initialize_products},
    opening_catalog::catalog,
    ratings::rating_spread,
    world_config::PLAYER_STARTING_CASH_GD,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const START_DATE: &str = "1990-01-01T00:00:00";
pub const START_DATE_LABEL: &str = "01.01.1990";
pub type History = BTreeMap<String, Vec<(f64, String, String)>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CountryMacro {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sovereign_default: Option<bool>,
    #[serde(default,rename="macro_surprise",skip_serializing_if="Option::is_none")]
    pub coarse_macro_surprise:Option<f64>,
    #[serde(default, flatten)]
    pub credit: Option<crate::daily_types::SovereignCredit>,
    #[serde(default, flatten)]
    pub activity: Option<crate::shared_state::Shared<crate::real_state::CountryActivity>>,
    pub bip_abs: f64,
    pub bip_prozent: f64,
    pub zins: f64,
    pub inflation: f64,
    pub arbeitslosigkeit: f64,
    pub balance_sheet: f64,
    pub rating: String,
    pub bevoelkerung: f64,
    pub population_growth: f64,
    pub government_debt: f64,
    pub fiscal_deficit: f64,
    pub debt_to_gdp: f64,
    pub interest_burden: f64,
    pub fiscal_impulse: f64,
    pub fiscal_adjustment: f64,
    pub sovereign_funding_rate: f64,
    pub private_credit: f64,
    pub credit_growth: f64,
    pub expected_growth: f64,
    pub expected_inflation: f64,
    pub expected_unemployment: f64,
    pub expected_rate: f64,
    pub growth_surprise: f64,
    pub inflation_surprise: f64,
    pub unemployment_surprise: f64,
    pub rate_surprise: f64,
    pub macro_surprise_momentum: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sovereign_cash_buffer: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bond_funding_impulse: Option<f64>,
}

impl CountryMacro {
    /// Same defaults and financial formulas as the original daten.py loop plus
    /// ensure_country_financials/ensure_macro_expectations. No ongoing macro update.
    pub fn from_roots(gdp: f64, population: f64) -> Self {
        let mut state = catalog().macro_defaults.clone();
        state.bip_abs = gdp;
        state.bevoelkerung = population;
        let denominator = gdp.max(1.0);
        state.government_debt = denominator * 0.62;
        state.fiscal_deficit = denominator * 0.025;
        state.debt_to_gdp = state.government_debt / denominator;
        state.interest_burden = state.government_debt * state.zins / denominator;
        state.sovereign_funding_rate = state.zins + rating_spread(Some(&state.rating));
        state.private_credit = denominator * 0.92;
        state.expected_growth = state.bip_prozent;
        state.expected_inflation = state.inflation;
        state.expected_unemployment = state.arbeitslosigkeit;
        state.expected_rate = state.zins;
        state
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountryOpening {
    pub country: String,
    pub values: CountryMacro,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrencyOpening {
    pub key: String,
    pub symbol: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForexHistory {
    pub pair: String,
    pub points: Vec<crate::real_state::Point>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerOpening {
    pub bargeld: f64,
    pub kredite: BTreeMap<String, f64>,
    pub depot: crate::investor_types::PlayerBook<crate::investor_types::SpotPosition>,
    pub perpetuals: crate::investor_types::PlayerBook<crate::investor_types::FuturePosition>,
    pub anleihen: Vec<crate::investor_types::OwnedBond>,
    pub forex_depot: BTreeMap<String, f64>,
    pub anzeige_waehrung: String,
    #[serde(rename = "DEPOT_VERMOEGEN_HISTORIE")]
    pub wealth_history: Vec<(f64, String)>,
    pub realisierte_guv_historie: Vec<(String, f64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningStatus {
    pub spiel_pausiert: bool,
    #[serde(rename = "SPIEL_AKTIV")]
    pub active: bool,
    pub turbo_modus: bool,
    pub intervall: u32,
    pub aktives_event: Option<serde_json::Value>,
    #[serde(rename = "NEWS_SPEICHER")]
    pub news: Vec<serde_json::Value>,
    #[serde(rename = "LETZTER_ZINS_TAG")]
    pub last_policy_date: Option<String>,
    #[serde(rename = "LETZTER_REPORT_MONAT")]
    pub last_report_month: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningStocks {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub financial_distress:Option<u32>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub energy:Option<crate::shared_state::Shared<crate::energy::State>>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub resources:Option<crate::shared_state::Shared<crate::resources::State>>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub mergers:Option<crate::mergers::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub property:Option<crate::property::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub demand_planning:Option<crate::demand_planning::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub funded_companies:Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regional_trade: Option<crate::regional_supply::TradeState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worldstart: Option<crate::worldstart::WorldStart>,
    pub datum: String,
    #[serde(deserialize_with="crate::checkpoint::load_country_json")]
    pub countries: Vec<CountryOpening>,
    #[serde(deserialize_with="crate::checkpoint::load_commodity_json")]
    pub commodities: Vec<ListedCommodity>,
    #[serde(deserialize_with="crate::checkpoint::load_product_json")]
    pub products: Vec<ListedProduct>,
    pub currencies: Vec<CurrencyOpening>,
    pub player: PlayerOpening,
    pub waehrungen_staerke: BTreeMap<String, f64>,
    #[serde(deserialize_with="crate::checkpoint::load_forex_json")]
    pub forex_history: Vec<ForexHistory>,
    #[serde(rename = "MAKRO_HISTORIE")]
    pub macro_history: History,
    pub gli_index: f64,
    #[serde(rename = "GLI_HISTORIE")]
    pub gli_history: Vec<f64>,
    pub global_macro: BTreeMap<String, f64>,
    #[serde(rename = "GLOBAL_MACRO_HISTORIE")]
    pub global_macro_history: History,
    pub status: OpeningStatus,
}

impl OpeningStocks {
    /// Project only the fields used by the already ported V1 economic calendar.
    /// This reads opening data; it neither advances time nor changes the economy.
    pub fn economic_calendar(&self) -> Result<Vec<crate::calendar::EconomicCalendarItem>, String> {
        let macro_data = self
            .countries
            .iter()
            .map(|country| {
                let values = &country.values;
                (
                    country.country.clone(),
                    BTreeMap::from([
                        ("expected_growth".into(), values.expected_growth),
                        ("bip_prozent".into(), values.bip_prozent),
                        ("expected_inflation".into(), values.expected_inflation),
                        ("inflation".into(), values.inflation),
                        ("arbeitslosigkeit".into(), values.arbeitslosigkeit),
                        ("expected_rate".into(), values.expected_rate),
                        ("zins".into(), values.zins),
                    ]),
                )
            })
            .collect();
        let macro_history = self
            .macro_history
            .iter()
            .map(|(key, points)| {
                (
                    key.clone(),
                    points
                        .iter()
                        .map(|point| serde_json::json!(point))
                        .collect(),
                )
            })
            .collect();
        crate::calendar::build_economic_calendar(&crate::calendar::CalendarState {
            date: self.datum.clone(),
            macro_data,
            macro_history,
        })
    }
}

pub fn initialize_countries(gdp: f64, population: f64) -> Vec<CountryOpening> {
    COUNTRIES
        .iter()
        .map(|country| CountryOpening {
            country: country.name.into(),
            values: CountryMacro::from_roots(gdp, population),
        })
        .collect()
}

pub fn initial_macro_history(countries: &[CountryOpening]) -> History {
    let mut history = BTreeMap::new();
    for country in countries {
        for (suffix, value) in [
            ("ZINS", 0.035),
            ("BIP", country.values.bip_abs),
            ("INF", 0.010),
            ("ALO", 0.060),
            // The opening point must describe this country's actual balance.
            // A fixed legacy value fabricates QE/QT at the first policy boundary.
            ("BS", country.values.balance_sheet),
            ("DEBT_GDP", country.values.debt_to_gdp),
            ("CREDIT", country.values.credit_growth),
            ("DEFICIT", country.values.fiscal_deficit),
        ] {
            history.insert(
                format!("{}_{suffix}", country.country),
                vec![(value, START_DATE_LABEL.into(), String::new())],
            );
        }
    }
    history
}

pub fn initialize_opening_stocks() -> OpeningStocks {
    let countries = initialize_countries(
        catalog().macro_defaults.bip_abs,
        catalog().macro_defaults.bevoelkerung,
    );
    let mut currencies: Vec<_> = COUNTRIES
        .iter()
        .map(|country| CurrencyOpening {
            key: country.name.into(),
            symbol: country.symbol.into(),
        })
        .collect();
    currencies.push(CurrencyOpening {
        key: RESERVE_CURRENCY.into(),
        symbol: RESERVE_CURRENCY_SYMBOL.into(),
    });
    let zero_balances: BTreeMap<_, _> = currencies
        .iter()
        .map(|currency| (currency.key.clone(), 0.0))
        .collect();
    let mut forex_depot = zero_balances.clone();
    forex_depot.insert(RESERVE_CURRENCY.into(), PLAYER_STARTING_CASH_GD);
    let mut forex_history = Vec::with_capacity(currencies.len() * (currencies.len() - 1));
    for base in &currencies {
        for quote in &currencies {
            if base.key != quote.key {
                forex_history.push(ForexHistory {
                    pair: format!("{}/{}", base.key, quote.key),
                    points: Vec::new(),
                });
            }
        }
    }
    let macro_history = initial_macro_history(&countries);
    let global_macro = catalog().global_macro_defaults.clone();
    let global_macro_history = global_macro
        .iter()
        .map(|(key, value)| {
            (
                key.clone(),
                vec![(*value, START_DATE_LABEL.into(), String::new())],
            )
        })
        .collect();
    OpeningStocks {
        funded_companies:None, demand_planning:None, property:None, mergers:None, resources:None, energy:None, financial_distress:None,
        regional_trade: None,
        worldstart: None,
        datum: START_DATE.into(),
        countries,
        commodities: initialize_commodities(),
        products: initialize_products(),
        waehrungen_staerke: currencies
            .iter()
            .map(|currency| (currency.key.clone(), 1.0))
            .collect(),
        currencies,
        player: PlayerOpening {
            bargeld: 0.0,
            kredite: zero_balances,
            depot: Default::default(),
            perpetuals: Default::default(),
            anleihen: Vec::new(),
            forex_depot,
            anzeige_waehrung: RESERVE_CURRENCY.into(),
            wealth_history: vec![(PLAYER_STARTING_CASH_GD, START_DATE_LABEL.into())],
            realisierte_guv_historie: Vec::new(),
        },
        forex_history,
        macro_history,
        gli_index: 15420.0,
        gli_history: vec![15420.0],
        global_macro,
        global_macro_history,
        status: OpeningStatus {
            spiel_pausiert: false,
            active: true,
            turbo_modus: true,
            intervall: 2500,
            aktives_event: None,
            news: Vec::new(),
            last_policy_date: None,
            last_report_month: -1,
        },
    }
}
