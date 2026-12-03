//! Daily closing observations for the last month of the aggregate start.
use super::{Prices, bond_funds::HeldBonds, date_label, normal, prices, sum};
use crate::{daily_types::PricePoint, world_start::GenesisWorld};
use chrono::{Datelike, NaiveDate};
use std::collections::{BTreeMap, HashMap};

pub(super) struct Opening {
    prices: Prices,
    fx: BTreeMap<String, f64>,
}

impl Opening {
    pub(super) fn capture(w: &GenesisWorld) -> Self {
        let mut opening = prices(w);
        opening.extend(w.finance.funds.iter().map(|r| (("Fund".into(), r.ticker.clone()), r.asset.kurs)));
        Self { prices: opening, fx: w.finance.opening.waehrungen_staerke.clone() }
    }
}

struct MarketDays {
    labels: Vec<String>,
    common: Vec<f64>,
    dates: Vec<NaiveDate>,
}

impl MarketDays {
    fn new(seed: i64, start: NaiveDate, end: NaiveDate, weekends: bool) -> Self {
        let dates: Vec<_> = start.iter_days().take_while(|d| *d <= end)
            .filter(|d| weekends || d.weekday().number_from_monday() <= 5).collect();
        let labels = dates.iter().copied().map(date_label).collect();
        let common = dates.iter().map(|d| normal(seed, *d, "opening-market-cycle", 0., 0.004)).collect();
        Self { labels, common, dates }
    }

    fn path(&self, seed: i64, ticker: &str, opening: f64, close: f64, volatility: f64) -> Vec<PricePoint> {
        // The monthly economic move supplies the drift. Shared and individual
        // daily shocks distribute that move inside the month in log space.
        let shocks: Vec<_> = self.dates.iter().zip(&self.common)
            .map(|(day, common)| common + normal(seed, *day, ticker, 0., volatility)).collect();
        let drift = (close / opening).ln();
        let sum: f64 = shocks.iter().sum();
        let mut cumulative = 0.;
        self.labels.iter().zip(shocks).enumerate().map(|(i, (date, shock))| {
            cumulative += shock;
            let position = (i + 1) as f64 / self.labels.len() as f64;
            let value = if i + 1 == self.labels.len() { close }
                else { opening * (drift * position + cumulative - sum * position).exp() };
            (value, date.clone(), String::new()).into()
        }).collect()
    }
}

pub(super) fn install(w: &mut GenesisWorld, open: Opening, start: NaiveDate, end: NaiveDate, bonds: &HeldBonds) {
    let seed = w.config.seed;
    let weekdays = MarketDays::new(seed, start, end, false);
    let continuous = MarketDays::new(seed, start, end, true);
    let mut base: HashMap<(&str, &str), (f64, &[PricePoint])> = HashMap::new();
    macro_rules! path {
        ($rows:expr, $kind:literal, $days:expr, $vol:expr) => {
            for row in $rows {
                let opening = open.prices[&($kind.into(), row.ticker.clone())];
                row.asset.historie = $days.path(seed, &row.ticker, opening, row.asset.kurs, $vol);
            }
        };
    }
    let market = &mut w.finance.market;
    path!(&mut market.companies, "Stock", weekdays, 0.009);
    path!(&mut w.finance.opening.commodities, "Commodity", weekdays, 0.011);
    path!(&mut market.cryptos, "Crypto", continuous, 0.019);
    let stocks: HashMap<_, _> = market.companies.iter()
        .map(|s| (s.ticker.as_str(), (s.asset.aktien_anzahl.max(1.), s.asset.historie.as_slice())))
        .collect();
    macro_rules! mark {
        ($rows:expr, $kind:literal) => {
            for row in $rows {
                let opening = open.prices[&($kind.into(), row.ticker.clone())];
                base.insert(($kind, &row.ticker), (opening, &row.asset.historie));
            }
        };
    }
    mark!(&market.companies, "Stock");
    mark!(&w.finance.opening.commodities, "Commodity");
    mark!(&market.cryptos, "Crypto");
    for row in &mut market.indices {
        let opening = open.prices[&("Index".into(), row.ticker.clone())];
        let members: Vec<_> = row.asset.constituents.0.iter()
            .filter_map(|(ticker, _)| stocks.get(ticker.as_str())).collect();
        let end_cap = sum(members.iter().map(|(shares, h)| shares * h.last().unwrap().close()));
        row.asset.historie = weekdays.labels.iter().enumerate().map(|(i, date)| {
            let close = if i + 1 == weekdays.labels.len() || end_cap <= 0. { row.asset.kurs }
                else { (row.asset.kurs * sum(members.iter().map(|(shares, h)| shares * h[i].close())) / end_cap).max(0.05) };
            (close, date.clone(), String::new()).into()
        }).collect();
        base.insert(("Index", &row.ticker), (opening, &row.asset.historie));
    }
    let crypto_sessions: HashMap<_, _> = continuous.dates.iter().copied().enumerate().map(|(i, day)| (day, i)).collect();
    let calendar_days = ((end - start).num_days() + 1) as f64;
    for row in &mut w.finance.funds {
        let opening = open.prices[&("Fund".into(), row.ticker.clone())].max(0.05);
        let holdings: Vec<_> = row.asset.holdings.entries.iter().filter_map(|h|
            base.get(&(h.asset_type.as_str(), h.ticker.as_str())).map(|&(price, path)|
                (h.weight, price, path, h.asset_type == "Crypto"))).collect();
        let bond_holdings: Vec<_> = row.asset.holdings.entries.iter().filter(|h| h.asset_type == "Bond").collect();
        let leverage = if ["Short ETF", "Leveraged ETF", "Short Leveraged ETF"].contains(&row.asset.fund_type.as_str()) {
            row.asset.leverage
        } else { 1. };
        let invested = leverage * (1. - row.asset.cash_allocation.clamp(0., 1.));
        row.asset.historie = weekdays.labels.iter().enumerate().map(|(i, date)| {
            let value = if i + 1 == weekdays.labels.len() { row.asset.kurs } else {
                let ret = holdings.iter().map(|(weight, price, path, crypto)| {
                    let point = if *crypto { crypto_sessions[&weekdays.dates[i]] } else { i };
                    weight * (path[point].close() / price - 1.)
                }).sum::<f64>();
                let fraction = ((weekdays.dates[i] - start).num_days() + 1) as f64 / calendar_days;
                let bond_return: f64 = bond_holdings.iter().filter_map(|h|
                    bonds.gain(&h.ticker, &row.asset.land, fraction).map(|gain| h.weight * gain)).sum();
                (opening * (1. + (ret + bond_return) * invested).max(0.05)).max(0.05)
            };
            (value, date.clone(), String::new()).into()
        }).collect();
    }
    for series in &mut w.finance.opening.forex_history {
        let Some(base) = series.pair.strip_suffix("/GD") else { continue; };
        let close = w.finance.opening.waehrungen_staerke[base];
        series.points = weekdays.path(seed, &series.pair, open.fx[base], close, 0.0018)
            .into_iter().zip(&weekdays.labels).map(|(p, date)| (p.close(), date.clone().into(), String::new().into())).collect();
    }
}
