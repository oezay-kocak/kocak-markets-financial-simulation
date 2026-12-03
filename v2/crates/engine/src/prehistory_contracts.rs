//! Modelled closing marks for contracts issued during the final history month.
use crate::{
    bond_opening::{bond_price, corporate_yield, sovereign_yield},
    companies::ListedCompany,
    daily::date_label,
    daily_types::PricePoint,
    derivative_daily::{self, MarkMarket},
    goods_opening::{ListedCommodity, ListedProduct},
    market_opening::ListedIndex,
    opening::CountryOpening,
    world_start::GenesisWorld,
};
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::{BTreeMap, HashMap};
use super::{AggregateValue, Bucket, SemanticType};

fn dates(end: NaiveDate) -> [NaiveDate; 3] {
    let weekday = |day: NaiveDate| day.weekday().number_from_monday() <= 5;
    let issue = end.with_day(15).unwrap().iter_days().find(|d| weekday(*d)).unwrap();
    let next = (issue + Duration::days(7)).iter_days().find(|d| weekday(*d)).unwrap();
    let mut close = end;
    while !weekday(close) {
        close = close.pred_opt().unwrap();
    }
    [issue, next, close]
}

struct CompanyCredit {
    rating: String,
    debt: f64,
    margin: f64,
    cash: f64,
    revenue: f64,
}

pub(super) struct Contracts {
    dates: [NaiveDate; 3],
    pub countries: Vec<CountryOpening>,
    company_credit: HashMap<String, CompanyCredit>,
    cds_companies: Vec<ListedCompany>,
    commodities: Vec<ListedCommodity>,
    products: Vec<ListedProduct>,
    indices: Vec<ListedIndex>,
    fx: BTreeMap<String, f64>,
    global: BTreeMap<String, f64>,
}

impl Contracts {
    pub(super) fn capture(w: &GenesisWorld, end: NaiveDate) -> Self {
        let f = &w.finance;
        Self {
            dates: dates(end),
            countries: f.opening.countries.clone(),
            company_credit: f.market.companies.iter().map(|c| (c.ticker.clone(), CompanyCredit {
                rating: c.asset.rating.clone(),
                debt: c.asset.debt_to_market_cap,
                margin: c.asset.fcf_margin,
                cash: c.asset.cash_reserves,
                revenue: c.asset.revenue,
            })).collect(),
            cds_companies: f.market.companies.iter().take(120).cloned().collect(),
            commodities: f.opening.commodities.clone(),
            products: f.opening.products.clone(),
            indices: f.market.indices.iter().take(10).cloned().collect(),
            fx: f.opening.waehrungen_staerke.clone(),
            global: f.opening.global_macro.clone(),
        }
    }

    pub(super) fn issue(&self) -> NaiveDate { self.dates[0] }

    pub(super) fn install(mut self, w: &mut GenesisWorld, today: NaiveDate) -> Result<(), String> {
        let countries: HashMap<_, _> = self.countries.iter().map(|r| (r.country.as_str(), &r.values)).collect();
        let labels = self.dates.map(date_label);
        let mut governments = Vec::new();
        for bond in w.finance.bonds.bonds.iter_mut().filter(|b| b.issue_reason == "base") {
            let m = countries[bond.region.as_str()];
            let maturity = crate::history::parse_date(&bond.maturity_date)?;
            let prices = self.dates[..2].iter().zip(&labels).map(|(&date, label)| {
                let years = (maturity - date).num_days() as f64 / 365.0;
                let market_yield = if let Some(ticker) = &bond.ticker {
                    let c = &self.company_credit[ticker];
                    corporate_yield(m.zins, &c.rating, years, c.debt, c.margin, c.cash, c.revenue)
                } else {
                    sovereign_yield(Some(m), &m.rating, years)
                };
                (bond_price(bond.nominal, bond.coupon, market_yield, years), label.clone(), String::new())
            });
            let mut history: Vec<_> = prices.collect();
            // The close at the handoff carries the exact opening quote.
            history.push((bond.price, labels[2].clone(), String::new()));
            history.append(&mut bond.historie);
            bond.historie = history;
            if bond.ticker.is_none() { governments.push((bond.clone(), maturity)); }
        }
        let mut modelled_bonds = Vec::with_capacity(governments.len());
        let issue = self.issue();
        for (index, (&date, label)) in self.dates[..2].iter().zip(&labels).enumerate() {
            for (row, actual) in self.commodities.iter_mut().zip(&w.finance.opening.commodities) {
                (row.asset.kurs, row.asset.aenderung) = close(&actual.asset.historie, label)?;
            }
            for (row, actual) in self.indices.iter_mut().zip(&w.finance.market.indices) {
                (row.asset.kurs, row.asset.aenderung) = close(&actual.asset.historie, label)?;
            }
            for series in &w.finance.opening.forex_history {
                let Some(currency) = series.pair.strip_suffix("/GD") else { continue; };
                let point = series.points.iter().find(|p| p.1.as_ref() == label)
                    .ok_or("Missing modelled FX close for contract history.")?;
                self.fx.insert(currency.to_owned(), point.0);
            }
            modelled_bonds.clear();
            modelled_bonds.extend(governments.iter().map(|(bond, maturity)| {
                let mut bond = bond.clone();
                let m = countries[bond.region.as_str()];
                bond.maturity_years = (*maturity - date).num_days() as f64 / 365.0;
                bond.yield_to_maturity = sovereign_yield(Some(m), &m.rating, bond.maturity_years);
                bond
            }));
            let market = MarkMarket {
                countries: &self.countries, companies: &self.cds_companies, commodities: &self.commodities,
                products: &self.products, indices: &self.indices, bonds: &modelled_bonds, fx: &self.fx, global: &self.global,
            };
            if index == 0 {
                for row in &mut w.derivatives {
                    let terms = &mut row.asset.terms;
                    terms.issue_date = Some(issue.to_string());
                    if terms.expires_at.is_some() {
                        let term = terms.tenor_months.unwrap_or(1).max(1);
                        terms.expires_at = Some((issue + Duration::days(i64::from(term) * 30)).to_string());
                    }
                    if let Some(moneyness) = terms.strike_moneyness {
                        let spot = derivative_daily::spot(&market, terms.underlying_type.as_deref().unwrap_or(""),
                            terms.underlying.as_deref().unwrap_or("")).0;
                        terms.strike_price = Some(spot * moneyness);
                        terms.underlying_at_issue = Some(spot);
                    }
                    if row.asset.instrument_type == "Inflation Swap" { terms.fixed_rate = None; }
                }
            }
            derivative_daily::mark_book(&market, &mut w.derivatives, &w.daily.retired_companies,
                date, date.and_hms_opt(0, 0, 0).unwrap(), true);
            for row in &mut w.derivatives {
                row.asset.historie.push((row.asset.kurs, label.clone(), String::new()).into());
            }
        }
        derivative_daily::initial_marks(w, today);
        let opening = date_label(today);
        for row in &mut w.derivatives {
            row.asset.historie.push((row.asset.kurs, labels[2].clone(), String::new()).into());
            row.asset.historie.push((row.asset.kurs, opening.clone(), String::new()).into());
        }
        Ok(())
    }
}

pub(super) fn archive(w: &GenesisWorld) -> Result<Vec<(Bucket, Vec<AggregateValue>)>, String> {
    let end = crate::daily::today(w).pred_opt().unwrap();
    dates(end).into_iter().enumerate().map(|(i, date)| {
        let label = date_label(date);
        let mut rows = Vec::new();
        for bond in w.finance.bonds.bonds.iter().filter(|b| b.issue_reason == "base") {
            let point = bond.historie.get(i).filter(|p| p.1 == label)
                .ok_or("Missing modelled bond closing mark.")?;
            rows.push(("bond_daily".into(), bond.symbol.clone(), "price".into(), SemanticType::Price, point.0));
        }
        for derivative in &w.derivatives {
            let point = derivative.asset.historie.get(i).filter(|p| p.date() == label)
                .ok_or("Missing modelled derivative closing mark.")?;
            rows.push(("asset_daily".into(), format!("Derivative:{}", derivative.ticker), "price".into(), SemanticType::Price, point.close()));
        }
        Ok((Bucket { resolution: "monthly", start: date, end: date }, rows))
    }).collect()
}

fn close(history: &[PricePoint], label: &str) -> Result<(f64, f64), String> {
    let i = history.iter().position(|p| p.date() == label).ok_or("Missing modelled underlying close.")?;
    let value = history[i].close();
    let change = i.checked_sub(1).map_or(0.0, |prior| (value / history[prior].close() - 1.0) * 100.0);
    Ok((value, change))
}
