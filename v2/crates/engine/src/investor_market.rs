//! V1 market lookup precedence and accounting currency conversion.
use crate::{investor_types::OwnedBond, world_start::GenesisWorld};
use serde::Serialize;
#[derive(Debug, Clone, Serialize)]
pub struct InvestorQuote {
    pub ticker: String,
    pub name: String,
    pub asset_type: String,
    pub region: String,
    pub sector: String,
    pub price: f64,
    pub change: f64,
    pub spot_allowed: bool,
    pub future_allowed: bool,
}
pub fn quote(w: &GenesisWorld, ticker: &str) -> Option<InvestorQuote> {
    let (name, kind, region, sector, price, change) = if let Some(r) = w
        .finance
        .market
        .companies
        .iter()
        .find(|r| r.ticker == ticker)
    {
        let a = &r.asset;
        (
            &a.name,
            "Stock",
            a.land.as_str(),
            a.branche.as_str(),
            a.kurs,
            a.aenderung,
        )
    } else if let Some(r) = w
        .finance
        .opening
        .commodities
        .iter()
        .find(|r| r.ticker == ticker)
    {
        let a = &r.asset;
        (
            &a.name,
            "Commodity",
            "GD",
            a.kategorie.as_str(),
            a.kurs,
            a.aenderung,
        )
    } else if let Some(r) = w.finance.market.cryptos.iter().find(|r| r.ticker == ticker) {
        let a = &r.asset;
        (
            &a.name,
            "Crypto",
            "GD",
            a.branche.as_str(),
            a.kurs,
            a.aenderung,
        )
    } else if let Some(r) = w.finance.funds.iter().find(|r| r.ticker == ticker) {
        let a = &r.asset;
        (
            &a.name,
            "Fund",
            a.ziel.as_str(),
            a.branche.as_str(),
            a.kurs,
            a.aenderung,
        )
    } else if let Some(r) = w.finance.market.indices.iter().find(|r| r.ticker == ticker) {
        let a = &r.asset;
        (
            &a.name,
            "Index",
            a.land.as_str(),
            a.branche.as_str(),
            a.kurs,
            a.aenderung,
        )
    } else if let Some(r) = w.derivatives.iter().find(|r| r.ticker == ticker) {
        let a = &r.asset;
        (
            &a.name,
            "Derivative",
            a.land.as_str(),
            a.branche.as_str(),
            a.kurs,
            a.aenderung,
        )
    } else {
        return None;
    };
    let index_reserved = w.finance.market.indices.iter().any(|r| r.ticker == ticker);
    let derivative = w.derivatives.iter().find(|r| r.ticker == ticker);
    let spot = !index_reserved
        && derivative
            .is_none_or(|r| crate::investor_types::spot_derivative(&r.asset.instrument_type));
    let future = !index_reserved
        && (matches!(kind, "Stock" | "Commodity" | "Crypto")
            || (kind == "Derivative"
                && derivative.is_some_and(|r| {
                    crate::investor_types::dated_future(&r.asset.instrument_type)
                })));
    Some(InvestorQuote {
        ticker: ticker.into(),
        name: name.clone(),
        asset_type: kind.into(),
        region: region.into(),
        sector: sector.into(),
        price,
        change,
        spot_allowed: spot,
        future_allowed: future,
    })
}
pub fn strength(w: &GenesisWorld, currency: &str) -> f64 {
    currency_strength(&w.finance.opening.waehrungen_staerke, currency)
}
/// W45: GD is the fixed accounting unit. XAU remains a separate GD quote;
/// changing that asset quote must not revalue every national currency.
pub(crate) fn currency_strength(
    strengths: &std::collections::BTreeMap<String, f64>,
    currency: &str,
) -> f64 {
    if currency == "GD" {
        1.0
    } else {
        strengths.get(currency)
            .copied()
            .unwrap_or(1.0)
            .max(0.0001)
    }
}
pub(crate) fn currency_rate(
    strengths: &std::collections::BTreeMap<String, f64>,
    from: &str,
    to: &str,
) -> f64 {
    currency_strength(strengths, from) / currency_strength(strengths, to)
}

/// Actual Qt accounting uses AssetRepository: derivatives precede indices, and
/// standalone indices have no accounting currency. Preview uses MarketDataService.
pub fn accounting_quote(w: &GenesisWorld, ticker: &str) -> Option<InvestorQuote> {
    let earlier = w
        .finance
        .market
        .companies
        .iter()
        .any(|r| r.ticker == ticker)
        || w.finance
            .opening
            .commodities
            .iter()
            .any(|r| r.ticker == ticker)
        || w.finance.market.cryptos.iter().any(|r| r.ticker == ticker)
        || w.finance.funds.iter().any(|r| r.ticker == ticker);
    if earlier {
        return quote(w, ticker);
    }
    if let Some(r) = w.derivatives.iter().find(|r| r.ticker == ticker) {
        let a = &r.asset;
        return Some(InvestorQuote {
            ticker: ticker.into(),
            name: a.name.clone(),
            asset_type: "Derivative".into(),
            region: a.land.clone(),
            sector: a.branche.clone(),
            price: a.kurs,
            change: a.aenderung,
            spot_allowed: crate::investor_types::spot_derivative(&a.instrument_type),
            future_allowed: crate::investor_types::dated_future(&a.instrument_type),
        });
    }
    None
}
pub fn convert(w: &GenesisWorld, amount: f64, from: &str, to: &str) -> f64 {
    if from == to {
        amount
    } else {
        amount * (strength(w, from) / strength(w, to))
    }
}
pub fn bond_value(w: &GenesisWorld, b: &OwnedBond) -> f64 {
    if b.nominal <= 0.0 {
        return 0.0;
    }
    let price = b.market_price.or(b.price).or_else(|| {
        b.symbol
            .as_ref()
            .and_then(|s| w.finance.bonds.get(s))
            .map(|b| b.price)
    });
    let face=b.symbol.as_ref().and_then(|s|w.finance.bonds.get(s)).filter(|b|b.issuer_type=="Government").map_or_else(||b.metadata.get("sovereign_face").and_then(serde_json::Value::as_f64).unwrap_or(100.),|b|b.nominal);
    price.map_or(b.nominal, |price| b.nominal * price / face.max(1e-12))
}
pub fn net_worth(w: &GenesisWorld) -> f64 {
    let p = &w.finance.opening.player;
    let mut value = p.bargeld;
    for (c, amount) in &p.forex_depot {
        value += convert(w, *amount, c, "GD");
    }
    if let Some(clock) = &w.daily.clock {
        value += clock.receivables.iter().map(|(c, amount)| convert(w, *amount, c, "GD")).sum::<f64>();
    }
    for (t, a) in p.depot.iter() {
        if a.stueck > 0.0 {
            if let Some(q) = accounting_quote(w, t) {
                value += convert(w, a.stueck * q.price, &q.region, "GD");
            }
        }
    }
    for b in &p.anleihen {
        value += convert(w, bond_value(w, b), &b.land, "GD");
    }
    for a in p.perpetuals.values() {
        if let Some(q) = accounting_quote(w, &a.ticker) {
            let pnl = if a.typ == "LONG" {
                (q.price - a.einstiegskurs) * a.groesse
            } else {
                (a.einstiegskurs - q.price) * a.groesse
            };
            value += convert(w, (a.margin + pnl).max(0.0), &a.land, "GD");
        }
    }
    let mut debt = 0.0;
    for (c, amount) in &p.kredite {
        debt += convert(w, *amount, c, "GD");
    }
    value - debt
}
