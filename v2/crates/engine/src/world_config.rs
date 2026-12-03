//! Port of V1 core/established_world.py: configuration, not world generation.
use serde::{Deserialize, Serialize};

pub const FAST_PREHISTORY_YEARS: [i32; 3] = [5, 10, 25];
pub const SUPPORTED_PREHISTORY_YEARS: [i32; 6] = [5, 10, 25, 50, 75, 100];
pub const ECONOMIC_MODEL_VERSION: &str = "fx-real-yield-valuation-v1";
pub const HISTORY_SCHEMA_VERSION: u32 = 14;
pub const GENERATOR_VERSION: u32 = 4;
pub const REAL_WORLD_GENERATOR_VERSION: u32 = 46;
pub const PLAYER_STARTING_CASH_GD: f64 = 25_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorldMode {
    #[default]
    Genesis,
    Heterogeneous,
    Established,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldGenerationConfig {
    #[serde(default, skip_serializing_if = "is_legacy_catalog")]
    pub country_catalog_version: u32,
    pub mode: WorldMode,
    pub seed: i64,
    pub prehistory_years: i32,
    pub economic_model_version: String,
    pub history_schema_version: u32,
    pub generator_version: u32,
    pub world_id: String,
    pub world_name: String,
    pub created_at: String,
}

impl Default for WorldGenerationConfig {
    fn default() -> Self {
        Self {
            country_catalog_version: 0,
            mode: WorldMode::Genesis,
            seed: 1729,
            prehistory_years: 0,
            economic_model_version: ECONOMIC_MODEL_VERSION.into(),
            history_schema_version: HISTORY_SCHEMA_VERSION,
            generator_version: GENERATOR_VERSION,
            world_id: String::new(),
            world_name: String::new(),
            created_at: String::new(),
        }
    }
}

impl WorldGenerationConfig {
    pub fn new_world() -> Self {
        Self {country_catalog_version:1,mode:WorldMode::Heterogeneous,generator_version:REAL_WORLD_GENERATOR_VERSION,..Self::default()}
    }
    /// Metadata providers live outside the domain. Their values do not affect economics.
    pub fn normalized(
        mut self,
        new_world_id: impl FnOnce() -> String,
        now: impl FnOnce() -> String,
    ) -> Result<Self, String> {
        if self.country_catalog_version>1 {return Err("Unbekannter Länderkatalog.".into());}
        match self.mode {
            WorldMode::Genesis | WorldMode::Heterogeneous => self.prehistory_years = 0,
            WorldMode::Established
                if !SUPPORTED_PREHISTORY_YEARS.contains(&self.prehistory_years) =>
            {
                return Err("Unsupported Established World duration.".into());
            }
            _ => {}
        }
        self.world_name = self.world_name.trim().into();
        if self.world_id.is_empty() {
            self.world_id = new_world_id();
        }
        if self.created_at.is_empty() {
            self.created_at = now();
        }
        Ok(self)
    }

    pub fn trajectory_identity(&self) -> serde_json::Value {
        let mut identity = serde_json::json!({
            "mode": self.mode, "seed": self.seed,
            "prehistory_years": self.prehistory_years,
            "economic_model_version": self.economic_model_version,
            "history_schema_version": self.history_schema_version,
            "generator_version": self.generator_version, "politics_model_version": 1,
        });
        if self.mode == WorldMode::Heterogeneous {
            identity["heterogeneous_initialization_version"] = serde_json::json!(1);
        }
        if self.country_catalog_version!=0 {identity["country_catalog_version"]=serde_json::json!(self.country_catalog_version);}
        identity
    }
}
fn is_legacy_catalog(v:&u32)->bool {*v==0}
