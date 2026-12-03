//! W55: one price/FX/income basis; no separate investor or issuer payment book.
use crate::{
    investor_market::currency_strength, investor_types::PlayerEvent, world_start::GenesisWorld,
};
use std::collections::BTreeMap;

pub fn enabled(w: &GenesisWorld) -> bool {
    matches!(w.config.economic_model_version.as_str(), "fund-total-return-v1" | "coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")
}

/// Quote units remain those of the underlying, but every value is in GD.
/// Build once per marking pass, rather than scanning the world per holding.
pub(crate) fn marks(w: &GenesisWorld) -> BTreeMap<String, f64> {
    let mut p = BTreeMap::new();
    let fx = &w.finance.opening.waehrungen_staerke;
    let mut add = |kind: &str, id: &str, price: f64, currency: &str| {
        p.insert(
            crate::world_clock::key(kind, id),
            price * currency_strength(fx, currency),
        );
    };
    for r in &w.finance.market.companies {
        add("Stock", &r.ticker, r.asset.kurs, &r.asset.land);
    }
    for r in &w.finance.market.indices {
        add("Index", &r.ticker, r.asset.kurs, &r.asset.land);
    }
    for r in &w.finance.market.cryptos {
        add("Crypto", &r.ticker, r.asset.kurs, "GD");
    }
    for r in &w.finance.opening.commodities {
        add("Commodity", &r.ticker, r.asset.kurs, "GD");
    }
    for b in &w.finance.bonds.bonds {
        add("Bond", &b.symbol, b.price, &b.region);
    }
    crate::fund_daily::archived_gd_marks(&w.daily.fund_cache, fx, &mut p);
    p
}

/// The same consumed issuer event feeds direct ownership and fund ownership.
/// Only current-day per-share amounts survive; forecast yields never pay cash.
pub(crate) fn record_dividends(w: &mut GenesisWorld, events: &[PlayerEvent]) -> BTreeMap<String, f64> {
    let mut previous = BTreeMap::new();
    if !enabled(w) || w.daily.clock.is_none() {
        return previous;
    }
    let fx = &w.finance.opening.waehrungen_staerke;
    let c = w.daily.clock.as_mut().unwrap();
    let mut reductions = BTreeMap::new();
    for e in events {
        if let PlayerEvent::Dividend {
            ticker,
            price,
            rate,
            currency,
        } = e
        {
            let amount = price * rate * currency_strength(fx, currency);
            let key = crate::world_clock::key("Stock", ticker);
            if amount > 0. && !c.fund_dividends.contains_key(&key) {
                previous.insert(key.clone(), *price);
                c.fund_dividends.insert(key, amount);
                reductions.insert(ticker.as_str(), *rate);
            }
        }
    }
    if reductions.is_empty() {
        return previous;
    }
    // Current indices are price indices. Look through only their own weighted
    // exposure, leaving a separate directly-held stock exposure independent.
    for r in &mut w.finance.market.indices {
        let ret: f64 = r
            .asset
            .constituents
            .0
            .iter()
            .map(|(id, weight)| weight * reductions.get(id.as_str()).copied().unwrap_or(0.0))
            .sum();
        if ret != 0. {
            let k = crate::world_clock::key("Index", &r.ticker);
            let a = &mut r.asset;
            let amount = a.kurs * ret;
            previous.insert(k.clone(), a.kurs);
            c.fund_dividends.insert(k, amount * currency_strength(fx, &a.land));
            a.kurs -= amount;
            a.market_cap *= 1.0 - ret;
            a.aenderung = -ret * 100.0;
        }
    }
    previous
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fund_daily,
        fund_opening::{FundHolding, FundSelection},
        world_clock as clock,
        world_config::WorldGenerationConfig,
        world_start::initialize_genesis,
    };
    use chrono::{Duration, NaiveDate};
    fn near(a: f64, b: f64) {
        assert!(
            (a - b).abs() < 1e-9 * a.abs().max(b.abs()).max(1.),
            "{a} != {b}"
        );
    }
    fn fixture() -> GenesisWorld {
        let mut w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
        w.daily.clock = Some(Default::default());
        w.daily.fund_cache = Default::default();
        let mut f = w.finance.funds[0].clone();
        f.asset.land = "GD".into();
        f.asset.fund_type = "ETF".into();
        f.asset.kurs = 100.;
        f.asset.cash_allocation = 0.;
        f.asset.leverage = 1.;
        f.asset.rebalance_quarterly = false;
        let a = &mut w.finance.market.companies[0];
        a.asset.kurs = 100.;
        a.asset.aenderung = 0.;
        f.asset.holdings.entries = vec![FundHolding {
            ticker: a.ticker.clone(),
            asset_type: "Stock".into(),
            weight: 1.,
        }];
        w.finance.funds = vec![f];
        w.finance.market.companies.truncate(1);
        w.finance.market.indices.clear();
        w.finance.market.cryptos.clear();
        w.finance.opening.commodities.clear();
        w.finance.bonds.bonds.clear();
        w
    }
    fn nav(w: &GenesisWorld) -> f64 {
        w.daily.clock.as_ref().unwrap().nav[&w.finance.funds[0].ticker]
    }
    #[test]
    fn w55_fx_and_combined_returns_are_multiplicative() {
        for (local, fx, expected) in [(1., 1.5, 150.), (1.1, 1.05, 115.5)] {
            let mut w = fixture();
            let land = w.finance.market.companies[0].asset.land.clone();
            clock::begin_funds(&mut w);
            w.finance.market.companies[0].asset.kurs *= local;
            *w.finance.opening.waehrungen_staerke.get_mut(&land).unwrap() *= fx;
            clock::mark_funds(&mut w);
            near(nav(&w), expected);
            clock::mark_funds(&mut w);
            near(nav(&w), expected);
            clock::begin_funds(&mut w);
            clock::mark_funds(&mut w);
            near(nav(&w), expected);
        }
        let mut w = fixture();
        let land = w.finance.market.companies[0].asset.land.clone();
        w.finance.funds[0].asset.land = land.clone();
        clock::begin_funds(&mut w);
        *w.finance.opening.waehrungen_staerke.get_mut(&land).unwrap() *= 1.5;
        clock::mark_funds(&mut w);
        near(nav(&w), 100.);
    }
    #[test]
    fn w55_dividend_is_actual_once_and_signed() {
        for (leverage, cash) in [(1., 0.), (2., 0.), (-1., 0.), (-2., 0.), (1., 0.2)] {
            let mut w = fixture();
            w.finance.funds[0].asset.leverage = leverage;
            w.finance.funds[0].asset.cash_allocation = cash;
            w.finance.funds[0].asset.fund_type = if leverage < 0. {
                "Short ETF"
            } else {
                "Leveraged ETF"
            }
            .into();
            let a = &w.finance.market.companies[0];
            let event = PlayerEvent::Dividend {
                ticker: a.ticker.clone(),
                price: 100.,
                rate: 0.01,
                currency: a.asset.land.clone(),
            };
            let cash_before = serde_json::to_value(&w.finance.opening.player).unwrap();
            w.finance.market.companies[0].asset.kurs = 99.;
            record_dividends(&mut w, &[event.clone()]);
            record_dividends(&mut w, &[event]);
            clock::begin_funds(&mut w);
            clock::mark_funds(&mut w);
            near(nav(&w), 100.);
            w.finance.market.companies[0].asset.kurs = 100.;
            clock::mark_funds(&mut w);
            near(nav(&w), 100. + (1. - cash) * leverage);
            clock::mark_funds(&mut w);
            clock::begin_funds(&mut w);
            clock::mark_funds(&mut w);
            near(nav(&w), 100. + (1. - cash) * leverage);
            assert_eq!(
                serde_json::to_value(&w.finance.opening.player).unwrap(),
                cash_before
            );
        }
        let mut w = fixture();
        w.finance.market.companies[0].asset.dividend_yield = 0.8;
        clock::begin_funds(&mut w);
        clock::mark_funds(&mut w);
        near(nav(&w), 100.);
    }
    #[test]
    fn w55_index_dividend_lookthrough_uses_exposure_once() {
        let full = initialize_genesis(WorldGenerationConfig::default()).unwrap();
        let mut w = fixture();
        let mut index = full.finance.market.indices[0].clone();
        index.asset.kurs = 200.;
        index.asset.land = "GD".into();
        index.asset.constituents.0 = vec![(w.finance.market.companies[0].ticker.clone(), 1.)];
        w.finance.funds[0].asset.holdings.entries = vec![
            FundHolding {
                ticker: index.ticker.clone(),
                asset_type: "Index".into(),
                weight: 0.6,
            },
            FundHolding {
                ticker: w.finance.market.companies[0].ticker.clone(),
                asset_type: "Stock".into(),
                weight: 0.4,
            },
        ];
        w.finance.market.indices = vec![index];
        let a = &w.finance.market.companies[0];
        let e = PlayerEvent::Dividend {
            ticker: a.ticker.clone(),
            price: 100.,
            rate: 0.01,
            currency: a.asset.land.clone(),
        };
        w.finance.market.companies[0].asset.kurs = 99.;
        record_dividends(&mut w, &[e]);
        near(w.finance.market.indices[0].asset.kurs, 198.);
        clock::begin_funds(&mut w);
        clock::mark_funds(&mut w);
        near(nav(&w), 100.);
        w.finance.market.companies[0].asset.kurs = 100.;
        w.finance.market.indices[0].asset.kurs = 200.;
        clock::mark_funds(&mut w);
        near(nav(&w), 101.);
    }
    fn bond_fixture() -> GenesisWorld {
        let full = initialize_genesis(WorldGenerationConfig::default()).unwrap();
        let mut w = fixture();
        let mut b = full.finance.bonds.bonds[0].clone();
        b.price = 100.;
        b.fair_price = 100.;
        b.nominal = 100.;
        b.coupon = 0.05;
        b.yield_to_maturity = 0.8;
        b.aenderung = 0.;
        b.defaulted = Some(false);
        b.issue_date = "1990-01-01".into();
        b.maturity_date = "2100-01-01".into();
        w.finance.funds[0].asset.holdings.entries = vec![FundHolding {
            ticker: b.symbol.clone(),
            asset_type: "Bond".into(),
            weight: 1.,
        }];
        w.finance.bonds.bonds = vec![b];
        w.finance.market.companies.clear();
        w
    }
    #[test]
    fn w55_calendar_coupon_365_366_and_close_idempotency() {
        for days in [365, 366] {
            let mut w = bond_fixture();
            let start = NaiveDate::from_ymd_opt(1992, 1, 1).unwrap();
            for d in 0..days {
                let date = start + Duration::days(d);
                w.finance.opening.datum = format!("{date}T00:00:00");
                clock::begin_funds(&mut w);
                clock::mark_funds(&mut w);
                fund_daily::update(&mut w, date);
                let old = nav(&w);
                let aum = w.finance.funds[0].asset.aum;
                let rng = serde_json::to_value(&w.rng).unwrap();
                fund_daily::update(&mut w, date);
                clock::mark_funds(&mut w);
                near(nav(&w), old);
                near(w.finance.funds[0].asset.aum, aum);
                assert_eq!(serde_json::to_value(&w.rng).unwrap(), rng);
            }
            near(nav(&w), 100. * (1_f64 + 0.05 / 365.).powi(days as i32));
        }
    }
    #[test]
    fn w55_coupon_uses_face_price_fx_and_stops_at_default_maturity() {
        for (price, nominal, defaulted, maturity, expected) in [
            (
                80.,
                100.,
                false,
                "2100-01-01",
                100. + 100. * 0.05 / 365. / 0.8,
            ),
            (70., 70., false, "2100-01-01", 100. + 100. * 0.05 / 365.),
            (100., 100., true, "2100-01-01", 100.),
            (100., 100., false, "1990-01-01", 100.),
        ] {
            let mut w = bond_fixture();
            let b = &mut w.finance.bonds.bonds[0];
            b.price = price;
            b.nominal = nominal;
            b.defaulted = Some(defaulted);
            b.maturity_date = maturity.into();
            clock::begin_funds(&mut w);
            clock::mark_funds(&mut w);
            fund_daily::update(&mut w, NaiveDate::from_ymd_opt(1990, 1, 1).unwrap());
            near(nav(&w), expected);
        }
        let mut w = bond_fixture();
        let land = w.finance.bonds.bonds[0].region.clone();
        clock::begin_funds(&mut w);
        *w.finance.opening.waehrungen_staerke.get_mut(&land).unwrap() *= 1.5;
        clock::mark_funds(&mut w);
        fund_daily::update(&mut w, NaiveDate::from_ymd_opt(1990, 1, 1).unwrap());
        near(nav(&w), 150. + 150. * 0.05 / 365.);
    }
    #[test]
    fn w55_weighting_is_invariant_under_currency_denomination() {
        let mut w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
        let selection = FundSelection {
            fund_type: "World Fund".into(),
            strategy: "Value".into(),
            ziel: "GD".into(),
            branche: "".into(),
            tracked_index: None,
        };
        let select = |w: &GenesisWorld| {
            crate::fund_opening::select_underlyings_in_currency(
                &w.finance.market,
                &w.finance.bonds,
                &w.finance.opening.commodities,
                &selection,
                Some(&w.finance.opening.waehrungen_staerke),
            )
        };
        let before = select(&w);
        let land = w.finance.market.companies[0].asset.land.clone();
        for c in &mut w.finance.market.companies {
            if c.asset.land == land {
                c.asset.kurs *= 10.;
                c.asset.market_cap *= 10.;
            }
        }
        *w.finance.opening.waehrungen_staerke.get_mut(&land).unwrap() /= 10.;
        let after = select(&w);
        assert_eq!(
            serde_json::to_value(before).unwrap(),
            serde_json::to_value(after).unwrap()
        );
    }
}
