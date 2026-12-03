//! Original rotating quotes, issuance, refinancing and bounded active/archive books.
use crate::{
    bond_opening::{self, Bond},
    daily::date_time,
    world_start::GenesisWorld,
};
use chrono::{Datelike, Duration, NaiveDate};
use serde_json::json;
fn date(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d").unwrap()
}
fn corporate(
    w: &mut GenesisWorld,
    index: usize,
    term: u32,
    issue: NaiveDate,
    today: NaiveDate,
    reason: &str,
) {
    let a = &w.finance.market.companies[index];
    let symbol = format!(
        "CORP-{}-{}-{}-{term}Y",
        a.ticker,
        issue.format("%Y%m%d"),
        reason.to_uppercase().chars().take(4).collect::<String>()
    );
    if w.finance.bonds.bonds.iter().any(|b| b.symbol == symbol) {
        return;
    }
    let m = &w
        .finance
        .opening
        .countries
        .iter()
        .find(|c| c.country == a.asset.land)
        .unwrap()
        .values;
    let mut b = bond_opening::make_bond(
        &a.asset.name,
        Some(&a.ticker),
        &a.asset.land,
        &a.asset.branche,
        &a.asset.rating,
        m.zins,
        term,
        issue,
        reason,
        &mut w.rng,
    );
    bond_opening::quote_public(&mut b, Some(m), Some(&a.asset), today, &mut w.rng, true,0.,w.daily.releases.as_ref().and_then(|s|s.companies.get(&a.ticker)).map(|p|&p.fields));
    if reason!="base" && a.asset.branche!="Finanzen" && crate::financial_distress::state(&a.asset).is_some(){
        let cap=a.asset.market_cap.max(1.);let size=cap*(0.010+term as f64*0.001).min(0.035);
        let climate=m.activity.as_ref().and_then(|a|a.banking.as_ref()).map_or(1.,|s|s.climate);
        let a=&mut w.finance.market.companies[index].asset;
        let cash=crate::financial_distress::finance(a,today,climate,size*0.92,0.92);
        if cash<=0. {return;}
        a.debt_to_market_cap=a.debt/cap;
        a.refinancing_momentum=Some((a.refinancing_momentum.unwrap_or(0.)+cash/0.92/cap).min(0.04));
        w.finance.bonds.bonds.push(b);return;
    }
    w.finance.bonds.bonds.push(b);
    if reason != "base" {
        let a = &mut w.finance.market.companies[index].asset;
        let cap = a.market_cap.max(1.0);
        let size = cap * (0.010 + term as f64 * 0.001).min(0.035);
        a.debt += size;
        a.cash_reserves += size * 0.92;
        a.debt_to_market_cap = a.debt / cap;
        a.refinancing_momentum =
            Some((a.refinancing_momentum.unwrap_or(0.0) + size / cap).min(0.04));
    }
}
fn government(
    w: &mut GenesisWorld,
    index: usize,
    term: u32,
    issue: NaiveDate,
    today: NaiveDate,
    reason: &str,
) {
    let c = &w.finance.opening.countries[index];
    let mut b = bond_opening::make_bond(
        &format!("Central Government {}", c.country),
        None,
        &c.country,
        "Government",
        &c.values.rating,
        c.values.zins,
        term,
        issue,
        reason,
        &mut w.rng,
    );
    if w.finance.bonds.bonds.iter().any(|r| r.symbol == b.symbol) {
        return;
    }
    b.sovereign_episode=crate::sovereign::episode(&c.values);
    bond_opening::quote(&mut b, Some(&c.values), None, today, &mut w.rng, true);
    w.finance.bonds.bonds.push(b);
    if reason != "base" && crate::sovereign::state(&w.finance.opening.countries[index].values).is_none() {
        let m = &mut w.finance.opening.countries[index].values;
        let gdp = m.bip_abs.max(1.0);
        let buffer = m.sovereign_cash_buffer.unwrap_or(gdp * 0.015);
        let addition = (gdp * 0.025 - buffer).max(0.0).min(gdp * 0.004);
        m.sovereign_cash_buffer = Some(buffer + addition);
        m.bond_funding_impulse =
            Some((m.bond_funding_impulse.unwrap_or(0.0) + addition / gdp).min(0.05));
    }
}
fn need(w: &mut GenesisWorld, today: NaiveDate) {
    let month = today.format("%Y-%m").to_string();
    if w.finance.bonds.last_need_based_bond_issue_month.as_ref() == Some(&month) {
        return;
    }
    let mut issued = 0;
    for i in 0..w.finance.opening.countries.len() {
        let m = &w.finance.opening.countries[i].values;
        let score = (m.fiscal_deficit / m.bip_abs.max(1.0) - 0.035).max(0.0) * 9.0
            + (m.debt_to_gdp - 0.85).max(0.0) * 0.55
            + (m.interest_burden - 0.045).max(0.0) * 7.5;
        if score <= 0.02 {
            continue;
        }
        let mut terms = if score < 0.12 { vec![3] } else { vec![3, 10] };
        if score > 0.28 {
            terms.push(20);
        }
        for term in terms {
            government(w, i, term, today, today, "funding");
            issued += 1;
        }
    }
    let mut candidates = vec![];
    for (i, row) in w.finance.market.companies.iter().enumerate() {
        let a = &row.asset;
        let buffer = a.cash_reserves / a.revenue.max(1.0);
        let score = (0.10 - buffer).max(0.0) * 1.5
            + (a.debt_to_market_cap - 0.55).max(0.0) * 0.50
            + (0.025 - a.fcf_margin).max(0.0) * 2.0;
        if score > 0.03 {
            candidates.push((
                score,
                row.ticker.clone(),
                if buffer < 0.04 {
                    3
                } else if a.debt_to_market_cap > 0.75 {
                    5
                } else {
                    10
                },
                i,
            ));
        }
    }
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
    for (_, _, term, i) in candidates.into_iter().take(8) {
        corporate(w, i, term, today, today, "funding");
        issued += 1;
    }
    if issued > 0 {
        w.finance.bonds.last_need_based_bond_issue_month = Some(month);
    }
}
pub fn update(w: &mut GenesisWorld, today: NaiveDate) {
    let investment=crate::investment_impulse::DayImpulses::capture(&w.finance,today);
    update_with_investment(w,today,&investment);
}
pub fn update_with_investment(w:&mut GenesisWorld,today:NaiveDate,investment:&crate::investment_impulse::DayImpulses){
    let issue = NaiveDate::from_ymd_opt(today.year(), 1, 2).unwrap();
    let len = w.finance.bonds.bonds.len();
    let cursor = w.daily.bond_refresh_cursor.unwrap_or(0);
    let selected: std::collections::HashSet<_> =
        (0..len.min(120)).map(|i| (cursor + i) % len).collect();
    if len > 120 {
        w.daily.bond_refresh_cursor = Some((cursor + 120) % len);
    }
    let mut midpoint = vec![];
    for (i, b) in w.finance.bonds.bonds.iter_mut().enumerate() {
        if date(&b.maturity_date) <= today {
            continue;
        }
        if selected.contains(&i) {
            let m = w
                .finance
                .opening
                .countries
                .iter()
                .find(|c| c.country == b.region)
                .map(|c| &c.values);
            let a = b
                .ticker
                .as_ref()
                .and_then(|t| w.finance.market.companies.iter().find(|r| r.ticker == *t))
                .map(|r| &r.asset);
            let interest=investment.country(&b.region).bond();
            if w.daily.clock.is_none(){bond_opening::quote_with_interest(b, m, a, today, &mut w.rng, false, interest);}
            if b.issuer_type == "Corporate"
                && b.midpoint_issued == Some(false)
                && [3, 5, 10, 20, 30].contains(&b.term_years)
                && today
                    >= date(&b.issue_date)
                        + Duration::days(
                            (b.term_years as f64 * 365.0 / 2.0).round_ties_even() as i64
                        )
            {
                midpoint.push((b.ticker.clone().unwrap(), b.term_years));
                b.midpoint_issued = Some(true);
            }
        } else {
            b.aenderung = 0.0;
        }
    }
    crate::fund_daily::retire_matured_bonds(w, today);
    w.finance
        .bonds
        .bonds
        .retain(|b| date(&b.maturity_date) > today);
    for (ticker, term) in midpoint {
        if let Some(i) = w
            .finance
            .market
            .companies
            .iter()
            .position(|r| r.ticker == ticker)
        {
            corporate(w, i, term, today, today, "refinancing");
        }
    }
    let last = w.finance.bonds.last_bond_issue_year;
    if today > issue && today.year() > last {
        for year in last + 1..=today.year() {
            let issued = NaiveDate::from_ymd_opt(year, 1, 2).unwrap();
            for i in 0..w.finance.opening.countries.len() {
                let term = *w.rng.choose(&[3, 10, 30]);
                government(w, i, term, issued, today, "base");
            }
        }
        w.finance.bonds.last_bond_issue_year = today.year();
    }
    need(w, today);
    archive(w, today);
    w.finance.bonds.by_symbol = w
        .finance
        .bonds
        .bonds
        .iter()
        .enumerate()
        .map(|(i, b)| (b.symbol.clone(), i))
        .collect();
}
fn archive(w: &mut GenesisWorld, today: NaiveDate) {
    let limit=crate::bond_opening::active_limit(w.finance.opening.countries.len());
    if w.finance.bonds.bonds.len() <= limit {
        return;
    }
    let score = |b: &Bond| {
        let remaining = ((date(&b.maturity_date) - today).num_days() as f64 / 365.0).max(0.0);
        let age = ((today - date(&b.issue_date)).num_days() as f64 / 365.0).max(0.0);
        (if b.issue_reason == "base" { 100.0 } else { 0.0 })
            + (if b.issuer_type == "Government" {
                80.0
            } else {
                0.0
            })
            + (20.0 - age * 2.0).max(0.0)
            + remaining.min(20.0)
            + b.liquidity * 10.0
    };
    w.finance
        .bonds
        .bonds
        .sort_by(|a, b| score(b).total_cmp(&score(a)).then(b.symbol.cmp(&a.symbol)));
    for b in &w.finance.bonds.bonds[limit..] {
        crate::fund_daily::detach_bond(&mut w.daily.fund_cache, b);
        crate::history_buffer::push(&mut w.daily.bond_archive,json!({"symbol":b.symbol,"issuer":b.issuer,"issuer_type":b.issuer_type,"region":b.region,"rating":b.rating,"issue_reason":b.issue_reason,"issue_date":b.issue_date,"maturity_date":b.maturity_date,"last_price":b.price,"nominal":b.nominal,"sovereign_episode":b.sovereign_episode,"last_yield_to_maturity":b.yield_to_maturity,"archived_at":date_time(today)}),2000);
        w.daily.bond_archive_count += 1;
    }
    w.finance.bonds.bonds.truncate(crate::bond_opening::active_limit(w.finance.opening.countries.len()));
    w.finance
        .bonds
        .bonds
        .sort_by(|a, b| a.symbol.cmp(&b.symbol));
    if w.daily.bond_archive.len() > 2000 {
        w.daily
            .bond_archive
            .drain(..w.daily.bond_archive.len() - 2000);
    }
}

pub fn hourly(w:&mut GenesisWorld,today:NaiveDate,investment:&crate::investment_impulse::DayImpulses){
    let t=crate::world_clock::now(w);
    let countries:std::collections::HashMap<_,_>=w.finance.opening.countries.iter().map(|c|(c.country.as_str(),&c.values)).collect();
    let companies:std::collections::HashMap<_,_>=w.finance.market.companies.iter().map(|c|(c.ticker.as_str(),&c.asset)).collect();
    for b in &mut w.finance.bonds.bonds{let f=crate::world_clock::fraction(t,&b.region);if f==0.0||date(&b.maturity_date)<=today{continue;}crate::world_clock::set_fraction(f);
        bond_opening::quote_public(b,countries.get(b.region.as_str()).copied(),b.ticker.as_ref().and_then(|k|companies.get(k.as_str()).copied()),today,&mut w.rng,false,investment.country(&b.region).bond(),b.ticker.as_ref().and_then(|id|w.daily.releases.as_ref()?.companies.get(id).map(|p|&p.fields)));
    }
}
