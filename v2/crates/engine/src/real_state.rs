//! Typed physical stocks and aggregations shared by the V1 startup rules.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub type Point = (f64, crate::history_text::HistoryText, crate::history_text::HistoryText);
pub use crate::live_series::Series;
pub type MetricHistory = BTreeMap<String, Series>;

// V1 distinguishes an absent legacy feature from an explicitly null model.
fn present_non_null<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)?
        .map(Some)
        .ok_or_else(|| serde::de::Error::custom("Vorhandenes Ländermodell darf nicht null sein"))
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HedgeProfile {
    pub input_cost: f64,
    pub rates: f64,
    pub inflation: f64,
    pub credit: f64,
    pub event: f64,
    pub sector: f64,
    pub overall: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HedgeData {
    pub hedge_profile: HedgeProfile,
    pub hedge_summary: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Psychology {
    pub sentiment: f64,
    pub fear: f64,
    pub euphoria: f64,
    pub crowding: f64,
    pub expectation: f64,
    pub surprise: f64,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QuantityHistory {
    pub history: Series,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
// Current fields own only handles to the independent history blocks below.
// Mutating a current value must never detach an unchanged display history.
pub struct CompanyActivity {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realised: Option<crate::regional_supply::RealisedProduction>,
    pub input_availability: f64,
    pub supply_chain_shortage: f64,
    pub production_score: f64,
    pub capacity_growth: f64,
    #[serde(serialize_with="crate::checkpoint_view::company")]
    pub company_output_history: crate::shared_state::Shared<BTreeMap<String, QuantityHistory>>,
    #[serde(serialize_with="crate::checkpoint_view::company")]
    pub company_input_history: crate::shared_state::Shared<BTreeMap<String, QuantityHistory>>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractionCosts {
    pub extraction_cost: f64,
    pub previous_extraction_cost: f64,
    pub extraction_cost_change: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketQuantity {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub household_demand:Option<f64>,
    pub supply: f64,
    pub demand: f64,
    pub inventories: f64,
    pub supply_change: f64,
    pub demand_change: f64,
    pub inventories_change: f64,
    pub producer_count: f64,
    pub shortage: f64,
    pub surplus: f64,
    pub imbalance: f64,
    pub price_pressure: f64,
    pub previous_price_pressure: f64,
    pub price_index: f64,
    #[serde(rename = "_supply_chain_seeded")]
    pub seeded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub production: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub production_change: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_production: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_supply: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_demand: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_inventories: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_price_index: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_availability: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub downstream_usage: Option<f64>,
    #[serde(rename = "förder_menge", skip_serializing_if = "Option::is_none")]
    pub extraction_balance: Option<f64>,
    // Restored separately by the checkpoint: a flattened catch-all would also
    // consume unrelated parent asset fields while deserializing.
    #[serde(flatten, skip_deserializing)]
    pub histories: crate::shared_state::Shared<MetricHistory>,
}
impl MarketQuantity {
    pub fn new(supply: f64, demand: f64, inventories: f64) -> Self {
        Self {
            household_demand:None,
            supply,
            demand,
            inventories,
            supply_change: 0.0,
            demand_change: 0.0,
            inventories_change: 0.0,
            producer_count: 0.0,
            shortage: 0.0,
            surplus: 0.0,
            imbalance: 0.0,
            price_pressure: 0.0,
            previous_price_pressure: 0.0,
            price_index: 100.0,
            seeded: true,
            code: None,
            production: None,
            production_change: None,
            previous_production: None,
            previous_supply: None,
            previous_demand: None,
            previous_inventories: None,
            previous_price_index: None,
            input_availability: None,
            downstream_usage: None,
            extraction_balance: None,
            histories: BTreeMap::new().into(),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomicProfile {
    pub sector_focus: crate::companies::OutputMix,
    pub product_focus: crate::companies::OutputMix,
    pub last_rebalanced_year: i32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workforce {
    pub model_version: u32,
    pub calibration_version: u32,
    pub shares: BTreeMap<String, f64>,
    pub activated_on: String,
    pub provenance: String,
    pub last_aggregation_date: String,
    pub contributions: BTreeMap<String, f64>,
    pub population_interval_years: f64,
    pub population_interval_end: Option<String>,
    pub natural_growth: f64,
    pub economic_population_adjustment: f64,
    pub population_growth_annualized: f64,
    pub labor_force: f64,
    pub supply: BTreeMap<String, f64>,
    pub demand: BTreeMap<String, f64>,
    pub coverage: BTreeMap<String, f64>,
    pub shortage: BTreeMap<String, f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountryActivity {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub aggregate_activity:Option<crate::aggregate_activity::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub fiscal_policy:Option<crate::fiscal_policy::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub sovereign:Option<crate::sovereign::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub banking:Option<crate::banking::Sector>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub households:Option<crate::households::Households>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_change_news: Option<serde_json::Value>,
    pub economic_profile: EconomicProfile,
    pub regional_supply: BTreeMap<String, f64>,
    pub regional_demand: BTreeMap<String, f64>,
    pub regional_shortage: BTreeMap<String, f64>,
    pub regional_pressure: BTreeMap<String, f64>,
    pub exports: BTreeMap<String, f64>,
    pub imports: BTreeMap<String, f64>,
    pub trade_partners: crate::companies::OutputMix,
    // Same JSON object shape as before; retain V1's partner insertion order for
    // the selected-country first-three/first-four partner labels.
    pub trade_partner_details: BTreeMap<String, crate::investor_types::PlayerBook<f64>>,
    #[serde(serialize_with="crate::checkpoint_view::regional")]
    pub regional_history: crate::shared_state::Shared<BTreeMap<String, MetricHistory>>,
    pub trade_balance: f64,
    pub import_dependency: f64,
    pub export_strength: f64,
    pub main_sector: String,
    pub main_bottleneck: String,
    pub import_dependency_history: crate::shared_state::Shared<Series>,
    pub export_strength_history: crate::shared_state::Shared<Series>,
    pub trade_balance_history: crate::shared_state::Shared<Series>,
    #[serde(default, deserialize_with = "present_non_null", skip_serializing_if = "Option::is_none")]
    pub birth_rate: Option<f64>,
    #[serde(default, deserialize_with = "present_non_null", skip_serializing_if = "Option::is_none")]
    pub death_rate: Option<f64>,
    #[serde(default, deserialize_with = "present_non_null", skip_serializing_if = "Option::is_none")]
    pub workforce: Option<Workforce>,
    #[serde(default, deserialize_with = "present_non_null", skip_serializing_if = "Option::is_none")]
    pub politics: Option<serde_json::Value>,
}
impl CountryActivity {
    pub fn new(country: &str) -> Self {
        let profile = crate::world_catalog::catalog()
            .country_profiles
            .iter()
            .find(|p| p.country == country)
            ;
        Self {
            aggregate_activity:None,fiscal_policy:None,households:None,sovereign:None,
            banking:None,
            profile_change_news: None,
            economic_profile: EconomicProfile {
                sector_focus: crate::companies::OutputMix(profile.map_or_else(Vec::new,|p|p.sector_focus.clone())),
                product_focus: crate::companies::OutputMix(profile.map_or_else(Vec::new,|p|p.product_focus.clone())),
                last_rebalanced_year: 1990,
            },
            regional_supply: BTreeMap::new(),
            regional_demand: BTreeMap::new(),
            regional_shortage: BTreeMap::new(),
            regional_pressure: BTreeMap::new(),
            exports: BTreeMap::new(),
            imports: BTreeMap::new(),
            trade_partners: crate::companies::OutputMix(vec![]),
            trade_partner_details: BTreeMap::new(),
            regional_history: BTreeMap::new().into(),
            trade_balance: 0.0,
            import_dependency: 0.0,
            export_strength: 0.0,
            main_sector: String::new(),
            main_bottleneck: String::new(),
            import_dependency_history: Series::new().into(),
            export_strength_history: Series::new().into(),
            trade_balance_history: Series::new().into(),
            birth_rate: None,
            death_rate: None,
            workforce: None,
            politics: None,
        }
    }
}
pub fn append(series: &mut Series, value: f64) {
    append_at(series, value, "01.01.1990");
}
pub fn append_at(series: &mut Series, value: f64, label: &str) {
    append_shared(series, value, &label.into());
}
pub fn append_shared(series: &mut Series, value: f64, label: &crate::history_text::HistoryText) {
    series.append(value,label,false);
}
