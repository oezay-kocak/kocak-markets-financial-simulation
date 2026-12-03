//! V1 trading.py/trade_preview.py: local-or-GD funding, contracts and realized PnL.
use crate::{
    daily::{date_time, today},
    investor_market::{accounting_quote, convert, quote},
    investor_types::{
        FuturePosition, SpotContract, SpotPosition, cds, dated_future, spot_derivative,
    },
    world_start::GenesisWorld,
};
use chrono::Duration;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct TradeValidation {
    pub is_valid: bool,
    pub message: String,
    pub required_amount: f64,
    pub available_amount: f64,
    pub max_quantity: Option<f64>,
}
impl TradeValidation {
    fn invalid(message: &str) -> Self {
        Self {
            is_valid: false,
            message: message.into(),
            required_amount: 0.0,
            available_amount: 0.0,
            max_quantity: None,
        }
    }
}
fn balance(w: &GenesisWorld, currency: &str) -> f64 {
    w.finance
        .opening
        .player
        .forex_depot
        .get(currency)
        .copied()
        .unwrap_or(0.0)
}
fn available(w: &GenesisWorld, currency: &str) -> f64 {
    balance(w, currency).max(convert(w, balance(w, "GD"), "GD", currency))
}
pub fn validate(
    w: &GenesisWorld,
    ticker: &str,
    mode: &str,
    side: &str,
    amount: f64,
    leverage: u32,
) -> TradeValidation {
    if !amount.is_finite() || amount <= 0.0 {
        return TradeValidation::invalid("Amount must be positive.");
    }
    let Some(q) = quote(w, ticker) else {
        return TradeValidation::invalid("Unknown or non-tradable asset.");
    };
    if !q.price.is_finite() || q.price <= 0.0 {
        return TradeValidation::invalid("Unknown or non-tradable asset.");
    }
    if let Err(e)=crate::world_clock::require_open(w,&q.asset_type,ticker){return TradeValidation::invalid(&e);}
    if q.asset_type == "Index" {
        return TradeValidation::invalid("Indices are not directly tradable.");
    }
    let mode = mode.to_uppercase();
    let side = side.to_uppercase();
    let (required, available, max_quantity, message) = if mode == "SPOT" {
        if q.asset_type == "Derivative"
            && w.derivatives
                .iter()
                .find(|r| r.ticker == ticker)
                .is_some_and(|r| !spot_derivative(&r.asset.instrument_type))
        {
            return TradeValidation::invalid("This derivative trades through futures only.");
        }
        if side == "BUY" {
        if q.asset_type=="Stock" && w.finance.opening.mergers.is_some(){if let Some(c)=w.finance.market.companies.iter().find(|r|r.ticker==ticker){
            let held=w.finance.opening.player.depot.get(ticker).map_or(0.,|p|p.stueck);if held+amount>c.asset.aktien_anzahl{return TradeValidation::invalid("Kauf übersteigt die ausgegebene Aktienzahl.");}
        }}
            let required = amount * q.price;
            let have = available(w, &q.region);
            (
                required,
                have,
                have / q.price,
                format!("Insufficient {} balance or GD reserve.", q.region),
            )
        } else if side == "SELL" {
            let held = w
                .finance
                .opening
                .player
                .depot
                .get(ticker)
                .map_or(0.0, |p| p.stueck);
            (amount, held, held, "Not enough inventory.".into())
        } else {
            return TradeValidation::invalid("Unsupported spot side.");
        }
    } else if mode == "FUTURE" {
        if side != "LONG" && side != "SHORT" {
            return TradeValidation::invalid("Future direction must be LONG or SHORT.");
        }
        if !(1..=5).contains(&leverage) {
            return TradeValidation::invalid("Leverage must be between 1x and 5x.");
        }
        let have = available(w, &q.region);
        (
            amount,
            have,
            have * leverage as f64 / q.price,
            format!("Insufficient {} balance or GD reserve.", q.region),
        )
    } else {
        return TradeValidation::invalid("Unsupported trade mode.");
    };
    let valid = available + 1e-9 >= required;
    TradeValidation {
        is_valid: valid,
        message: if valid { String::new() } else { message },
        required_amount: required,
        available_amount: available,
        max_quantity: Some(max_quantity),
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct TradePreview {
    pub ticker: String,
    pub side: String,
    pub region: String,
    pub price: f64,
    pub quantity: f64,
    pub notional: f64,
    pub margin: f64,
    pub leverage: u32,
    pub liquidation_price: Option<f64>,
    pub contract_size: Option<f64>,
    pub payout_hint: Option<f64>,
    pub reserve_cost: Option<f64>,
    #[serde(flatten)]
    pub validation: TradeValidation,
}
pub fn preview(
    w: &GenesisWorld,
    ticker: &str,
    side: &str,
    quantity: f64,
    leverage: u32,
) -> TradePreview {
    let leverage = leverage.max(1);
    let quantity = if quantity.is_finite() {
        quantity.max(0.0)
    } else {
        0.0
    };
    let q = quote(w, ticker);
    let price = q.as_ref().map_or(0.0, |q| q.price);
    let region = q.as_ref().map_or("GD", |q| q.region.as_str());
    let notional = quantity * price;
    let margin = notional / leverage as f64;
    let spot = side == "BUY" || side == "SELL";
    let mut size = None;
    let mut payout = None;
    if let Some(r) = w.derivatives.iter().find(|r| r.ticker == ticker) {
        if cds(&r.asset.instrument_type) {
            let contract = r.asset.terms.notional.unwrap_or(0.0)
                / r.asset.terms.contract_scale.unwrap_or(10_000.0);
            size = Some(contract);
            payout = Some(quantity * contract * (1.0 - r.asset.terms.recovery_rate.unwrap_or(0.4)));
        }
    }
    let liquidation = if side == "LONG" {
        Some(price * (1.0 - 1.0 / leverage as f64))
    } else if side == "SHORT" {
        Some(price * (1.0 + 1.0 / leverage as f64))
    } else {
        None
    };
    TradePreview {
        ticker: ticker.into(),
        side: side.into(),
        region: region.into(),
        price,
        quantity,
        notional,
        margin,
        leverage,
        liquidation_price: liquidation,
        contract_size: size,
        payout_hint: payout,
        reserve_cost: Some(convert(
            w,
            if spot { notional } else { margin },
            region,
            "GD",
        )),
        validation: validate(
            w,
            ticker,
            if spot { "SPOT" } else { "FUTURE" },
            side,
            if spot { quantity } else { margin },
            leverage,
        ),
    }
}
pub(crate) fn credit(w: &mut GenesisWorld, currency: &str, amount: f64) {
    *w.finance
        .opening
        .player
        .forex_depot
        .entry(currency.into())
        .or_default() += amount;
}
fn debit(w: &mut GenesisWorld, currency: &str, amount: f64) {
    *w.finance
        .opening
        .player
        .forex_depot
        .entry(currency.into())
        .or_default() -= amount;
}
fn fund(w: &mut GenesisWorld, amount: f64, currency: &str) -> Result<(), String> {
    if balance(w, currency) >= amount {
        debit(w, currency, amount);
        return Ok(());
    }
    let gd = convert(w, amount, currency, "GD");
    if balance(w, "GD") >= gd {
        debit(w, "GD", gd);
        return Ok(());
    }
    Err(format!("Insufficient {currency} balance and GD reserve."))
}
pub(crate) fn realized(w: &mut GenesisWorld, amount: f64, currency: &str) {
    let value = convert(w, amount, currency, "GD");
    let date = date_time(today(w));
    let h = &mut w.finance.opening.player.realisierte_guv_historie;
    crate::history_buffer::push(h,(date,value),2000);
}
pub fn spot(w: &mut GenesisWorld, ticker: &str, quantity: f64, side: &str) -> Result<(), String> {
    if !quantity.is_finite() || quantity <= 0.0 {
        return Err("Quantity must be positive.".into());
    }
    let q = accounting_quote(w, ticker).ok_or("Unknown or non-tradable asset.")?;
    crate::world_clock::require_open(w,&q.asset_type,ticker)?;
    if w.finance.market.indices.iter().any(|r| r.ticker == ticker) {
        return Err("Indices are not directly tradable.".into());
    }
    if w.derivatives
        .iter()
        .any(|r| r.ticker == ticker && !spot_derivative(&r.asset.instrument_type))
    {
        return Err("This derivative trades through futures only.".into());
    }
    let notional = quantity * q.price;
    if !notional.is_finite() {
        return Err("Quantity is too large.".into());
    }
    if side == "BUY" {
        if let Some(derivative) = w.derivatives.iter().find(|r| r.ticker == ticker) {
            let terms = &derivative.asset.terms;
            if derivative.asset.instrument_type == "Corporate Credit Default Swap"
                && terms.underlying.as_ref().is_some_and(|ticker| w.daily.retired_companies.contains(ticker))
            {
                return Err("This credit protection contract has already triggered.".into());
            }
            if w.finance.opening.player.depot.get(ticker).is_some_and(|p| {
                p.contract.expires_at != terms.expires_at || p.contract.sovereign_episode != terms.sovereign_episode
            }) {
                return Err("Close the previous contract before buying the new series.".into());
            }
        }
        if q.asset_type=="Stock" && w.finance.opening.mergers.is_some(){if let Some(c)=w.finance.market.companies.iter().find(|r|r.ticker==ticker){
            let held=w.finance.opening.player.depot.get(ticker).map_or(0.,|p|p.stueck);if held+quantity>c.asset.aktien_anzahl{return Err("Kauf übersteigt die ausgegebene Aktienzahl.".into());}
        }}
        fund(w, notional, &q.region)?;
        let contract = w
            .derivatives
            .iter()
            .find(|r| r.ticker == ticker)
            .filter(|r| spot_derivative(&r.asset.instrument_type))
            .map(|r| {
                let t = &r.asset.terms;
                SpotContract {
                    instrument_type: Some(r.asset.instrument_type.clone()),
                    underlying: t.underlying.clone(),
                    underlying_type: t.underlying_type.clone(),
                    option_type: t.option_type.clone(),
                    strike_price: t.strike_price,
                    strike_moneyness: t.strike_moneyness,
                    tenor_months: t.tenor_months,
                    issue_date: t.issue_date.clone(),
                    expires_at: t.expires_at.clone(),
                    notional: t.notional,
                    contract_scale: t.contract_scale,
                    recovery_rate: t.recovery_rate,
                    sovereign_episode:t.sovereign_episode,
                }
            });
        let book = &mut w.finance.opening.player.depot;
        if book.get(ticker).is_none() {
            book.insert(ticker.into(), SpotPosition::default());
        }
        let p = book.get_mut(ticker).unwrap();
        let next = p.stueck + quantity;
        p.kaufkurs = (p.stueck * p.kaufkurs + notional) / next;
        p.stueck = next;
        if let Some(contract) = contract {
            p.contract = contract;
        }
        return Ok(());
    }
    if side == "SELL" {
        let p = w
            .finance
            .opening
            .player
            .depot
            .get(ticker)
            .filter(|p| p.stueck >= quantity)
            .ok_or("Not enough inventory.")?;
        let pnl = quantity * (q.price - p.kaufkurs);
        let remaining = p.stueck - quantity;
        if remaining <= 0.0 {
            w.finance.opening.player.depot.remove(ticker);
        } else {
            w.finance
                .opening
                .player
                .depot
                .get_mut(ticker)
                .unwrap()
                .stueck = remaining;
        }
        credit(w, &q.region, notional);
        realized(w, pnl, &q.region);
        return Ok(());
    }
    Err("Unsupported spot side.".into())
}
pub fn open_future(
    w: &mut GenesisWorld,
    ticker: &str,
    direction: &str,
    leverage: u32,
    margin: f64,
) -> Result<(), String> {
    if !margin.is_finite() || margin <= 0.0 {
        return Err("Margin must be positive.".into());
    }
    if !(1..=5).contains(&leverage) {
        return Err("Leverage must be between 1x and 5x.".into());
    }
    let q = accounting_quote(w, ticker).ok_or("Unknown or non-tradable asset.")?;
    crate::world_clock::require_open(w,&q.asset_type,ticker)?;
    if w.finance.market.indices.iter().any(|r| r.ticker == ticker) {
        return Err("Indices are not directly tradable.".into());
    }
    let side = direction.to_uppercase();
    if side != "LONG" && side != "SHORT" {
        return Err("Future direction must be LONG or SHORT.".into());
    }
    if q.price <= 0.0 || !q.price.is_finite() {
        return Err("Unknown or non-tradable asset.".into());
    }
    let size = margin * leverage as f64 / q.price;
    if !size.is_finite() {
        return Err("Margin is too large.".into());
    }
    let derivative = w
        .derivatives
        .iter()
        .find(|r| r.ticker == ticker)
        .filter(|r| dated_future(&r.asset.instrument_type));
    let kind = derivative.map(|r| r.asset.instrument_type.clone());
    let tenor = derivative.map(|r| r.asset.terms.tenor_months);
    let expiry = derivative.map(|r| {
        today(w) + Duration::days(r.asset.terms.tenor_months.unwrap_or(1).max(1) as i64 * 30)
    });
    let key = expiry.map_or_else(
        || format!("{ticker}_{side}"),
        |date| format!("{ticker}_{side}_{}", date.format("%Y%m%d")),
    );
    fund(w, margin, &q.region)?;
    let book = &mut w.finance.opening.player.perpetuals;
    if let Some(p) = book.get_mut(&key) {
        let next = p.groesse + size;
        p.einstiegskurs = (p.groesse * p.einstiegskurs + size * q.price) / next;
        p.groesse = next;
        p.margin += margin;
        p.hebel = leverage;
    } else {
        book.insert(
            key,
            FuturePosition {
                ticker: ticker.into(),
                typ: side,
                hebel: leverage,
                margin,
                groesse: size,
                einstiegskurs: q.price,
                land: q.region,
                position_type: expiry.map(|_| "DATED_FUTURE".into()),
                instrument_type: kind,
                tenor_months: tenor,
                expires_at: expiry.map(|d| d.to_string()),
            },
        );
    }
    Ok(())
}
#[derive(Debug, Serialize)]
pub struct FutureSettlement {
    pub ticker: String,
    pub pnl: f64,
    pub payout: f64,
    pub region: String,
}
pub fn close_future(w: &mut GenesisWorld, id: &str) -> Result<FutureSettlement, String> {
    if let Some(p)=w.finance.opening.player.perpetuals.get(id){if let Some(q)=quote(w,&p.ticker){crate::world_clock::require_open(w,&q.asset_type,&p.ticker)?;}}
    close_at(w, id, None)
}
pub(crate) fn close_at(
    w: &mut GenesisWorld,
    id: &str,
    price: Option<f64>,
) -> Result<FutureSettlement, String> {
    let p = w
        .finance
        .opening
        .player
        .perpetuals
        .get(id)
        .ok_or("Future position not found.")?
        .clone();
    let price = price
        .or_else(|| accounting_quote(w, &p.ticker).map(|q| q.price))
        .ok_or("Underlying price not found.")?;
    let pnl = if p.typ == "LONG" {
        (price - p.einstiegskurs) * p.groesse
    } else {
        (p.einstiegskurs - price) * p.groesse
    };
    let payout = (p.margin + pnl).max(0.0);
    credit(w, &p.land, payout);
    realized(w, pnl, &p.land);
    w.finance.opening.player.perpetuals.remove(id);
    Ok(FutureSettlement {
        ticker: p.ticker,
        pnl,
        payout,
        region: p.land,
    })
}
pub fn exchange(
    w: &mut GenesisWorld,
    source: &str,
    target: &str,
    amount: f64,
) -> Result<f64, String> {
    if w.daily.clock.is_some()&&!crate::world_clock::global_open(crate::world_clock::now(w)){return Err("Der Devisenmarkt ist geschlossen.".into());}
    if !amount.is_finite() || amount <= 0.0 {
        return Err("Amount must be positive.".into());
    }
    if source == target {
        return Err("Source and target currency must differ.".into());
    }
    if balance(w, source) < amount {
        return Err("Insufficient source currency balance.".into());
    }
    let received = convert(w, amount, source, target);
    debit(w, source, amount);
    credit(w, target, received);
    Ok(received)
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum InvestorOrder {
    Spot {
        ticker: String,
        quantity: f64,
        side: String,
    },
    FutureOpen {
        ticker: String,
        direction: String,
        leverage: u32,
        margin: f64,
    },
    FutureClose {
        position_id: String,
    },
    CurrencyExchange {
        source: String,
        target: String,
        amount: f64,
    },
    BondSubscribe { issuer_type: String, issuer: String, years: u32, nominal: f64 },
    LoanBorrow { country: String, amount: f64 },
    LoanRepay { country: String, amount: f64 },
}
pub fn execute(w: &mut GenesisWorld, order: InvestorOrder) -> Result<(), String> {
    match order {
        InvestorOrder::BondSubscribe { issuer_type, issuer, years, nominal } => crate::investor_financing::subscribe(w, &issuer_type, &issuer, years, nominal),
        InvestorOrder::LoanBorrow { country, amount } => crate::investor_financing::loan(w, &country, amount, false),
        InvestorOrder::LoanRepay { country, amount } => crate::investor_financing::loan(w, &country, amount, true),
        InvestorOrder::Spot {
            ticker,
            quantity,
            side,
        } => spot(w, &ticker, quantity, &side),
        InvestorOrder::FutureOpen {
            ticker,
            direction,
            leverage,
            margin,
        } => open_future(w, &ticker, &direction, leverage, margin),
        InvestorOrder::FutureClose { position_id } => close_future(w, &position_id).map(|_| ()),
        InvestorOrder::CurrencyExchange {
            source,
            target,
            amount,
        } => {
            if !exchange_currency_known(w, &source) || !exchange_currency_known(w, &target) {
                return Err("Unknown currency.".into());
            }
            exchange(w, &source, &target, amount).map(|_| ())
        }
    }
}

pub fn exchange_currency_known(w: &GenesisWorld, currency: &str) -> bool {
    currency == "GD"
        || w.finance.opening.waehrungen_staerke.contains_key(currency)
        || w.finance.opening.player.forex_depot.contains_key(currency)
}
pub fn exchange_preview(
    w: &GenesisWorld,
    source: &str,
    target: &str,
    amount: f64,
) -> Result<f64, String> {
    if !amount.is_finite() || amount <= 0.0 {
        return Err("Amount must be positive.".into());
    }
    if w.daily.clock.is_some()&&!crate::world_clock::global_open(crate::world_clock::now(w)){return Err("Der Devisenmarkt ist geschlossen.".into());}
    if !exchange_currency_known(w, source) || !exchange_currency_known(w, target) {
        return Err("Unknown currency.".into());
    }
    Ok(convert(w, amount, source, target))
}
