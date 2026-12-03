//! Fixed V1 Genesis definitions; ordered lists preserve source tie-breaking.
use serde::Deserialize;
use std::{collections::BTreeMap, sync::OnceLock};
pub type Numbers = Vec<(String, f64)>;
#[derive(Deserialize)]
pub struct CountryProfileDefinition {
    pub country: String,
    pub sector_focus: Numbers,
    pub product_focus: Numbers,
}
#[derive(Deserialize)]
pub struct WorldCatalog {
    pub sector_inputs: Vec<(String, Numbers)>,
    pub consumer_basket: Numbers,
    pub input_aliases: BTreeMap<String, String>,
    pub country_profiles: Vec<CountryProfileDefinition>,
    pub recipe_coefficients: Vec<(String, Numbers)>,
    pub commodity_consumer_weights: BTreeMap<String, f64>,
    pub partner_weights: Vec<(String, Numbers)>,
    pub workforce_mixes: Vec<(String, [f64; 3])>,
    pub workforce_intensities: BTreeMap<String, f64>,
    pub sector_codes: BTreeMap<String, String>,
    pub commodity_group_codes: BTreeMap<String, String>,
    pub politics_name_words: Vec<String>,
    pub politics_name_endings: Vec<String>,
}
pub fn catalog() -> &'static WorldCatalog {
    static DATA: OnceLock<WorldCatalog> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/v1-world-catalog.json"))
            .expect("Checked V1 world catalog")
    })
}
pub fn normalized_input(code: &str) -> &str {
    catalog()
        .input_aliases
        .get(code)
        .map_or(code, String::as_str)
}
pub fn fallback_code(text: &str) -> String {
    let mut result = String::new();
    for c in text.chars() {
        let upper = match c {
            'Ä' | 'ä' => "AE".into(),
            'Ö' | 'ö' => "OE".into(),
            'Ü' | 'ü' => "UE".into(),
            'ß' => "SS".into(),
            _ => c.to_uppercase().collect::<String>(),
        };
        for ch in upper.chars() {
            let item = if ch.is_alphanumeric() { ch } else { '_' };
            if item != '_' || !result.ends_with('_') {
                result.push(item);
            }
        }
    }
    let result = result.trim_matches('_');
    if result.is_empty() {
        "UNKNOWN".into()
    } else {
        result.into()
    }
}
pub fn sector_code(text: &str) -> String {
    catalog()
        .sector_codes
        .get(text)
        .cloned()
        .unwrap_or_else(|| fallback_code(text))
}
pub fn group_code(text: &str) -> String {
    catalog()
        .commodity_group_codes
        .get(text)
        .cloned()
        .unwrap_or_else(|| fallback_code(text))
}
