//! V1 domain rules and an isolated checkpoint adapter; independent of desktop and Python.
pub mod bond_opening;
pub mod calendar;
pub mod companies;
pub mod countries;
pub mod country_trade;
pub mod daily_types;
pub mod derivative_opening;
pub mod finance_opening;
pub mod fund_opening;
pub mod goods_opening;
pub mod history;
mod history_buffer;
pub mod history_text;
mod live_series;
mod packed_series;
pub mod market_opening;
pub mod opening;
pub mod opening_catalog;
pub mod python_numeric;
pub mod python_random;
pub mod ratings;
pub mod real_economy;
pub mod real_state;
pub mod society_start;
pub mod households;
pub mod banking;
pub mod investment_impulse;
pub mod world_catalog;
pub mod world_config;
pub mod world_start;
pub mod worldstart;

pub mod bond_daily;
pub mod company_daily;
pub mod crypto_daily;
pub mod daily;
pub mod derivative_daily;
pub mod events_daily;
pub mod fund_daily;
pub mod fund_returns;
pub mod macro_daily;
pub mod market_daily;
pub mod politics_daily;

pub mod investor_accounting;
pub mod investor_market;
pub mod investor_trading;
pub mod investor_financing;
pub mod investor_types;

pub mod checkpoint;
mod checkpoint_view;
pub mod investor_view;
pub mod finance_chart;
pub mod finance_view;
pub mod country_view;
pub mod global_view;
pub mod supply_view;
pub mod news_view;
pub mod heterogeneous;
pub mod prehistory;
pub mod shell_view;
#[cfg(test)]
mod shell_tests;
#[cfg(test)]
mod finance_tests;
#[cfg(test)]
mod country_tests;
#[cfg(test)]
mod global_tests;
#[cfg(test)]
mod supply_tests;
#[cfg(test)]
mod news_tests;
#[cfg(test)]
mod start_modes_tests;
#[cfg(test)]
extern crate self as kocak_engine;

pub mod world_clock;

pub mod releases;

pub mod prices;
pub mod property;
pub mod mergers;
pub mod resources;
pub mod energy;
pub mod financial_distress;
pub mod sovereign;
pub mod bank_resolution;
pub mod fiscal_policy;
pub mod aggregate_activity;
pub mod regional_supply;
pub mod funded_companies;
pub mod company_sales;
pub mod demand_planning;
pub mod start_calibration;

pub mod shared_state;

mod detail_projection;
pub mod forex_view;

pub mod stable_markets;
mod company_names;
mod presentation_english;
#[cfg(test)]
mod market_consistency_tests;
