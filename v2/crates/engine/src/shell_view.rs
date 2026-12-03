//! V1's read-only application bar: cash and authoritative seven-day tape.
use crate::{daily_types::PricePoint, world_start::GenesisWorld};
use serde::Serialize;
#[derive(Debug, Clone, Serialize)]
pub struct TapeItem {
    pub ticker: String,
    pub asset_type: String,
    pub price: f64,
    pub change: f64,
    pub ranked: bool,
}
#[derive(Debug, Serialize)]
pub struct ShellView {
    pub date: String,
    pub cash_gd: f64,
    pub tape: Vec<TapeItem>,
}
pub fn weekly_change(price: f64, daily: f64, history: &[PricePoint]) -> f64 {
    if history.len() < 7 {
        return daily;
    }
    let previous = history[history.len() - 7].close();
    if previous == 0.0 {
        0.0
    } else {
        (price / previous - 1.0) * 100.0
    }
}
pub fn view(w: &GenesisWorld, displayed: &[(String, String)]) -> Result<ShellView, String> {
    if displayed.len() > 2048 {
        return Err("Zu viele angezeigte Ticker.".into());
    }
    let f = &w.finance;
    let mut tape = vec![];
    let mut all = vec![];
    macro_rules! group {
        ($rows:expr,$kind:expr,$limit:expr) => {{
            let mut rows: Vec<TapeItem> = $rows
                .iter()
                .map(|r| TapeItem {
                    ticker: r.ticker.clone(),
                    asset_type: $kind.into(),
                    price: r.asset.kurs,
                    change: weekly_change(r.asset.kurs, r.asset.aenderung, &r.asset.historie),
                    ranked: true,
                })
                .collect();
            rows.sort_by(|a, b| {
                b.change
                    .partial_cmp(&a.change)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            tape.extend(rows.iter().take($limit).cloned());
            all.extend(rows);
        }};
    }
    group!(f.opening.commodities, "Commodity", 2);
    group!(f.market.cryptos, "Crypto", 2);
    group!(f.market.companies, "Stock", 4);
    group!(f.market.indices, "Index", 1000);
    let ranked: std::collections::HashSet<_> = tape
        .iter()
        .map(|r| (r.asset_type.clone(), r.ticker.clone()))
        .collect();
    let requested: std::collections::HashSet<_> = displayed.iter().cloned().collect();
    for mut item in all {
        let id = (item.asset_type.clone(), item.ticker.clone());
        if requested.contains(&id) && !ranked.contains(&id) {
            item.ranked = false;
            tape.push(item);
        }
    }
    let p = &f.opening.player;
    let mut cash = p.forex_depot.get("GD").copied().unwrap_or(0.0) + p.bargeld;
    for (region, amount) in &p.forex_depot {
        if region!="GD" {cash += amount * crate::investor_market::currency_rate(&f.opening.waehrungen_staerke,region,"GD");}
    }
    Ok(ShellView {
        date: f.opening.datum[..10].into(),
        cash_gd: cash,
        tape,
    })
}
