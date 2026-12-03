//! V1's first ensure_dynamic_bond_market call. No yearly rollover or live trading.
use crate::{
    companies::{Company, ListedCompany},
    opening::{CountryMacro, CountryOpening},
    python_random::PythonRandom,
    ratings::{default_probability, rating_spread},
};
use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bond {
    #[serde(default)]
    pub sovereign_episode:u32,
    #[serde(flatten)]
    pub flow: Option<crate::daily_types::BondFlow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defaulted: Option<bool>,
    pub symbol: String,
    pub issuer: String,
    pub issuer_type: String,
    pub category: String,
    pub region: String,
    pub rating: String,
    pub coupon: f64,
    pub nominal: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticker: Option<String>,
    pub term_years: u32,
    pub issue_reason: String,
    pub issue_date: String,
    pub maturity_date: String,
    pub liquidity: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub midpoint_issued: Option<bool>,
    pub yield_to_maturity: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valuation_yield: Option<f64>,
    pub fair_price: f64,
    pub price: f64,
    pub aenderung: f64,
    pub last_price_update_ordinal: i32,
    pub maturity_years: f64,
    pub duration: f64,
    pub default_risk: f64,
    pub historie: Vec<(f64, String, String)>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct BondOpening {
    pub bonds: Vec<Bond>,
    pub last_bond_issue_year: i32,
    pub last_need_based_bond_issue_month: Option<String>,
    /// Lookup points into the one authoritative vector, no duplicate bond state.
    #[serde(skip)]
    pub(crate) by_symbol: HashMap<String, usize>,
}
impl BondOpening {
    pub fn get(&self, symbol: &str) -> Option<&Bond> {
        self.by_symbol.get(symbol).map(|index| &self.bonds[*index])
    }
}

/// The final fresh-runtime preparation refreshes existing bonds once more.
/// Its initial funding month is already recorded, so no duplicate issue occurs.
pub fn refresh_starting_quotes(
    book: &mut BondOpening,
    companies: &[ListedCompany],
    countries: &[CountryOpening],
    rng: &mut PythonRandom,
) {
    let today = NaiveDate::from_ymd_opt(1990, 1, 1).unwrap();
    // V1's fresh-runtime company alignment can change fallback tickers. Its
    // original bond-market book is not rewritten; ensure adds the missing bases.
    let mut order: Vec<_> = companies.iter().collect();
    order.sort_by(|a, b| a.ticker.cmp(&b.ticker));
    let issue = NaiveDate::from_ymd_opt(1990, 1, 2).unwrap();
    for company in order {
        if !book.bonds.iter().any(|b| {
            b.issuer_type == "Corporate"
                && b.issue_reason == "base"
                && b.ticker.as_ref() == Some(&company.ticker)
                && b.term_years == 5
        }) {
            add_corporate(
                &mut book.bonds,
                company,
                countries,
                5,
                issue,
                "base",
                today,
                rng,
                None,
            );
        }
    }
    for bond in &mut book.bonds {
        let values = countries
            .iter()
            .find(|c| c.country == bond.region)
            .map(|c| &c.values);
        let company = bond
            .ticker
            .as_ref()
            .and_then(|t| companies.iter().find(|c| c.ticker == *t))
            .map(|c| &c.asset);
        quote(bond, values, company, today, rng, false);
    }
    book.by_symbol = book
        .bonds
        .iter()
        .enumerate()
        .map(|(i, b)| (b.symbol.clone(), i))
        .collect();
}

pub fn coupon_for(rate: f64, rating: &str, government: bool, term: u32) -> f64 {
    (rate
        + rating_spread(Some(rating))
        + if government { 0.0 } else { 0.012 }
        + (term as f64 * 0.0012).min(0.02))
    .max(0.001)
}

pub(crate) fn corporate_yield(rate: f64, rating: &str, years: f64, debt: f64, margin: f64, cash: f64, revenue: f64) -> f64 {
    let balance_spread = (debt - 0.45).max(0.0) * 0.026 + (0.04 - margin).max(0.0) * 0.18
        - (cash / revenue.max(1.0) * 0.012).min(0.006);
    (rate + rating_spread(Some(rating)) + 0.012 + (years * 0.0012).min(0.02) + balance_spread).max(0.001)
}

/// The quoted sovereign yield, without price noise or bond issuance.
pub(crate) fn sovereign_yield(values: Option<&CountryMacro>, rating: &str, years: f64) -> f64 {
    let rate = values.map_or(0.04, |v| v.zins);
    let debt = values.map_or(0.62, |v| v.debt_to_gdp);
    let impulse = values.map_or(0.0, |v| v.fiscal_impulse);
    let burden = values.map_or(0.025, |v| v.interest_burden);
    let balance_spread = (debt - 0.75).max(0.0) * 0.018 + impulse.max(0.0) * 0.12
        + (burden - 0.04).max(0.0) * 0.35;
    (rate + rating_spread(Some(rating)) + (years * 0.0012).min(0.02) + balance_spread).max(0.001)
}
pub fn default_risk(rating: &str, years: f64, government: bool) -> f64 {
    (default_probability(Some(rating))
        * (years / 10.0).max(0.45)
        * if government { 0.75 } else { 1.0 })
    .min(0.95)
}
pub fn bond_price(face: f64, coupon: f64, market_yield: f64, years: f64) -> f64 {
    price_and_slope(face, coupon, market_yield, years).0
}

// Dirty price with semiannual cash flows and a fractional first period.
fn price_and_slope(face: f64, coupon: f64, y: f64, years: f64) -> (f64, f64) {
    let periods = (2.0 * years).max(1.0 / 365.0);
    let n = periods.ceil();
    let half = y * 0.5;
    let base = 1.0 + half;
    let end = base.powi(-(n as i32));
    let payment = face * coupon * 0.5;
    let (annuity, slope) = if half.abs() < 1e-5 {
        let first = n * (n + 1.0) * 0.5;
        let second = first * (n + 2.0) / 3.0;
        (n - half * first + half * half * second, -first + 2.0 * half * second)
    } else {
        let a = (1.0 - end) / half;
        (a, (n * end / base - a) / half)
    };
    let shift = n - periods;
    let factor = base.powf(shift);
    let pv = payment * annuity + face * end;
    let d_pv = payment * slope - face * n * end / base;
    (factor * pv, 0.5 * factor * (d_pv + shift * pv / base))
}

pub(crate) fn market_metrics(face: f64, coupon: f64, price: f64, years: f64, guess: f64) -> (f64, f64) {
    if years <= 0.0 || price <= 0.0 {
        return (0.0, 0.0);
    }
    // Solve in log discount space so deep discounts close to maturity
    // and yields near the lower compounding bound remain bracketed.
    let mut lo: f64 = -20.0;
    let mut hi: f64 = 2.0_f64.max(-(price / (face * (1.0 + coupon * 0.5))).ln() / (2.0 * years) + 1.0);
    let mut x = (guess.max(-1.99) * 0.5).ln_1p().clamp(lo, hi);
    for _ in 0..36 {
        let y = 2.0 * x.exp_m1();
        let (pv, slope) = price_and_slope(face, coupon, y, years);
        let error = pv - price;
        if error.abs() < 1e-10 * price {
            return (y, (-slope / pv).max(0.0));
        }
        if error > 0.0 { lo = x; } else { hi = x; }
        let next = x - error / (2.0 * x.exp() * slope);
        x = if next > lo && next < hi { next } else { (lo + hi) * 0.5 };
    }
    let y = 2.0 * x.exp_m1();
    let (pv, slope) = price_and_slope(face, coupon, y, years);
    (y, (-slope / pv).max(0.0))
}

fn date_text(date: NaiveDate) -> String {
    format!("{}T00:00:00", date.format("%Y-%m-%d"))
}

pub(crate) fn make_bond(
    issuer: &str,
    ticker: Option<&str>,
    region: &str,
    category: &str,
    rating: &str,
    rate: f64,
    term: u32,
    issue: NaiveDate,
    reason: &str,
    rng: &mut PythonRandom,
) -> Bond {
    let government = ticker.is_none();
    let code = issue.format("%Y%m%d");
    let reason_code: String = reason
        .to_uppercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(4)
        .collect();
    let region_code: String = crate::countries::reference(region).map(|c|c.iso.clone()).unwrap_or_else(||region
        .replace('ß', "B")
        .replace("ÃŸ", "B")
        .chars()
        .take(3)
        .collect::<String>()
        .to_uppercase());
    let symbol = if let Some(ticker) = ticker {
        format!("CORP-{ticker}-{code}-{reason_code}-{term}Y")
    } else {
        format!("GOV-{region_code}-{code}-{reason_code}-{term}Y")
    };
    Bond {
        flow: None,
        defaulted: None,
        symbol,
        issuer: issuer.into(),
        issuer_type: if government {
            "Government"
        } else {
            "Corporate"
        }
        .into(),
        category: category.into(),
        region: region.into(),
        rating: rating.into(),
        coupon: coupon_for(rate, rating, government, term),
        nominal: 100.0,sovereign_episode:0,
        ticker: ticker.map(str::to_owned),
        term_years: term,
        issue_reason: reason.into(),
        issue_date: date_text(issue),
        maturity_date: date_text(issue + Duration::days(term as i64 * 365)),
        liquidity: if government {
            rng.uniform(0.75, 1.0)
        } else {
            rng.uniform(0.35, 0.85)
        },
        midpoint_issued: if government { None } else { Some(false) },
        yield_to_maturity: 0.0,
        valuation_yield: None,
        fair_price: 0.0,
        price: 0.0,
        aenderung: 0.0,
        last_price_update_ordinal: 0,
        maturity_years: 0.0,
        duration: 0.0,
        default_risk: 0.0,
        historie: vec![],
    }
}

pub(crate) fn quote(
    bond: &mut Bond,
    macro_values: Option<&CountryMacro>,
    company: Option<&Company>,
    today: NaiveDate,
    rng: &mut PythonRandom,
    first: bool,
) {
    quote_with_interest(bond,macro_values,company,today,rng,first,0.0);
}
pub(crate) fn quote_with_interest(
    bond:&mut Bond,macro_values:Option<&CountryMacro>,company:Option<&Company>,
    today:NaiveDate,rng:&mut PythonRandom,first:bool,interest:f64,
){
    quote_public(bond,macro_values,company,today,rng,first,interest,None);
}
pub(crate) fn quote_public(bond:&mut Bond,macro_values:Option<&CountryMacro>,company:Option<&Company>,today:NaiveDate,rng:&mut PythonRandom,first:bool,interest:f64,public:Option<&crate::releases::Fields>){
    let maturity = NaiveDate::parse_from_str(&bond.maturity_date[..10], "%Y-%m-%d")
        .expect("Constructed maturity");
    let years = ((maturity - today).num_days() as f64 / 365.0).max(0.05);
    let government = bond.issuer_type == "Government";
    if government {
        if let Some(values) = macro_values {
            bond.rating = values.rating.clone();
        }
    } else if let Some(company) = company {
        bond.rating = company.rating.clone();
    }
    let market_yield = if government {
        sovereign_yield(macro_values, &bond.rating, years)
    } else {
        let rate = macro_values.map_or(0.04, |values| values.zins);
        let debt = public.and_then(|p|p.get("debt_to_market_cap")).and_then(serde_json::Value::as_f64).unwrap_or_else(||company.map_or(0.20, |v| v.debt_to_market_cap));
        let margin = public.and_then(|p|p.get("fcf_margin")).and_then(serde_json::Value::as_f64).unwrap_or_else(||company.map_or(0.08, |v| v.fcf_margin));
        let cash = public.and_then(|p|p.get("cash_reserves")).and_then(serde_json::Value::as_f64).unwrap_or_else(||company.map_or(0.0, |v| v.cash_reserves));
        let revenue = public.and_then(|p|p.get("revenue")).and_then(serde_json::Value::as_f64).unwrap_or_else(||company.map_or(1.0, |v| v.revenue)).max(1.0);
        corporate_yield(rate, &bond.rating, years, debt, margin, cash, revenue)
    };
    let face=if government && macro_values.is_some_and(|m|crate::sovereign::state(m).is_some()){bond.nominal}else{100.};
    let fair = bond_price(face, bond.coupon, market_yield, years);
    let previous_price = if first { fair } else { bond.price };
    let previous_yield = if first {
        market_yield
    } else {
        bond.valuation_yield.unwrap_or(bond.yield_to_maturity)
    };
    let duration = years.min(years / (1.0 + market_yield.max(0.001)));
    let expectation = previous_price * (previous_yield - market_yield) * duration * 0.28;
    let gap = crate::investment_impulse::bond_target(fair,interest) - (1.0 - bond.liquidity) * 0.35 - previous_price;
    let speed = 0.035 + (duration * 0.002).min(0.065) + if government { 0.0 } else { 0.020 };
    let noise = rng.uniform(-0.018, 0.018) * (1.0 - bond.liquidity) * (duration / 6.0).max(1.0);
    bond.valuation_yield = Some(market_yield);
    bond.fair_price = fair;
    let f=crate::world_clock::active_fraction().unwrap_or(1.0);
    bond.price = (previous_price + expectation*f + gap*crate::world_clock::approach(speed) + noise*f.sqrt()).clamp(face*0.20, face*1.60);
    bond.aenderung = if previous_price > 0.0 {
        (bond.price - previous_price) / previous_price * 100.0
    } else {
        0.0
    };
    bond.last_price_update_ordinal = today.num_days_from_ce();
    bond.maturity_years = years;
    (bond.yield_to_maturity, bond.duration) =
        market_metrics(face, bond.coupon, bond.price, years, bond.yield_to_maturity);
    bond.default_risk = default_risk(&bond.rating, years, government);
    if crate::world_clock::active_fraction().is_some(){return;}
    // All opening refreshes are on one date: V1 replaces that day's point.
    let point = (
        bond.price,
        today.format("%d.%m.%Y").to_string(),
        String::new(),
    );
    if bond.historie.last().is_some_and(|p| p.1 == point.1) {
        *bond.historie.last_mut().unwrap() = point;
    } else {
        crate::history_buffer::push(&mut bond.historie,point,520);
    }
    if bond.historie.len() > 520 {
        bond.historie.drain(..bond.historie.len() - 520);
    }
}

fn add_government(
    bonds: &mut Vec<Bond>,
    country: &CountryOpening,
    term: u32,
    issue: NaiveDate,
    reason: &str,
    today: NaiveDate,
    rng: &mut PythonRandom,
    issue_values: Option<&CountryMacro>,
) {
    let initial = issue_values.unwrap_or(&country.values);
    let mut bond = make_bond(
        &format!("Central Government {}", country.country),
        None,
        &country.country,
        "Government",
        &initial.rating,
        initial.zins,
        term,
        issue,
        reason,
        rng,
    );
    quote(&mut bond, Some(&country.values), None, today, rng, true);
    bonds.push(bond);
}
fn add_corporate(
    bonds: &mut Vec<Bond>,
    company: &ListedCompany,
    countries: &[CountryOpening],
    term: u32,
    issue: NaiveDate,
    reason: &str,
    today: NaiveDate,
    rng: &mut PythonRandom,
    issue_rate: Option<f64>,
) {
    let values = countries
        .iter()
        .find(|c| c.country == company.asset.land)
        .map(|c| &c.values);
    let mut bond = make_bond(
        &company.asset.name,
        Some(&company.ticker),
        &company.asset.land,
        &company.asset.branche,
        &company.asset.rating,
        issue_rate.unwrap_or_else(|| values.map_or(0.045, |v| v.zins)),
        term,
        issue,
        reason,
        rng,
    );
    quote(&mut bond, values, Some(&company.asset), today, rng, true);
    bonds.push(bond);
}

/// Fresh opening only. Includes the initial full refresh and need-based funding.
/// The standard V1 universe stays below the live market's 2,400-bond archive gate.
pub fn initialize_bonds(
    rng: &mut PythonRandom,
    companies: &mut [ListedCompany],
    countries: &mut [CountryOpening],
    today: NaiveDate,
) -> BondOpening {
    initialize_bonds_at(rng, companies, countries, today, None)
}

pub(crate) fn initialize_bonds_at(
    rng: &mut PythonRandom,
    companies: &mut [ListedCompany],
    countries: &mut [CountryOpening],
    today: NaiveDate,
    historical_issue: Option<(NaiveDate, &[CountryOpening])>,
) -> BondOpening {
    let issue = historical_issue.map_or_else(|| NaiveDate::from_ymd_opt(today.year(), 1, 2).unwrap(), |(date, _)| date);
    let issue_by_country: HashMap<_, _> = historical_issue.into_iter().flat_map(|(_, countries)| countries)
        .map(|country| (country.country.as_str(), &country.values)).collect();
    let mut bonds = vec![];
    for country in countries.iter() {
        for term in [3, 10, 30] {
            add_government(&mut bonds, country, term, issue, "base", today, rng,
                issue_by_country.get(country.country.as_str()).copied());
        }
    }
    let mut order: Vec<_> = (0..companies.len()).collect();
    order.sort_by(|a, b| companies[*a].ticker.cmp(&companies[*b].ticker));
    for index in order {
        add_corporate(
            &mut bonds,
            &companies[index],
            countries,
            5,
            issue,
            "base",
            today,
            rng,
            issue_by_country.get(companies[index].asset.land.as_str()).map(|v| v.zins),
        );
    }
    let country_values: HashMap<_, _> = countries.iter()
        .map(|c| (c.country.as_str(), &c.values)).collect();
    let company_values: HashMap<_, _> = companies.iter()
        .map(|c| (c.ticker.as_str(), &c.asset)).collect();
    for bond in &mut bonds {
        let values = country_values.get(bond.region.as_str()).copied();
        let company = bond.ticker.as_deref().and_then(|t| company_values.get(t).copied());
        quote(bond, values, company, today, rng, false);
    }
    let mut issued = 0;
    for country in countries.iter_mut() {
        let v = &country.values;
        let gdp = v.bip_abs.max(1.0);
        let score = (v.fiscal_deficit / gdp - 0.035).max(0.0) * 9.0
            + (v.debt_to_gdp - 0.85).max(0.0) * 0.55
            + (v.interest_burden - 0.045).max(0.0) * 7.5;
        if score <= 0.02 {
            continue;
        }
        let mut terms = if score < 0.12 { vec![3] } else { vec![3, 10] };
        if score > 0.28 {
            terms.push(20);
        }
        for term in terms {
            add_government(&mut bonds, country, term, today, "funding", today, rng, None);
            let v = &mut country.values;
            let buffer = v.sovereign_cash_buffer.unwrap_or(gdp * 0.015);
            let addition = (gdp * 0.025 - buffer).max(0.0).min(gdp * 0.004);
            v.sovereign_cash_buffer = Some(buffer + addition);
            v.bond_funding_impulse =
                Some((v.bond_funding_impulse.unwrap_or(0.0) + addition / gdp).min(0.05));
            issued += 1;
        }
    }
    let mut candidates = vec![];
    for (index, company) in companies.iter().enumerate() {
        let asset = &company.asset;
        let buffer = asset.cash_reserves / asset.revenue.max(1.0);
        let score = (0.10 - buffer).max(0.0) * 1.5
            + (asset.debt_to_market_cap - 0.55).max(0.0) * 0.50
            + (0.025 - asset.fcf_margin).max(0.0) * 2.0;
        if score > 0.03 {
            let term = if buffer < 0.04 {
                3
            } else if asset.debt_to_market_cap > 0.75 {
                5
            } else {
                10
            };
            candidates.push((score, company.ticker.clone(), term, index));
        }
    }
    candidates.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.cmp(&a.2))
    });
    for (_, _, term, index) in candidates.into_iter().take(8) {
        add_corporate(
            &mut bonds,
            &companies[index],
            countries,
            term,
            today,
            "funding",
            today,
            rng,
            None,
        );
        let asset = &mut companies[index].asset;
        let cap = asset.market_cap.max(1.0);
        let size = cap * (0.010 + term as f64 * 0.001).min(0.035);
        asset.debt += size;
        asset.cash_reserves += size * 0.92;
        asset.debt_to_market_cap = asset.debt / cap;
        asset.refinancing_momentum =
            Some((asset.refinancing_momentum.unwrap_or(0.0) + size / cap).min(0.04));
        issued += 1;
    }
    assert!(
        bonds.len() <= active_limit(countries.len()),
        "Opening V1 universe must fit active market; live archival is not ported here"
    );
    let by_symbol = bonds
        .iter()
        .enumerate()
        .map(|(i, b)| (b.symbol.clone(), i))
        .collect();
    BondOpening {
        bonds,
        last_bond_issue_year: today.year(),
        last_need_based_bond_issue_month: if issued > 0 {
            Some(today.format("%Y-%m").to_string())
        } else {
            None
        },
        by_symbol,
    }
}
pub fn active_limit(country_count:usize)->usize {2400*country_count.div_ceil(20).max(1)}
