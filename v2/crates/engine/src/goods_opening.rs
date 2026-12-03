//! V1 opening goods stocks before update_production_chain, not a production tick.
use crate::{
    companies::stable_unit_interval,
    opening_catalog::{CommodityDefinition, ProductDefinition, catalog},
};
use serde::{Deserialize, Serialize};

pub fn market_scale(code: &str) -> f64 {
    let data = catalog();
    let base = if data.essential(code) {
        260.0
    } else if data.strategic(code) {
        145.0
    } else if data.discretionary(code) {
        74.0
    } else if data.cyclical_outputs.contains(code) {
        178.0
    } else {
        132.0
    };
    base * (0.68 + stable_unit_interval(&format!("{code}:scale")) * 0.84)
}

pub fn initial_demand(code: &str) -> f64 {
    let bias = 1.0 + (stable_unit_interval(&format!("{code}:demand")) - 0.5) * 0.18;
    10.0_f64.max(market_scale(code) * bias)
}

pub fn initial_supply(code: &str) -> f64 {
    let data = catalog();
    let profile = data.balance_profile(code);
    let texture = stable_unit_interval(&format!("{code}:supply"));
    let balance = if data.essential(code) {
        0.985 + texture * 0.085
    } else if data.strategic(code) {
        0.88 + texture * 0.24
    } else if data.discretionary(code) {
        0.78 + texture * 0.38
    } else {
        0.86 + texture * 0.28
    };
    12.0_f64.max(
        initial_demand(code) * balance.clamp(profile.supply_floor * 0.96, profile.supply_ceiling),
    )
}

pub fn initial_inventories(code: &str) -> f64 {
    let data = catalog();
    let texture = stable_unit_interval(&format!("{code}:inventory"));
    let cover = if [
        "LOAN", "INS", "ASSETM", "PAY", "SDIG", "SOFT", "CLOUD", "PLAT", "HLTH", "MOB", "FIX",
        "DATA",
    ]
    .contains(&code)
    {
        0.18 + texture * 0.30
    } else if data.essential(code) {
        0.72 + texture * 0.65
    } else if data.strategic(code) {
        0.88 + texture * 0.85
    } else {
        0.48 + texture * 0.78
    };
    1.0_f64.max(initial_demand(code) * cover)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommodityMarket {
    #[serde(flatten)]
    pub live: Option<crate::daily_types::LiveMarket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub company_sector_reference_price: Option<f64>,
    #[serde(flatten)]
    pub quantities: Option<crate::real_state::MarketQuantity>,
    #[serde(flatten)]
    pub extraction: Option<crate::real_state::ExtractionCosts>,
    #[serde(flatten)]
    pub psychology: Option<crate::real_state::Psychology>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_code: Option<String>,
    pub name: String,
    pub kurs: f64,
    pub historie: Vec<crate::daily_types::PricePoint>,
    pub news_momentum: f64,
    pub aenderung: f64,
    pub kategorie: String,
    pub market_cap: f64,
    pub long_interest: f64,
    pub short_interest: f64,
    pub open_interest: f64,
    pub open_interest_history: Vec<(f64, f64)>,
    pub prognose_target: f64,
    pub foerder_menge: f64,
}

impl CommodityMarket {
    fn new(definition: &CommodityDefinition) -> Self {
        Self {
            live: None,
            company_sector_reference_price: None,
            quantities: None,
            extraction: None,
            psychology: None,
            group_code: None,
            name: definition.name.clone(),
            kurs: 100.0,
            historie: Vec::new(),
            news_momentum: 0.0,
            aenderung: 0.0,
            kategorie: definition.category.clone(),
            market_cap: 1_000_000_000.0,
            long_interest: 20_000_000.0,
            short_interest: 16_000_000.0,
            open_interest: 36_000_000.0,
            open_interest_history: Vec::new(),
            prognose_target: 100.0,
            foerder_menge: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductMarket {
    pub name: String,
    pub kategorie: String,
    pub inputs: Vec<String>,
    pub users: Vec<String>,
    #[serde(flatten)]
    pub quantities: crate::real_state::MarketQuantity,
}
impl std::ops::Deref for ProductMarket {
    type Target = crate::real_state::MarketQuantity;
    fn deref(&self) -> &Self::Target {
        &self.quantities
    }
}
impl std::ops::DerefMut for ProductMarket {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.quantities
    }
}

impl ProductMarket {
    fn new(definition: &ProductDefinition) -> Self {
        let supply = initial_supply(&definition.code);
        let demand = initial_demand(&definition.code);
        let inventories = initial_inventories(&definition.code);
        // Preserve the fresh-record branch of V1's legacy-flat-market seeding.
        // Existing records or saved worlds are not repaired or reinitialized here.
        let flat = (supply - 100.0).abs() < 0.0001
            && (demand - 100.0).abs() < 0.0001
            && (inventories - 100.0).abs() < 0.0001;
        let mut quantities = crate::real_state::MarketQuantity::new(supply, demand, inventories);
        quantities.production = if flat { Some(supply) } else { None };
        Self {
            name: definition.name.clone(),
            kategorie: definition.category.clone(),
            inputs: definition.inputs.clone(),
            users: definition.users.clone(),
            quantities,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListedCommodity {
    pub ticker: String,
    pub asset: CommodityMarket,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListedProduct {
    pub code: String,
    pub asset: ProductMarket,
}

pub fn initialize_commodities() -> Vec<ListedCommodity> {
    catalog()
        .commodities
        .iter()
        .map(|definition| ListedCommodity {
            ticker: definition.code.clone(),
            asset: CommodityMarket::new(definition),
        })
        .collect()
}

pub fn initialize_products() -> Vec<ListedProduct> {
    catalog()
        .products
        .iter()
        .map(|definition| ListedProduct {
            code: definition.code.clone(),
            asset: ProductMarket::new(definition),
        })
        .collect()
}
