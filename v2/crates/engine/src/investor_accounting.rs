//! V1 player commit: frozen marks, original payouts, liquidation and bond clocks.
use crate::{
    daily::{date_label, date_time, today},
    investor_market::accounting_quote,
    investor_trading::{close_at, credit, realized},
    investor_types::{OwnedBond, PlayerEvent, cds},
    python_random::PythonRandom,
    world_start::GenesisWorld,
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

fn seeded(token: &[u8]) -> PythonRandom {
    let digest = Sha256::digest(token);
    let mut words: Vec<_> = digest
        .chunks_exact(4)
        .rev()
        .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
        .collect();
    while words.len() > 1 && words.last() == Some(&0) {
        words.pop();
    }
    PythonRandom::from_words(&words)
}
pub fn player_uniform(w: &mut GenesisWorld, low: f64, high: f64) -> f64 {
    let rng = w.daily.player_rng.get_or_insert_with(|| {
        seeded(format!("kojakstreet/player/v1/{}", w.config.seed).as_bytes())
    });
    rng.uniform(low, high)
}
pub fn player_news(w: &mut GenesisWorld, text: String, category: &str) {
    if text.contains("Gewinn") || text.contains("Verlust") {
        return;
    }
    let date = date_label(today(w));
    w.daily.player_news.insert(0, json!([date, text, category]));
    w.daily.player_news.truncate(50);
}
pub fn apply_events(w: &mut GenesisWorld) {
    let events = std::mem::take(&mut w.daily.player_events);
    for event in events {
        match event {
            PlayerEvent::Dividend {
                ticker,
                price,
                rate,
                currency,
            } => {
                if let Some(position) = w.finance.opening.player.depot.get(&ticker) {
                    let payout = position.stueck * price * rate;
                    credit(w, &currency, payout);
                }
            }
            PlayerEvent::CryptoFee {
                ticker,
                amount,
                currency,
            } => {
                if let Some(position) = w.finance.opening.player.depot.get(&ticker) {
                    let quantity = position.stueck;
                    let payout = amount * quantity * player_uniform(w, 0.01, 0.03);
                    credit(w, &currency, payout);
                }
            }
            PlayerEvent::Delist { ticker, corporate } => {
                w.finance.opening.player.depot.remove(&ticker);
                w.finance
                    .opening
                    .player
                    .perpetuals
                    .0
                    .retain(|(_, p)| p.ticker != ticker);
                if corporate {
                    for bond in &mut w.finance.opening.player.anleihen {
                        if bond.ticker.as_deref() == Some(&ticker) {
                            bond.rating = Some("D".into());
                            bond.defaulted = Some(true);
                        }
                    }
                }
            }
        }
    }
}
pub fn credit_interest(w: &mut GenesisWorld, rates: &BTreeMap<String, f64>) {
    let loans: Vec<_> = w
        .finance
        .opening
        .player
        .kredite
        .iter()
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    for (currency, debt) in loans {
        if debt > 0.0 {
            let interest = debt * (rates.get(&currency).copied().unwrap_or(0.05) + 0.06) / 365.0;
            credit(w, &currency, -interest);
        }
    }
}
fn expired(expiry: Option<&str>, date: NaiveDate) -> bool {
    expiry
        .and_then(|s| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok())
        .is_some_and(|due| date >= due)
}
pub fn spot_settlements(w: &mut GenesisWorld) {
    let date = today(w);
    let positions = w.finance.opening.player.depot.0.clone();
    for (ticker, p) in positions {
        let t = &p.contract;
        let kind = t.instrument_type.as_deref().unwrap_or("");
        if kind == "Option" {
            if !expired(t.expires_at.as_deref(), date) {
                continue;
            }
            let underlying = t.underlying.as_deref().unwrap_or("");
            let spot = if t.underlying_type.as_deref() == Some("Index") {
                w.finance
                    .market
                    .indices
                    .iter()
                    .find(|r| r.ticker == underlying)
                    .map_or(0.0, |r| r.asset.kurs)
            } else if t.underlying_type.as_deref() == Some("Commodity") {
                w.finance
                    .opening
                    .commodities
                    .iter()
                    .find(|r| r.ticker == underlying)
                    .map_or(0.0, |r| r.asset.kurs)
            } else {
                0.0
            };
            let strike = t.strike_price.unwrap_or(0.0);
            let intrinsic = if t.option_type.as_deref().unwrap_or("CALL") == "CALL" {
                (spot - strike).max(0.0)
            } else {
                (strike - spot).max(0.0)
            };
            let payout = p.stueck * intrinsic;
            let region = accounting_quote(w, &ticker).map_or_else(
                || w.finance.opening.player.anzeige_waehrung.clone(),
                |q| q.region,
            );
            let pnl = payout - p.stueck * p.kaufkurs;
            if payout > 0.0 {
                credit(w, &region, payout);
            }
            realized(w, pnl, &region);
            w.finance.opening.player.depot.remove(&ticker);
            player_news(
                w,
                format!(
                    " OPTION SETTLEMENT: {ticker} expired with payout {} {region}.",
                    money(payout)
                ),
                if pnl >= 0.0 { "GRUEN" } else { "ROT" },
            );
        } else if cds(kind) {
            let underlying = t.underlying.as_deref().unwrap_or("");
            let corporate = t.underlying_type.as_deref().unwrap_or("Sovereign") == "Corporate";
            let triggered = if corporate {
                w.daily.retired_companies.contains(underlying)
            } else {
                w.finance
                    .opening
                    .countries
                    .iter()
                    .find(|c| c.country == underlying)
                    .is_some_and(|c| {
                        crate::sovereign::cds_trigger(&c.values, t)
                            .unwrap_or(c.values.sovereign_default == Some(true))
                    })
            };
            if !triggered && !expired(t.expires_at.as_deref(), date) {
                continue;
            }
            let notional = t.notional.unwrap_or(10_000_000.0) / t.contract_scale.unwrap_or(10_000.0);
            let payout = if triggered {
                p.stueck * notional * (1.0 - t.recovery_rate.unwrap_or(0.4))
            } else {
                0.0
            };
            let region =
                accounting_quote(w, &ticker).map_or_else(|| underlying.into(), |q| q.region);
            let pnl = payout - p.stueck * p.kaufkurs;
            if payout > 0.0 {
                credit(w, &region, payout);
            }
            realized(w, pnl, &region);
            w.finance.opening.player.depot.remove(&ticker);
            let label = if triggered { "triggered" } else { "expired" };
            player_news(
                w,
                format!(
                    " CDS SETTLEMENT: {ticker} {label} with payout {} {region}.",
                    money(payout)
                ),
                if pnl >= 0.0 { "GRUEN" } else { "ROT" },
            );
        }
    }
}
pub fn future_settlements(w: &mut GenesisWorld, marks: &BTreeMap<String, f64>) {
    let date = today(w);
    let positions = w.finance.opening.player.perpetuals.0.clone();
    for (id, p) in positions {
        if !expired(p.expires_at.as_deref(), date) {
            continue;
        }
        let mark = marks.get(&p.ticker).copied();
        if let Ok(result) = close_at(w, &id, mark) {
            player_news(
                w,
                format!(
                    " FUTURE SETTLEMENT: {} on {} expired with PnL {} {}.",
                    p.typ,
                    result.ticker,
                    money(result.pnl),
                    result.region
                ),
                if result.pnl >= 0.0 { "GRUEN" } else { "ROT" },
            );
        }
    }
}
pub fn liquidations(w: &mut GenesisWorld) {
    let positions = w.finance.opening.player.perpetuals.0.clone();
    for (id, p) in positions {
        let Some(q) = accounting_quote(w, &p.ticker) else {
            continue;
        };
        let liquidated = if p.typ == "LONG" {
            p.margin + (q.price - p.einstiegskurs) * p.groesse <= 0.0
        } else if p.typ == "SHORT" {
            p.margin + (p.einstiegskurs - q.price) * p.groesse <= 0.0
        } else {
            false
        };
        if liquidated {
            player_news(
                w,
                format!(
                    " LIQUIDATION: {}x {} on {} closed.",
                    p.hebel, p.typ, p.ticker
                ),
                "ROT",
            );
            w.finance.opening.player.perpetuals.remove(&id);
        }
    }
}
fn ascii_json(value: &str) -> String {
    let value = serde_json::to_string(value).unwrap();
    let mut out = String::new();
    for ch in value.chars() {
        if (ch as u32) >= 127 {
            let mut words = [0; 2];
            for word in ch.encode_utf16(&mut words) {
                out.push_str(&format!("\\u{word:04x}"));
            }
        } else {
            out.push(ch);
        }
    }
    out
}
pub fn bond_credit_uniform(w: &GenesisWorld, b: &OwnedBond) -> f64 {
    let term = b
        .laufzeit_tage
        .as_ref()
        .or(b.initial_resttage.as_ref())
        .cloned()
        .unwrap_or(json!(365));
    let token = format!(
        "{{\"currency\": {}, \"date\": {}, \"domain\": \"kojakstreet/bond-credit/v1\", \"issuer\": {}, \"seed\": {}, \"symbol\": {}, \"term\": {}}}",
        ascii_json(&b.land),
        ascii_json(&date_time(today(w))),
        ascii_json(b.ticker.as_deref().unwrap_or("")),
        w.config.seed,
        ascii_json(b.symbol.as_deref().unwrap_or("")),
        term
    );
    seeded(token.as_bytes()).random()
}
pub fn bond_default_probability(rating: &str, b: &OwnedBond) -> f64 {
    let original = b
        .laufzeit_tage
        .as_ref()
        .or(b.initial_resttage.as_ref())
        .and_then(Value::as_f64)
        .unwrap_or(b.resttage as f64)
        .max(1.0);
    let elapsed = (original - (b.resttage as f64).max(0.0)).max(1.0);
    let horizon = (elapsed / 365.0).max(1.0 / 12.0);
    (crate::ratings::default_probability(Some(rating)) * horizon).min(0.95)
}
pub fn bonds(w: &mut GenesisWorld) {
    let mut remaining = vec![];
    for mut b in std::mem::take(&mut w.finance.opening.player.anleihen) {
        let ticker = b.ticker.as_deref().unwrap_or("");
        let symbol = w
            .finance
            .opening
            .currencies
            .iter()
            .find(|c| c.key == b.land)
            .map_or_else(|| b.land.clone(), |c| c.symbol.clone());
        if b.typ != "STAAT"
            && (b.defaulted == Some(true) || w.daily.retired_companies.contains(ticker))
        {
            let recovery = b.nominal * crate::ratings::RECOVERY_RATE;
            credit(w, &b.land, recovery);
            player_news(
                w,
                format!(
                    " CORPORATE BOND DEFAULT: {ticker} paid recovery of {recovery:.2} {symbol}."
                ),
                "ROT",
            );
            continue;
        }
        b.resttage -= 1;
        b.zinstage_zaehler += 1;
        if b.zinstage_zaehler >= 180 && b.resttage > 0 {
            b.zinstage_zaehler = 0;
            let coupon = b.nominal * (b.zins / 2.0);
            credit(w, &b.land, coupon);
            realized(w, coupon, &b.land);
            let label = if b.typ == "STAAT" {
                format!("government bond ({})", b.land)
            } else {
                format!("corporate bond [{ticker}]")
            };
            player_news(
                w,
                format!(
                    " COUPON PAYMENT: Semiannual interest of {coupon:.2} {symbol} received for {label}."
                ),
                "GRUEN",
            );
        }
        if b.resttage <= 0 {
            let coupon = b.nominal * (b.zins * (b.zinstage_zaehler as f64 / 365.0));
            credit(w, &b.land, coupon);
            realized(w, coupon, &b.land);
            if b.typ == "STAAT" {
                credit(w, &b.land, b.nominal);
                player_news(
                    w,
                    format!(
                        " GOVERNMENT BOND: ({}) with {:.2} {symbol} principal matured and was repaid at 100%.",
                        b.land, b.nominal
                    ),
                    "ZENTRALBANK",
                );
            } else {
                let rating = w
                    .finance
                    .market
                    .companies
                    .iter()
                    .find(|r| r.ticker == ticker)
                    .map_or("D".into(), |r| r.asset.rating.clone());
                let probability = bond_default_probability(&rating, &b);
                if bond_credit_uniform(w, &b) < probability {
                    player_news(
                        w,
                        format!(
                            " RATING DEFAULT: Corporate bond {ticker} (Rating: {rating}) has defaulted!\nThe principal amount of {:.2} {symbol} was lost completely.",
                            b.nominal
                        ),
                        "ROT",
                    );
                } else {
                    credit(w, &b.land, b.nominal);
                    player_news(
                        w,
                        format!(
                            " CORPORATE BOND: {ticker} matured successfully (Rating: {rating}).\nThe principal amount of {:.2} {symbol} was repaid at 100%.",
                            b.nominal
                        ),
                        "GRUEN",
                    );
                }
            }
        } else {
            remaining.push(b);
        }
    }
    w.finance.opening.player.anleihen = remaining;
}
pub fn money(value: f64) -> String {
    let raw = format!("{value:.2}");
    let (whole, fraction) = raw.split_once('.').unwrap();
    let negative = whole.starts_with('-');
    let digits = whole.trim_start_matches('-');
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{out}.{fraction}")
}
