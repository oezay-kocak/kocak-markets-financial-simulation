//! V1 trading.py/tab_anleihen.py financing, with approved full-country mapping.
use crate::{investor_types::OwnedBond, world_start::GenesisWorld};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Offer {
    pub issuer_type: String,
    pub issuer: String,
    pub name: String,
    pub country: String,
    pub coupons: [f64; 3],
}
#[derive(Serialize)]
pub struct LoanView {
    pub country: String,
    pub available: f64,
    pub debt: f64,
    pub rate: f64,
}
#[derive(Serialize)]
pub struct FinancingView {
    pub rows: Vec<Offer>,
    pub total: usize,
    pub loans: Vec<LoanView>,
}

fn offer(w: &GenesisWorld, kind: &str, issuer: &str) -> Result<Offer, String> {
    let (country, name, rating) = match kind {
        "Government" => (issuer, format!("Zentralregierung {issuer}"), None),
        "Corporate" => {
            let company = w
                .finance
                .market
                .companies
                .iter()
                .find(|c| c.ticker == issuer)
                .ok_or("Unbekanntes Unternehmen.")?;
            (
                company.asset.land.as_str(),
                company.asset.name.clone(),
                Some(company.asset.rating.as_str()),
            )
        }
        _ => return Err("Unbekannter Emittententyp.".into()),
    };
    let macro_data = w
        .finance
        .opening
        .countries
        .iter()
        .find(|c| c.country == country)
        .ok_or("Unbekanntes Land.")?;
    let base = macro_data.values.zins;
    let offsets = if let Some(rating) = rating {
        let rank = crate::opening_catalog::catalog()
            .ratings
            .iter()
            .position(|r| r.name == rating)
            .unwrap_or(4) as f64;
        [
            0.010 + rank * 0.01,
            0.015 + rank * 0.01,
            0.025 + rank * 0.01,
        ]
    } else {
        [0.0, 0.004, 0.009]
    };
    // The original purchase reads the displayed two-decimal percentage back.
    let mut coupons = [0.0; 3];
    for (i, offset) in offsets.into_iter().enumerate() {
        let rate = base + offset;
        if !rate.is_finite() {
            return Err("Ungültiger Zeichnungszins.".into());
        }
        coupons[i] = format!("{:.2}", rate * 100.0)
            .parse::<f64>()
            .map_err(|e| e.to_string())?
            / 100.0;
    }
    Ok(Offer {
        issuer_type: kind.into(),
        issuer: issuer.into(),
        name,
        country: country.into(),
        coupons,
    })
}
pub fn view(
    w: &GenesisWorld,
    kind: &str,
    region: &str,
    search: &str,
    offset: usize,
) -> Result<FinancingView, String> {
    if !matches!(kind, "Government" | "Corporate") {
        return Err("Unbekannter Emittententyp.".into());
    }
    let search = search.trim().to_lowercase();
    let mut rows = Vec::new();
    let mut total = 0;
    // Count/filter through borrowed identities. Only the requested page needs
    // quotes: never perform a full-book issuer search for every candidate.
    let mut select = |issuer:&str, name:&str, country:&str| -> Result<(),String> {
        if (!region.is_empty() && country != region)
            || (!search.is_empty() && !format!("{issuer} {name} {}",crate::finance_view::label(country)).to_lowercase().contains(&search)) { return Ok(()); }
        if total >= offset && rows.len() < 100 { rows.push(offer(w,kind,issuer)?); }
        total += 1; Ok(())
    };
    if kind == "Government" {
        for c in &w.finance.opening.countries { select(&c.country,&format!("Zentralregierung {}",c.country),&c.country)?; }
    } else {
        for c in &w.finance.market.companies { select(&c.ticker,&c.asset.name,&c.asset.land)?; }
    }
    let p = &w.finance.opening.player;
    let loans = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| LoanView {
            country: c.country.clone(),
            available: p.forex_depot.get(&c.country).copied().unwrap_or(0.0),
            debt: p.kredite.get(&c.country).copied().unwrap_or(0.0),
            rate: c.values.zins + 0.06,
        })
        .collect();
    Ok(FinancingView { rows, total, loans })
}
fn positive(n: f64) -> Result<(), String> {
    if n.is_finite() && n > 0.0 {
        Ok(())
    } else {
        Err("Der Betrag muss endlich und positiv sein.".into())
    }
}
pub fn loan(w: &mut GenesisWorld, country: &str, amount: f64, repay: bool) -> Result<(), String> {
    positive(amount)?;
    let Some(lender) = w
        .finance
        .opening
        .countries
        .iter()
        .find(|c| c.country == country)
    else {
        return Err("Unknown country.".into());
    };
    if !repay {
        use crate::investor_market::{accounting_quote, bond_value, convert};
        let p = &w.finance.opening.player;
        let cash = p.bargeld + p.forex_depot.iter()
            .map(|(currency, balance)| convert(w, *balance, currency, "GD")).sum::<f64>();
        let securities = p.depot.iter().filter_map(|(ticker, position)| {
            let q = accounting_quote(w, ticker)?;
            matches!(q.asset_type.as_str(), "Stock" | "Fund" | "Bond")
                .then(|| convert(w, position.stueck.max(0.0) * q.price, &q.region, "GD"))
        }).sum::<f64>() + p.anleihen.iter()
            .map(|bond| convert(w, bond_value(w, bond), &bond.land, "GD")).sum::<f64>();
        let outstanding = p.kredite.iter()
            .map(|(currency, principal)| convert(w, *principal, currency, "GD")).sum::<f64>();
        let climate = lender.values.activity.as_ref().and_then(|a| a.banking.as_ref())
            .map_or(1.0, |banking| banking.climate.clamp(0.0, 1.0));
        let collateral_equity = (cash + 0.70 * securities - outstanding).max(0.0);
        let limit = 0.50 * climate * collateral_equity;
        let requested = outstanding + convert(w, amount, country, "GD");
        if !requested.is_finite() || !limit.is_finite() || requested > limit {
            return Err("Loan exceeds the credit limit for your eligible collateral.".into());
        }
    }
    let p = &mut w.finance.opening.player;
    let debt = p.kredite.get(country).copied().unwrap_or(0.0);
    let cash = p.forex_depot.get(country).copied().unwrap_or(0.0);
    let (debt, cash) = if repay {
        if debt < amount {
            return Err("Der Betrag übersteigt die offenen Schulden.".into());
        }
        if cash < amount {
            return Err("Unzureichendes Guthaben in Lokalwährung.".into());
        }
        (debt - amount, cash - amount)
    } else {
        (debt + amount, cash + amount)
    };
    if !debt.is_finite() || !cash.is_finite() {
        return Err("Der Betrag überschreitet den unterstützten Zahlenbereich.".into());
    }
    p.kredite.insert(country.into(), debt);
    p.forex_depot.insert(country.into(), cash);
    Ok(())
}
pub fn subscribe(
    w: &mut GenesisWorld,
    kind: &str,
    issuer: &str,
    years: u32,
    nominal: f64,
) -> Result<(), String> {
    positive(nominal)?;
    let term = match years {
        3 => 0,
        5 => 1,
        10 => 2,
        _ => return Err("Laufzeit muss 3, 5 oder 10 Jahre sein.".into()),
    };
    let o = offer(w, kind, issuer)?;
    if w.daily.clock.is_some()&&!crate::world_clock::national_open(crate::world_clock::now(w),&o.country){return Err("Der Anleihemarkt ist geschlossen.".into());}
    let p = &w.finance.opening.player;
    let cash = p.forex_depot.get(&o.country).copied().unwrap_or(0.0);
    if cash < nominal {
        return Err("Unzureichendes Guthaben in Lokalwährung.".into());
    }
    let bond = OwnedBond {
        nominal,
        zins: o.coupons[term],
        resttage: i64::from(years) * 365,
        zinstage_zaehler: 0,
        land: o.country.clone(),
        typ: if kind == "Government" {
            "STAAT"
        } else {
            "UNTERNEHMEN"
        }
        .into(),
        ticker: if kind == "Corporate" {
            Some(issuer.into())
        } else {
            None
        },
        startkurs: if kind == "Corporate" {
            Some(
                w.finance
                    .market
                    .companies
                    .iter()
                    .find(|c| c.ticker == issuer)
                    .unwrap()
                    .asset
                    .kurs,
            )
        } else {
            None
        },
        symbol: None,
        market_price: None,
        price: None,
        laufzeit_tage: None,
        initial_resttage: None,
        rating: None,
        defaulted: None,
        metadata: Default::default(),
    };
    let mut bond=bond;
    if kind=="Government"{let episode=w.finance.opening.countries.iter().find(|c|c.country==o.country).map_or(0,|c|crate::sovereign::episode(&c.values));bond.metadata.insert("sovereign_episode".into(),serde_json::json!(episode));}
    let p = &mut w.finance.opening.player;
    p.forex_depot.insert(o.country, cash - nominal);
    p.anleihen.push(bond);
    Ok(())
}
