//! Fresh original financial-product universe; marks remain V1's initial 100.
use crate::{
    countries::RESERVE_CURRENCY,
    finance_opening::FinanceOpening,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DerivativeTerms {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub sovereign_episode:Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underlying: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underlying_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tenor_months: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tenor_years: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notional: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike_moneyness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underlying_at_issue: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_leg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_leg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_code: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Derivative {
    #[serde(default,flatten)]
    pub seed_marks:Option<crate::prehistory::SeedMarks>,
    #[serde(flatten)]
    pub live: Option<crate::daily_types::DerivativeLive>,
    pub kurs: f64,
    pub historie: Vec<crate::daily_types::PricePoint>,
    pub aenderung: f64,
    pub market_cap: f64,
    pub open_interest: f64,
    pub typ: String,
    pub land: String,
    pub branche: String,
    pub name: String,
    pub instrument_type: String,
    pub region: String,
    pub sector: String,
    pub pricing_note: String,
    #[serde(flatten)]
    pub terms: DerivativeTerms,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ListedDerivative {
    pub ticker: String,
    pub asset: Derivative,
}
fn product(
    name: String,
    kind: &str,
    region: &str,
    sector: &str,
    terms: DerivativeTerms,
) -> Derivative {
    let note = if kind.contains("Credit Default Swap") {
        "Credit protection bought with a single upfront premium. Settlement requires a credit event."
    } else if kind == "FX Forward" {
        "Synthetic rolling forward quote: quote currency per 100 base units, simple-interest parity; futures-style PnL, not an OTC delivery contract."
    } else if kind == "Option" {
        "Cash-settled European option valued from spot, strike, interest, time and model volatility."
    } else {
        "Displayed price is a simulation mark for futures-style long/short exposure."
    };
    Derivative {
        seed_marks:None,
        live: None,
        kurs: 100.0,
        historie: vec![],
        aenderung: 0.0,
        market_cap: 100_000_000.0,
        open_interest: 100_000_000.0,
        typ: "Derivatives".into(),
        land: region.into(),
        branche: sector.into(),
        name,
        instrument_type: kind.into(),
        region: region.into(),
        sector: sector.into(),
        pricing_note: note.into(),
        terms,
    }
}
fn insert(book: &mut Vec<ListedDerivative>, ticker: String, asset: Derivative) {
    // Python dict replacement retains the first insertion position.
    if let Some(row) = book.iter_mut().find(|row| row.ticker == ticker) {
        row.asset = asset;
    } else {
        book.push(ListedDerivative { ticker, asset });
    }
}
fn truncate(s: String) -> String {
    s.chars().take(8).collect()
}
fn expiry(months: u32) -> String {
    (chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap()
        + chrono::Duration::days(months.max(1) as i64 * 30))
    .to_string()
}
pub fn initialize_derivatives(finance: &FinanceOpening) -> Vec<ListedDerivative> {
    let mut book = vec![];
    let goods: Vec<_> = finance
        .opening
        .commodities
        .iter()
        .take(24)
        .map(|c| (&c.ticker, &c.asset.name, &c.asset.kategorie))
        .chain(
            finance
                .opening
                .products
                .iter()
                .take(18)
                .map(|p| (&p.code, &p.asset.name, &p.asset.kategorie)),
        )
        .collect();
    for (code, name, sector) in goods {
        for months in [1, 3, 6] {
            insert(
                &mut book,
                truncate(format!("F{code}{months}M")),
                product(
                    format!("{name} {months}M Future"),
                    "Commodity Future",
                    RESERVE_CURRENCY,
                    sector,
                    DerivativeTerms {
                        underlying: Some(code.clone()),
                        tenor_months: Some(months),
                        ..Default::default()
                    },
                ),
            );
        }
    }
    for country in &crate::countries::for_finance(finance) {
        insert(
            &mut book,
            format!("CDS{}", country.code),
            product(
                format!("{} 5Y Sovereign CDS", country.name),
                "Credit Default Swap",
                country.name,
                "Sovereign Credit",
                DerivativeTerms {
                    underlying: Some(country.name.into()),
                    tenor_months: Some(60),
                    notional: Some(10_000_000.0),
                    contract_scale: Some(10_000.0),
                    contract_size: Some(1000.0),
                    recovery_rate: Some(0.4),
                    issue_date: Some("1990-01-01".into()),
                    expires_at: Some(expiry(60)),
                    ..Default::default()
                },
            ),
        );
    }
    for company in finance.market.companies.iter().take(120) {
        insert(
            &mut book,
            truncate(format!("CDX{}", company.ticker)),
            product(
                format!("{} 5Y Corporate CDS", company.asset.name),
                "Corporate Credit Default Swap",
                &company.asset.land,
                "Corporate Credit",
                DerivativeTerms {
                    underlying: Some(company.ticker.clone()),
                    underlying_type: Some("Corporate".into()),
                    tenor_months: Some(60),
                    notional: Some(10_000_000.0),
                    contract_scale: Some(10_000.0),
                    contract_size: Some(1000.0),
                    recovery_rate: Some(0.35),
                    issue_date: Some("1990-01-01".into()),
                    expires_at: Some(expiry(60)),
                    ..Default::default()
                },
            ),
        );
    }
    let underlyings: Vec<_> = finance
        .market
        .indices
        .iter()
        .take(10)
        .map(|i| {
            (
                &i.ticker,
                &i.asset.name,
                i.asset.kurs,
                i.asset.land.as_str(),
                "Index",
            )
        })
        .chain(finance.opening.commodities.iter().take(8).map(|c| {
            (
                &c.ticker,
                &c.asset.name,
                c.asset.kurs,
                RESERVE_CURRENCY,
                "Commodity",
            )
        }))
        .collect();
    for (ticker, name, spot, region, kind) in underlyings {
        for months in [1, 3] {
            for moneyness in [0.95_f64, 1.0, 1.05] {
                for option in ["CALL", "PUT"] {
                    let pct = (moneyness * 100.0).round_ties_even() as i32;
                    insert(
                        &mut book,
                        format!(
                            "O{}{}{pct}{months}",
                            ticker.chars().take(3).collect::<String>(),
                            option.chars().next().unwrap()
                        ),
                        product(
                            format!(
                                "{name} {} {pct}% {months}M",
                                if option == "CALL" { "Call" } else { "Put" }
                            ),
                            "Option",
                            region,
                            &format!("{kind} Options"),
                            DerivativeTerms {
                                underlying: Some(ticker.clone()),
                                underlying_type: Some(kind.into()),
                                tenor_months: Some(months),
                                option_type: Some(option.into()),
                                strike_moneyness: Some(moneyness),
                                strike_price: Some(spot * moneyness),
                                underlying_at_issue: Some(spot),
                                issue_date: Some("1990-01-01".into()),
                                expires_at: Some(expiry(months)),
                                ..Default::default()
                            },
                        ),
                    );
                }
            }
        }
    }
    for country in &crate::countries::for_finance(finance) {
        for years in [2, 5, 10, 30] {
            insert(
                &mut book,
                format!("Y{}{years}Y", country.code),
                product(
                    format!("{} {years}Y Yield Future", country.name),
                    "Yield Future",
                    country.name,
                    "Rates",
                    DerivativeTerms {
                        underlying: Some(country.name.into()),
                        tenor_years: Some(years),
                        ..Default::default()
                    },
                ),
            );
        }
    }
    let country_definitions=crate::countries::for_finance(finance);
    let currencies: Vec<_> = std::iter::once(RESERVE_CURRENCY)
        .chain(country_definitions.iter().take(12).map(|c| c.name))
        .collect();
    let mut pairs: Vec<_> = currencies
        .iter()
        .skip(1)
        .map(|quote| (RESERVE_CURRENCY, *quote))
        .collect();
    pairs.extend(
        (1..currencies.len() - 1)
            .step_by(2)
            .map(|i| (currencies[i], currencies[i + 1])),
    );
    let code = |region: &str| {
        if region == RESERVE_CURRENCY {
            "GD"
        } else {
            crate::countries::definition(region).unwrap().code
        }
    };
    for (base, quote) in pairs {
        for months in [1, 3, 6] {
            insert(
                &mut book,
                truncate(format!("FX{}{}{months}", code(base), code(quote))),
                product(
                    format!("{}/{} {months}M FX Forward", code(base), code(quote)),
                    "FX Forward",
                    quote,
                    "FX Forwards",
                    DerivativeTerms {
                        underlying: Some(format!("{base}/{quote}")),
                        base_currency: Some(base.into()),
                        quote_currency: Some(quote.into()),
                        tenor_months: Some(months),
                        ..Default::default()
                    },
                ),
            );
        }
    }
    for country in finance.opening.countries.iter().take(16) {
        for years in [1, 3, 5] {
            let v = &country.values;
            let global = *finance
                .opening
                .global_macro
                .get("global_cpi")
                .unwrap_or(&v.inflation);
            let fixed = (v.inflation * 0.55
                + v.expected_inflation * 0.30
                + global * 0.15
                + years as f64 * 0.0008)
                .clamp(-0.03, 0.25);
            insert(
                &mut book,
                truncate(format!("INF{}{years}", code(&country.country))),
                product(
                    format!("{} {years}Y Inflation Swap", country.country),
                    "Inflation Swap",
                    &country.country,
                    "Inflation",
                    DerivativeTerms {
                        underlying: Some(country.country.clone()),
                        tenor_years: Some(years),
                        fixed_rate: Some(fixed),
                        ..Default::default()
                    },
                ),
            );
        }
    }
    for (long, short, name) in [
        ("CL", "FREIGHT", "Oil vs Freight"),
        ("XPT", "VEH", "Platinum vs Vehicles"),
        ("HG", "GRID", "Copper vs Grid Equipment"),
        ("FUEL", "AIRF", "Fuel vs Air Freight"),
    ] {
        for months in [1, 3, 6] {
            insert(
                &mut book,
                truncate(format!("SP{}{}{months}", &long[..2], &short[..2])),
                product(
                    format!("{name} {months}M Spread Future"),
                    "Commodity Spread Future",
                    RESERVE_CURRENCY,
                    "Commodity Spreads",
                    DerivativeTerms {
                        long_leg: Some(long.into()),
                        short_leg: Some(short.into()),
                        tenor_months: Some(months),
                        ..Default::default()
                    },
                ),
            );
        }
    }
    for (output, name) in [
        ("AIRPL", "Aircraft Margin Spread"),
        ("SHIPB", "Shipbuilding Margin Spread"),
        ("TRAIN", "Rail Vehicle Margin Spread"),
    ] {
        for months in [1, 3, 6] {
            insert(
                &mut book,
                truncate(format!("IC{}{months}", &output[..4])),
                product(
                    format!("{name} {months}M"),
                    "Input-Cost Spread",
                    RESERVE_CURRENCY,
                    "Input-Cost Spreads",
                    DerivativeTerms {
                        underlying: Some(output.into()),
                        output_code: Some(output.into()),
                        tenor_months: Some(months),
                        ..Default::default()
                    },
                ),
            );
        }
    }
    for months in [1, 3, 6] {
        insert(
            &mut book,
            format!("FRGT{months}M"),
            product(
                format!("Global Freight Rate {months}M Future"),
                "Freight Future",
                RESERVE_CURRENCY,
                "Shipping & Freight",
                DerivativeTerms {
                    underlying: Some("FREIGHT".into()),
                    tenor_months: Some(months),
                    ..Default::default()
                },
            ),
        );
    }
    book
}
