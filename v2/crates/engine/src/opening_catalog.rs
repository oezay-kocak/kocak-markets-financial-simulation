//! Unmodified V1 opening definitions; mutable economic stocks live elsewhere.
use crate::opening::CountryMacro;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    sync::OnceLock,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommodityDefinition {
    pub code: String,
    pub name: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductDefinition {
    pub code: String,
    pub name: String,
    pub category: String,
    pub inputs: Vec<String>,
    pub users: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumer_weight: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeInput {
    pub code: String,
    pub weight: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeDefinition {
    pub code: String,
    pub inputs: Vec<RecipeInput>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceProfile {
    pub supply_floor: f64,
    pub supply_ceiling: f64,
    pub pressure_multiplier: f64,
    pub capacity_multiplier: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RatingDefinition {
    pub name: String,
    pub probability: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningCatalog {
    pub commodities: Vec<CommodityDefinition>,
    pub products: Vec<ProductDefinition>,
    pub recipes: Vec<RecipeDefinition>,
    pub balance_profiles: BTreeMap<String, BalanceProfile>,
    pub essential_outputs: HashSet<String>,
    pub essential_commodities: HashSet<String>,
    pub strategic_outputs: HashSet<String>,
    pub strategic_commodities: HashSet<String>,
    pub discretionary_outputs: HashSet<String>,
    pub discretionary_commodities: HashSet<String>,
    pub cyclical_outputs: HashSet<String>,
    pub macro_defaults: CountryMacro,
    pub global_macro_defaults: BTreeMap<String, f64>,
    pub ratings: Vec<RatingDefinition>,
}

pub fn catalog() -> &'static OpeningCatalog {
    static DATA: OnceLock<OpeningCatalog> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/v1-opening-catalog.json"))
            .expect("Checked V1 opening catalog")
    })
}

impl OpeningCatalog {
    pub fn essential(&self, code: &str) -> bool {
        self.essential_outputs.contains(code) || self.essential_commodities.contains(code)
    }
    pub fn strategic(&self, code: &str) -> bool {
        self.strategic_outputs.contains(code) || self.strategic_commodities.contains(code)
    }
    pub fn discretionary(&self, code: &str) -> bool {
        self.discretionary_outputs.contains(code) || self.discretionary_commodities.contains(code)
    }
    pub fn balance_profile(&self, code: &str) -> &BalanceProfile {
        let key = if self.essential(code) {
            "essential"
        } else if self.strategic(code) {
            "strategic"
        } else if self.discretionary(code) {
            "discretionary"
        } else if self.cyclical_outputs.contains(code) {
            "cyclical"
        } else {
            "industrial"
        };
        &self.balance_profiles[key]
    }
}
