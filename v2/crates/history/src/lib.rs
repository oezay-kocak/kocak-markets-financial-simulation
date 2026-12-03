//! V1 analytical facts, bounded operating buffer and immutable Parquet history.
mod duck;
mod day_profile;
mod aggregation;
mod country;
mod global;
mod supply;
pub mod generation;
pub mod facts;
pub mod runtime;
mod retirement;
pub mod series;
pub mod store;

pub mod read;
pub mod analysis;
pub mod view_cache;
pub mod display;

pub mod hour_preparation;

mod chart_sources;
