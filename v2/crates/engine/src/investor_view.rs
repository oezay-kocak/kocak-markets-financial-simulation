//! Bounded market rows and current V1 portfolio/accounting views, without persistence.
use crate::{
    investor_market::{InvestorQuote, convert, net_worth, quote},
    investor_types::OwnedBond,
    python_numeric::sum,
    world_start::GenesisWorld,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
#[derive(Debug, Serialize)]
pub struct AssetPage {
    pub total: usize,
    pub offset: usize,
    pub rows: Vec<InvestorQuote>,
}
pub fn assets(w: &GenesisWorld, kind: &str, search: &str, offset: usize) -> AssetPage {
    let mut keys: Vec<(&str, &str)> = vec![];
    keys.extend(
        w.finance
            .market
            .companies
            .iter()
            .map(|r| ("Stock", r.ticker.as_str())),
    );
    keys.extend(
        w.finance
            .opening
            .commodities
            .iter()
            .map(|r| ("Commodity", r.ticker.as_str())),
    );
    keys.extend(
        w.finance
            .market
            .cryptos
            .iter()
            .map(|r| ("Crypto", r.ticker.as_str())),
    );
    keys.extend(w.finance.funds.iter().map(|r| ("Fund", r.ticker.as_str())));
    keys.extend(
        w.finance
            .market
            .indices
            .iter()
            .map(|r| ("Index", r.ticker.as_str())),
    );
    keys.extend(
        w.derivatives
            .iter()
            .map(|r| ("Derivative", r.ticker.as_str())),
    );
    let search = search.trim().to_lowercase();
    let mut matches = vec![];
    for (k, ticker) in keys {
        if !kind.is_empty() && kind != k {
            continue;
        }
        if let Some(mut q) = quote(w, ticker) {
            if k == "Index" {
                let a = &w
                    .finance
                    .market
                    .indices
                    .iter()
                    .find(|r| r.ticker == ticker)
                    .unwrap()
                    .asset;
                q.name = a.name.clone();
                q.price = a.kurs;
                q.change = a.aenderung;
                q.region = a.land.clone();
                q.sector = a.branche.clone();
                q.asset_type = "Index".into();
                q.spot_allowed = false;
                q.future_allowed = false;
            }
            if search.is_empty()
                || format!("{} {} {} {}", q.ticker, q.name, q.region, q.sector)
                    .to_lowercase()
                    .contains(&search)
            {
                matches.push(q);
            }
        }
    }
    let total = matches.len();
    let rows = matches.into_iter().skip(offset).take(100).collect();
    AssetPage {
        total,
        offset,
        rows,
    }
}
#[derive(Debug, Serialize)]
pub struct PositionView {
    pub ticker: String,
    pub name: String,
    pub quantity: f64,
    pub average_price: f64,
    pub last_price: f64,
    pub value_local: f64,
    pub cost_local: f64,
    pub pnl_local: f64,
    pub pnl_percent: f64,
    pub region: String,
    pub sector: String,
    pub asset_type: String,
}
#[derive(Debug, Serialize)]
pub struct FutureView {
    pub position_id: String,
    pub ticker: String,
    pub direction: String,
    pub leverage: u32,
    pub margin: f64,
    pub size: f64,
    pub entry_price: f64,
    pub last_price: f64,
    pub pnl_local: f64,
    pub region: String,
    pub liquidation_price: f64,
    pub expires_at: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct CashView {
    pub can_exchange: bool,
    pub currency: String,
    pub amount: f64,
    pub debt: f64,
    pub amount_gd: f64,
    pub strength: f64,
}
#[derive(Debug, Serialize)]
pub struct InvestorView {
    pub net_worth_gd: f64,
    pub total_value_gd: f64,
    pub total_cost_gd: f64,
    pub unrealized_pnl_gd: f64,
    pub unrealized_pnl_percent: f64,
    pub gross_exposure_gd: f64,
    pub leveraged_exposure_gd: f64,
    pub region_exposure: BTreeMap<String, f64>,
    pub sector_exposure: BTreeMap<String, f64>,
    pub asset_type_exposure: BTreeMap<String, f64>,
    pub positions: Vec<PositionView>,
    pub futures: Vec<FutureView>,
    pub cash: Vec<CashView>,
    pub bonds: Vec<OwnedBond>,
    pub realized: Vec<(String, f64)>,
    pub wealth_history: Vec<(f64, String)>,
    pub news: Vec<Value>,
}
// portfolio.py combines books with dict.update (last book wins), while its type
// label and accounting lookup use first membership. Preserve that distinction.
pub(crate) fn analytics_quote(w: &GenesisWorld, ticker: &str) -> Option<InvestorQuote> {
    let mut q = quote(w, ticker)?;
    let kind = q.asset_type.clone();
    // The Qt analytics merge every book, including commodity/crypto/fund
    // collisions, before the later index and derivative books below.
    if let Some(r) = w
        .finance
        .opening
        .commodities
        .iter()
        .find(|r| r.ticker == ticker)
    {
        q.price = r.asset.kurs;
        q.region = "GD".into();
        q.name = r.asset.name.clone();
        q.sector = r.asset.kategorie.clone();
    }
    if let Some(r) = w.finance.market.cryptos.iter().find(|r| r.ticker == ticker) {
        q.price = r.asset.kurs;
        q.region = "GD".into();
        q.name = r.asset.name.clone();
        q.sector = r.asset.branche.clone();
    }
    if let Some(r) = w.finance.funds.iter().find(|r| r.ticker == ticker) {
        q.price = r.asset.kurs;
        q.region = r.asset.land.clone();
        q.name = r.asset.name.clone();
        q.sector = r.asset.branche.clone();
    }
    if let Some(a) = w
        .finance
        .market
        .indices
        .iter()
        .find(|r| r.ticker == ticker)
        .map(|r| &r.asset)
    {
        q.price = a.kurs;
        q.region = a.land.clone();
        q.name = a.name.clone();
        q.sector = a.branche.clone();
    }
    if let Some(a) = w
        .derivatives
        .iter()
        .find(|r| r.ticker == ticker)
        .map(|r| &r.asset)
    {
        q.price = a.kurs;
        q.region = a.land.clone();
        q.name = a.name.clone();
        q.sector = a.branche.clone();
    }
    q.asset_type = kind;
    Some(q)
}
pub fn snapshot(w: &GenesisWorld) -> InvestorView {
    let p = &w.finance.opening.player;
    let mut positions = vec![];
    let mut region_exposure = BTreeMap::new();
    let mut sector_exposure = BTreeMap::new();
    let mut asset_type_exposure = BTreeMap::new();
    for (ticker, a) in p.depot.iter() {
        let q = analytics_quote(w, ticker);
        let price = q.as_ref().map_or(0.0, |q| q.price);
        let region = q.as_ref().map_or("GD", |q| q.region.as_str());
        let sector = q.as_ref().map_or("Other", |q| q.sector.as_str());
        let kind = q.as_ref().map_or("Other", |q| q.asset_type.as_str());
        let value = a.stueck * price;
        let cost = a.stueck * a.kaufkurs;
        let pnl = value - cost;
        let gd = convert(w, value, region, "GD");
        *region_exposure.entry(region.into()).or_default() += gd;
        *sector_exposure.entry(sector.into()).or_default() += gd;
        *asset_type_exposure.entry(kind.into()).or_default() += gd;
        positions.push(PositionView {
            ticker: ticker.into(),
            name: q.as_ref().map_or(ticker, |q| q.name.as_str()).into(),
            quantity: a.stueck,
            average_price: a.kaufkurs,
            last_price: price,
            value_local: value,
            cost_local: cost,
            pnl_local: pnl,
            pnl_percent: if cost != 0.0 { pnl / cost * 100.0 } else { 0.0 },
            region: region.into(),
            sector: sector.into(),
            asset_type: kind.into(),
        });
    }
    let total_value = sum(positions
        .iter()
        .map(|p| convert(w, p.value_local, &p.region, "GD")));
    let total_cost = sum(positions
        .iter()
        .map(|p| convert(w, p.cost_local, &p.region, "GD")));
    let mut leveraged = 0.0;
    let mut futures = vec![];
    for (id, a) in p.perpetuals.iter() {
        let q = analytics_quote(w, &a.ticker);
        let price = q.as_ref().map_or(a.einstiegskurs, |q| q.price);
        let exposure = convert(w, (a.groesse * price).abs(), &a.land, "GD");
        leveraged += exposure;
        let kind = q.as_ref().map_or("Other", |q| q.asset_type.as_str());
        *region_exposure.entry(a.land.clone()).or_default() += exposure;
        *asset_type_exposure.entry(kind.into()).or_default() += exposure;
        let actual = quote(w, &a.ticker).map_or(a.einstiegskurs, |q| q.price);
        let pnl = if a.typ == "LONG" {
            (actual - a.einstiegskurs) * a.groesse
        } else {
            (a.einstiegskurs - actual) * a.groesse
        };
        let liquidation = a.einstiegskurs
            * if a.typ == "SHORT" {
                1.0 + 1.0 / a.hebel.max(1) as f64
            } else {
                1.0 - 1.0 / a.hebel.max(1) as f64
            };
        futures.push(FutureView {
            position_id: id.into(),
            ticker: a.ticker.clone(),
            direction: a.typ.clone(),
            leverage: a.hebel,
            margin: a.margin,
            size: a.groesse,
            entry_price: a.einstiegskurs,
            last_price: actual,
            pnl_local: pnl,
            region: a.land.clone(),
            liquidation_price: liquidation,
            expires_at: a.expires_at.clone(),
        });
    }
    let mut currencies: Vec<String> = w
        .finance
        .opening
        .currencies
        .iter()
        .map(|c| c.key.clone())
        .collect();
    for c in p.forex_depot.keys().chain(p.kredite.keys()) {
        if !currencies.contains(c) {
            currencies.push(c.clone());
        }
    }
    let cash = currencies
        .into_iter()
        .map(|currency| CashView {
            can_exchange: crate::investor_trading::exchange_currency_known(w, &currency),
            amount: p.forex_depot.get(&currency).copied().unwrap_or(0.0),
            debt: p.kredite.get(&currency).copied().unwrap_or(0.0),
            amount_gd: convert(
                w,
                p.forex_depot.get(&currency).copied().unwrap_or(0.0),
                &currency,
                "GD",
            ),
            strength: crate::investor_market::strength(w, &currency),
            currency,
        })
        .collect();
    let mut news: Vec<_> = w
        .daily
        .player_news
        .iter()
        .chain(&w.finance.opening.status.news)
        .cloned()
        .collect();
    let day = |v: &Value| {
        v.get(0)
            .and_then(Value::as_str)
            .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%d.%m.%Y").ok())
    };
    news.sort_by_key(|v| std::cmp::Reverse(day(v)));
    news.truncate(50);
    InvestorView {
        net_worth_gd: net_worth(w),
        total_value_gd: total_value,
        total_cost_gd: total_cost,
        unrealized_pnl_gd: total_value - total_cost,
        unrealized_pnl_percent: if total_cost != 0.0 {
            (total_value - total_cost) / total_cost * 100.0
        } else {
            0.0
        },
        gross_exposure_gd: total_value + leveraged,
        leveraged_exposure_gd: leveraged,
        region_exposure,
        sector_exposure,
        asset_type_exposure,
        positions,
        futures,
        cash,
        bonds: p.anleihen.clone(),
        realized: p.realisierte_guv_historie.clone(),
        wealth_history: p.wealth_history.clone(),
        news,
    }
}
