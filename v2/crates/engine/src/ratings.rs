//! V1's existing S&P-style rating table and simplified initial funding spread.
use crate::opening_catalog::catalog;

pub const DEFAULT_RATING: &str = "BBB";
pub const RECOVERY_RATE: f64 = 0.40;

pub fn normalize_rating(rating: Option<&str>) -> &'static str {
    catalog()
        .ratings
        .iter()
        .find(|row| Some(row.name.as_str()) == rating)
        .map(|row| row.name.as_str())
        .unwrap_or(DEFAULT_RATING)
}

pub fn rating_index(rating: Option<&str>) -> usize {
    let normalized = normalize_rating(rating);
    catalog()
        .ratings
        .iter()
        .position(|row| row.name == normalized)
        .expect("Default rating exists")
}

pub fn default_probability(rating: Option<&str>) -> f64 {
    catalog().ratings[rating_index(rating)].probability
}

pub fn rating_spread(rating: Option<&str>) -> f64 {
    let probability = default_probability(rating);
    0.0006 + probability * (1.0 - RECOVERY_RATE) + probability.sqrt() * 0.018
}
