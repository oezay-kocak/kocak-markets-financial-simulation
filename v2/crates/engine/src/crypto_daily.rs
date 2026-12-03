//! The existing V1 chain economy, monthly metrics and replacement rules.
use crate::{
    daily::add_news,
    daily_types::CryptoEconomy,
    market_opening::{self, CryptoChain},
    python_numeric::sum,
    world_start::GenesisWorld,
};
use chrono::NaiveDate;
fn demands(w: &GenesisWorld) -> Vec<(&'static str, f64)> {
    let n = w.finance.opening.countries.len().max(1) as f64;
    let inflation = sum(w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| crate::stable_markets::inflation(&c.values)))
        / n;
    let growth = sum(w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| crate::stable_markets::growth(&c.values)))
        / n;
    let mut caps: Vec<(String, f64)> = vec![];
    for row in &w.finance.market.companies {
        let value = row.asset.market_cap * crate::investor_market::strength(w, &row.asset.land);
        if let Some(p) = caps.iter_mut().find(|p| p.0 == row.asset.branche) {
            p.1 += value;
        } else {
            caps.push((row.asset.branche.clone(), value));
        }
    }
    let total = sum(caps.iter().map(|p| p.1)).max(1.0);
    let store_liquidity = 1.0 + 0.20 * crate::macro_daily::market_liquidity(&w.finance);
    let share = |names: &[&str]| {
        sum(names
            .iter()
            .map(|n| caps.iter().find(|p| p.0 == *n).map_or(0.0, |p| p.1)))
            / total
    };
    vec![
        (
            "STORE",
            620.0 * (1.0 + inflation * 12.0) * store_liquidity,
        ),
        (
            "PAY",
            760.0 * (1.0 + growth * 8.0 + share(&["Einzelhandel", "Finanzen"]) * 4.0),
        ),
        (
            "DATA",
            540.0 * (1.0 + share(&["Technologie", "Telekommunikation"]) * 5.5),
        ),
        (
            "GRID",
            500.0 * (1.0 + share(&["Stromerzeuger", "Maschinenbau", "Technologie"]) * 4.5),
        ),
    ]
}
fn quality(a: &CryptoChain) -> f64 {
    (0.85
        + a.active_wallets.max(1.0) / 500000.0
        + a.chain_fees.max(1.0) / 1500000.0
        + a.netzwerk_aktivitaet * 0.025)
        .clamp(0.35, 1.8)
}

#[cfg(test)]
#[test]
fn w129_crypto_demand_is_invariant_to_currency_units() {
    let mut world = crate::world_start::initialize_genesis(Default::default()).unwrap();
    let before = demands(&world);
    let land = world.finance.market.companies[0].asset.land.clone();
    for row in &mut world.finance.market.companies {
        if row.asset.land == land {
            row.asset.market_cap *= 10.0;
        }
    }
    *world.finance.opening.waehrungen_staerke.get_mut(&land).unwrap() /= 10.0;
    for ((kind, original), (next_kind, observed)) in before.into_iter().zip(demands(&world)) {
        assert_eq!(kind, next_kind);
        assert!((original - observed).abs() < 1e-8);
    }
}
pub fn production_inputs(w: &mut GenesisWorld) {
    for (task, demand) in demands(w) {
        let rows: Vec<usize> = w
            .finance
            .market
            .cryptos
            .iter()
            .enumerate()
            .filter(|(_, r)| r.asset.task_type == task)
            .map(|(i, _)| i)
            .collect();
        let capacity = sum(rows
            .iter()
            .map(|i| w.finance.market.cryptos[*i].asset.network_capacity.max(1.0)));
        let scores: Vec<f64> = rows
            .iter()
            .map(|i| {
                let a = &w.finance.market.cryptos[*i].asset;
                a.network_capacity.max(1.0) / capacity * quality(a)
            })
            .collect();
        let total = sum(scores.iter().copied());
        let total = if total == 0.0 { 1.0 } else { total };
        for (i, score) in rows.iter().zip(scores) {
            let a = &mut w.finance.market.cryptos[*i].asset;
            let previous = a.demand;
            let share = a.market_share;
            let util = a.network_utilization;
            let target = score / total;
            a.market_share = (share * 0.82 + target * 0.18).max(0.0001);
            a.demand = (demand * a.market_share).max(1.0);
            a.demand_change = if previous != 0.0 {
                a.demand / previous - 1.0
            } else {
                0.0
            };
            a.network_utilization = (a.demand / a.network_capacity.max(1.0)).clamp(0.0, 1.8);
            a.economy = Some(CryptoEconomy {
                target_market_share: target,
                market_share_change: if share != 0.0 {
                    a.market_share / share - 1.0
                } else {
                    0.0
                },
                network_utilization_change: if util != 0.0 {
                    a.network_utilization / util - 1.0
                } else {
                    0.0
                },
            });
            a.adoption_score = (a.market_share * rows.len() as f64 * quality(a)).clamp(0.0, 1.5);
        }
    }
}
fn monthly_growth(annual_growth: f64) -> f64 {
    (annual_growth.ln_1p() / 12.0).exp_m1()
}

pub(crate) fn valuation_drift(price: f64, target: f64, sentiment: f64) -> f64 {
    let premium = 0.10 * (sentiment / 0.10).tanh();
    let gap = target.ln() - price.ln() + premium.ln_1p();
    let fraction = crate::world_clock::active_fraction().unwrap_or(1.0);
    let approach = -(-std::f64::consts::LN_2 * fraction / 30.0).exp_m1();
    // The market movement applies the fraction to this daily-equivalent drift.
    gap * approach / fraction
}

pub fn monthly(w: &mut GenesisWorld, growth: f64, rate: f64) {
    let stable = crate::stable_markets::enabled(w);
    let growth = if stable { monthly_growth(growth) } else { growth };
    for row in &mut w.finance.market.cryptos {
        let a = &mut row.asset;
        let event = w.rng.uniform(-0.25, 0.30);
        a.netzwerk_aktivitaet =
            (a.netzwerk_aktivitaet * 0.75 + (event * 8.0) * 0.25).clamp(-3.0, 3.0);
        // The V1 engine sets the fee impulse separately, in this draw order.
        a.netzwerk_fees = (a.netzwerk_aktivitaet * 1.1 + w.rng.uniform(-0.4, 0.4)).clamp(-3.0, 3.0);
        let keys = &market_opening::catalog().task_metric_keys[&a.task_type];
        for key in keys {
            a.task_metrics
                .insert(format!("previous_{key}"), a.task_metrics[key]);
        }
        let transactions = a.transactions.max(1.0);
        let fees = a.chain_fees.max(1.0);
        let avg = a.average_fee.max(0.0001);
        let supply = a.circulating_supply.max(1.0);
        let wallets = a.active_wallets.max(1.0);
        let change = (growth * 1.2
            + (0.035 - rate) * 0.25
            + event * 0.08
            + a.netzwerk_aktivitaet * 0.010
            + a.demand_change * 0.65
            + (a.network_utilization - 0.75) * 0.08)
            .clamp(-0.14, 0.16);
        let wallet =
            (change * 0.55 + growth * 0.45 + event * 0.04 + (a.adoption_score - 1.0) * 0.05)
                .clamp(-0.10, 0.12);
        let fee = (change * 0.85 + a.netzwerk_fees * 0.008 + (a.network_utilization - 0.8) * 0.12)
            .clamp(-0.18, 0.22);
        let fixed = market_opening::catalog()
            .tasks
            .iter()
            .find(|t| t.code == a.task_type)
            .unwrap()
            .fixed_supply;
        let issuance = if fixed { 0.0 } else { 0.006 };
        let burn = (0.002 + change.max(0.0) * 0.10 + fee.max(0.0) * 0.04).clamp(0.0, 0.018);
        a.previous_transactions = transactions;
        a.previous_chain_fees = fees;
        a.previous_average_fee = avg;
        a.previous_circulating_supply = supply;
        a.previous_active_wallets = wallets;
        a.transactions = (transactions * (1.0 + change)).max(1.0);
        a.chain_fees = (fees * (1.0 + fee)).max(1.0);
        a.gebuehren = Some(a.chain_fees);
        a.average_fee = a.chain_fees / a.transactions.max(1.0);
        a.average_fee_change = a.average_fee / avg - 1.0;
        a.inflation_rate = (issuance - burn).clamp(-0.012, 0.014);
        a.circulating_supply = if fixed {
            supply
        } else {
            (supply * (1.0 + a.inflation_rate)).max(1.0)
        };
        a.active_wallets = (wallets * (1.0 + wallet)).max(1.0);
        a.transaction_change = change;
        a.fee_change = fee;
        a.wallet_change = wallet;
        a.circulating_supply_change = if fixed {
            0.0
        } else {
            a.circulating_supply / supply - 1.0
        };
        if stable {
            a.inflation_rate = a.circulating_supply_change;
            let target = a.prognose_target.get_or_insert(a.kurs);
            *target *= (a.transactions / transactions).sqrt() * (supply / a.circulating_supply);
        }
        let utilization = a.network_utilization.max(0.05);
        let demand = a.demand.max(1.0);
        let metrics = match a.task_type.as_str() {
            "STORE" => vec![(
                "hashrate",
                (a.task_metrics["hashrate"] * (1.0 + wallet * 0.35)).max(1.0),
            )],
            "PAY" => vec![
                ("tps", (a.network_capacity * 2.4).max(1.0)),
                ("confirmation_time", (4.0 / utilization).max(0.2)),
                (
                    "merchant_adoption",
                    (a.task_metrics["merchant_adoption"] + a.demand_change * 0.08).clamp(0.01, 1.0),
                ),
            ],
            "DATA" => vec![
                ("storage_capacity", a.network_capacity.max(1.0)),
                ("used_storage", demand),
                ("price_per_tb", (5.0 * utilization).max(0.1)),
            ],
            _ => vec![
                ("energy_volume", demand),
                (
                    "smart_meter_nodes",
                    (a.task_metrics["smart_meter_nodes"] * (1.0 + wallet)).max(1.0),
                ),
                ("grid_capacity", a.network_capacity.max(1.0)),
                ("energy_transactions", (a.transactions * 0.6).max(1.0)),
                ("settlement_speed", (6.0 / utilization).max(0.2)),
            ],
        };
        for (k, v) in metrics {
            a.task_metrics.insert(k.into(), v);
        }
        let actual = a.transaction_change + a.fee_change * 0.65 + a.wallet_change * 0.75
            - a.inflation_rate * 1.1;
        crate::company_daily::expectations(
            a.psychology.get_or_insert_with(Default::default),
            actual,
        );
        w.daily
            .player_events
            .push(crate::investor_types::PlayerEvent::CryptoFee {
                ticker: row.ticker.clone(),
                amount: a.gebuehren.unwrap_or(a.chain_fees) / 1000000.0,
                currency: "GD".into(),
            });
        for key in keys {
            let previous = a.task_metrics[&format!("previous_{key}")];
            let value = a.task_metrics[key];
            a.task_metrics.insert(
                format!("{key}_change"),
                if previous != 0.0 {
                    value / previous - 1.0
                } else {
                    0.0
                },
            );
        }
    }
}
pub fn lifecycle(w: &mut GenesisWorld, _date: NaiveDate) {
    let failed: Vec<_> = w
        .finance
        .market
        .cryptos
        .iter()
        .filter(|r| {
            let a = &r.asset;
            a.historie.len() > 90
                && (a.kurs <= 2.0 || (a.market_share <= 0.003 && a.demand_change < -0.08))
        })
        .map(|r| (r.ticker.clone(), r.asset.name.clone()))
        .collect();
    for (ticker, _) in &failed {
        w.daily
            .player_events
            .push(crate::investor_types::PlayerEvent::Delist {
                ticker: ticker.clone(),
                corporate: false,
            });
        crate::fund_daily::retire_crypto(w, ticker);
        w.finance.market.cryptos.retain(|r| r.ticker != *ticker);
    }
    for code in ["STORE", "PAY", "DATA", "GRID"] {
        while w
            .finance
            .market
            .cryptos
            .iter()
            .filter(|r| r.asset.task_type == code)
            .count()
            < 5
        {
            spawn(w, code);
        }
    }
    while w.finance.market.cryptos.len() < 32 {
        let demand = demands(w);
        let mut best = ("STORE", f64::NEG_INFINITY);
        for (code, amount) in demand {
            let capacity = sum(w
                .finance
                .market
                .cryptos
                .iter()
                .filter(|r| r.asset.task_type == code)
                .map(|r| r.asset.network_capacity));
            let score = amount / if capacity == 0.0 { 1.0 } else { capacity };
            if score > best.1 {
                best = (code, score);
            }
        }
        spawn(w, best.0);
    }
    if !failed.is_empty() {
        let names = failed
            .iter()
            .take(4)
            .map(|p| p.1.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        add_news(
            w,
            format!(
                "CRYPTO SHUTDOWN: {names} lost network demand and were switched off. New chains are entering the market."
            ),
            "ROT",
        );
    }
}
fn spawn(w: &mut GenesisWorld, code: &str) {
    let tickers = w
        .finance
        .market
        .cryptos
        .iter()
        .map(|r| r.ticker.clone())
        .collect();
    let ticker = market_opening::unique_crypto_ticker(&mut w.rng, &tickers);
    let asset = market_opening::new_crypto(&mut w.rng, code);
    w.finance
        .market
        .cryptos
        .push(market_opening::ListedCrypto { ticker, asset });
}

#[cfg(test)]
mod valuation_tests {
    use super::*;

    #[test]
    fn w133_growth_compounds_to_the_original_annual_rate() {
        for annual in [-0.15, -0.04, 0.0, 0.04, 0.15] {
            assert!(((1.0 + monthly_growth(annual)).powi(12) - 1.0 - annual).abs() < 1e-12);
        }
    }

    #[test]
    fn w133_valuation_is_neutral_bounded_and_has_a_30_day_half_life() {
        let _scope = crate::world_clock::MarketScope::new(1.0 / 24.0);
        assert_eq!(valuation_drift(100.0, 100.0, 0.0), 0.0);
        assert!(valuation_drift(100.0, 100.0, 0.2) > 0.0);
        assert!(valuation_drift(100.0, 100.0, -0.2) < 0.0);
        assert!(valuation_drift(110.000001, 100.0, 100.0) < 0.0);
        assert!(valuation_drift(89.999999, 100.0, -100.0) > 0.0);
        for opening in [50.0, 200.0] {
            let mut price = opening;
            for _ in 0..720 {
                let drift = valuation_drift(price, 100.0, 0.0);
                let mean = 0.5 * crate::world_clock::log_return(0.03, 1.0, 0.5, drift)
                    + 0.5 * crate::world_clock::log_return(0.03, -1.0, 0.5, drift);
                price *= mean.exp();
            }
            assert!((price - (opening * 100.0).sqrt()).abs() < 1e-9);
        }
    }

    #[test]
    fn w133_monthly_anchor_uses_actual_transactions_and_actual_supply() {
        let mut w = crate::world_start::initialize_genesis(
            crate::world_config::WorldGenerationConfig::new_world(),
        ).unwrap();
        assert!(crate::stable_markets::enabled(&w));
        for row in &mut w.finance.market.cryptos {
            row.asset.prognose_target = Some(row.asset.kurs * 1.2);
        }
        let previous: Vec<_> = w.finance.market.cryptos.iter()
            .map(|row| (row.asset.prognose_target.unwrap(), row.asset.circulating_supply))
            .collect();
        monthly(&mut w, 0.04, 0.035);
        for (row, (target, previous_supply)) in w.finance.market.cryptos.iter().zip(previous) {
            let a = &row.asset;
            let factor = (a.transactions / a.previous_transactions).sqrt()
                * (previous_supply / a.circulating_supply);
            assert!((a.prognose_target.unwrap() / target - factor).abs() < 1e-12);
            assert_eq!(a.inflation_rate, a.circulating_supply_change);
            if a.task_type == "STORE" {
                assert_eq!(a.circulating_supply, previous_supply);
                assert_eq!(a.inflation_rate, 0.0);
            }
        }
    }
}
