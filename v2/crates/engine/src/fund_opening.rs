//! Actual fresh V1 fund mandates, issuers, AUM, holdings and distributions.
use crate::{
    bond_opening::BondOpening,
    companies,
    countries::RESERVE_CURRENCY,
    goods_opening::ListedCommodity,
    market_opening::{self, MarketOpening},
    python_random::PythonRandom,
    ratings::rating_index,
};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeMap};
use std::{
    collections::{BTreeMap, HashSet},
    sync::OnceLock,
};

pub const MINIMUM_AUM: f64 = 18_000_000.0;
#[derive(Deserialize)]
struct FundCatalog {
    world_fund_styles: Vec<String>,
    bond_fund_styles: Vec<String>,
    crypto_group_labels: Vec<(String, String)>,
    commodity_group_labels: BTreeMap<String, String>,
    commodity_groups: Vec<String>,
    investment_grade: HashSet<String>,
}
fn catalog() -> &'static FundCatalog {
    static DATA: OnceLock<FundCatalog> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/v1-finance-catalog.json"))
            .expect("Checked V1 fund catalog")
    })
}
fn is_etf(kind: &str) -> bool {
    matches!(
        kind,
        "ETF" | "Short ETF" | "Leveraged ETF" | "Short Leveraged ETF"
    )
}

#[derive(Clone, Debug, Deserialize)]
pub struct FundSelection {
    pub fund_type: String,
    pub strategy: String,
    pub ziel: String,
    pub branche: String,
    #[serde(default)]
    pub tracked_index: Option<String>,
}
#[derive(Clone)]
struct Mandate {
    key: String,
    selection: FundSelection,
    country: Option<String>,
    suffix: String,
    target_aum: f64,
    leverage: f64,
    rebalance: bool,
}
fn mandate(
    key: String,
    kind: &str,
    strategy: String,
    country: Option<String>,
    exposure: String,
    tracked_index: Option<String>,
    suffix: String,
    target_aum: f64,
    rebalance: bool,
) -> Mandate {
    Mandate {
        key,
        selection: FundSelection {
            fund_type: kind.into(),
            strategy,
            ziel: country.clone().unwrap_or_else(|| RESERVE_CURRENCY.into()),
            branche: exposure,
            tracked_index,
        },
        country,
        suffix,
        target_aum,
        leverage: 1.0,
        rebalance,
    }
}

fn target_mandates(market: &MarketOpening, commodities: &[ListedCommodity], fx:Option<&BTreeMap<String,f64>>) -> Vec<Mandate> {
    let mut result = vec![];
    let data = catalog();
    let sectors = &companies::catalog().sectors;
    let index_definitions:Vec<_>=market.indices.iter().map(|i|market_opening::IndexDefinition{ticker:i.ticker.clone(),name:i.asset.name.clone(),country:i.asset.land.clone(),branch:if i.asset.index_type=="Country"{None}else{Some(i.asset.branche.clone())}}).collect();
    let country_definitions=crate::countries::for_market(market);
    let global_cap = market
        .companies
        .iter()
        .map(|c| c.asset.market_cap * fx.map_or(1.,|fx|crate::investor_market::currency_strength(fx,&c.asset.land)))
        .sum::<f64>()
        .max(1.0);
    for (position, country) in country_definitions.iter().enumerate() {
        let country_cap: f64 = market
            .companies
            .iter()
            .filter(|c| c.asset.land == country.name)
            .map(|c| c.asset.market_cap)
            .sum();
        let target = |share: f64| (country_cap * share).max(MINIMUM_AUM * 2.0);
        let country_index = index_definitions
            .iter()
            .find(|i| i.country == country.name && i.branch.is_none())
            .expect("V1 country index");
        result.push(mandate(
            format!("COUNTRY:{}", country.name),
            "Country Fund",
            "Country Equity".into(),
            Some(country.name.into()),
            "Global".into(),
            None,
            format!("{} Equity Fund", country.name),
            target(0.018),
            true,
        ));
        result.push(mandate(
            format!("ETF:COUNTRY:{}", country.name),
            "ETF",
            "Country Index ETF".into(),
            Some(country.name.into()),
            "Global".into(),
            Some(country_index.ticker.clone()),
            format!("{} Composite ETF", country.name),
            target(0.012),
            false,
        ));
        for offset in 0..4 {
            let branch = &sectors[(position % sectors.len() + offset) % sectors.len()];
            let Some(definition) = index_definitions
                .iter()
                .find(|i| i.country == country.name && i.branch.as_ref() == Some(branch))
                 else {continue;};
            let label = definition
                .name
                .strip_prefix(&format!("{} ", country.name))
                .unwrap()
                .strip_suffix(" Index")
                .unwrap();
            result.push(mandate(
                format!("SECTOR:{}:{branch}", country.name),
                "Sector Fund",
                "Country Sector".into(),
                Some(country.name.into()),
                branch.clone(),
                None,
                format!("{} {label} Fund", country.name),
                target(0.006),
                true,
            ));
        }
        for offset in 0..3 {
            let branch = &sectors[(position % sectors.len() + offset) % sectors.len()];
            let Some(definition) = index_definitions
                .iter()
                .find(|i| i.country == country.name && i.branch.as_ref() == Some(branch))
                 else {continue;};
            let label = definition
                .name
                .strip_prefix(&format!("{} ", country.name))
                .unwrap()
                .strip_suffix(" Index")
                .unwrap();
            result.push(mandate(
                format!("ETF:SECTOR:{}:{branch}", country.name),
                "ETF",
                "Sector Index ETF".into(),
                Some(country.name.into()),
                branch.clone(),
                Some(definition.ticker.clone()),
                format!("{} {label} ETF", country.name),
                target(0.004),
                false,
            ));
        }
    }
    for branch in sectors {
        let definition = index_definitions
            .iter()
            .find(|i| i.branch.as_ref() == Some(branch))
            .unwrap();
        let label = definition
            .name
            .strip_prefix(&format!("{} ", definition.country))
            .unwrap()
            .strip_suffix(" Index")
            .unwrap();
        result.push(mandate(
            format!("GLOBAL_SECTOR:{branch}"),
            "Global Sector Fund",
            "Global Sector".into(),
            None,
            branch.clone(),
            None,
            format!("{label} Global Fund"),
            global_cap * 0.004,
            true,
        ));
    }
    for style in &data.world_fund_styles {
        result.push(mandate(
            format!("WORLD:{style}"),
            "World Fund",
            format!("Global {style}"),
            None,
            style.clone(),
            None,
            format!("Global {style} Fund"),
            global_cap * 0.011,
            true,
        ));
    }
    for style in &data.bond_fund_styles {
        result.push(mandate(
            format!("BOND:{style}"),
            "Bond Fund",
            style.clone(),
            None,
            style.clone(),
            None,
            format!("{style} Fund"),
            (global_cap * 0.006).max(200_000_000.0),
            true,
        ));
    }
    for group in &data.commodity_groups {
        let cap = commodities
            .iter()
            .filter(|c| c.asset.kategorie == *group)
            .map(|c| c.asset.market_cap)
            .sum::<f64>()
            .max(1.0);
        let label = data.commodity_group_labels.get(group).unwrap_or(group);
        result.push(mandate(
            format!("COMMODITY:{group}"),
            "Commodity Fund",
            "Commodity Basket".into(),
            None,
            group.clone(),
            None,
            format!("{label} Fund"),
            cap * 0.018,
            true,
        ));
    }
    for (task, label) in &data.crypto_group_labels {
        let cap = market
            .cryptos
            .iter()
            .filter(|c| c.asset.task_type == *task)
            .map(|c| c.asset.market_cap)
            .sum::<f64>()
            .max(1.0);
        result.push(mandate(
            format!("CRYPTO:{task}"),
            "Crypto Fund",
            label.clone(),
            None,
            task.clone(),
            None,
            format!("{label} Fund"),
            cap * 0.030,
            true,
        ));
    }
    let count = (result.len() / 4).max(1);
    let variants = [
        ("SHORT", "Short ETF", -1.0, "Short"),
        ("LEV2", "Leveraged ETF", 2.0, "2x"),
        ("SLEV2", "Short Leveraged ETF", -2.0, "-2x"),
    ];
    let extras: Vec<_> = result
        .iter()
        .filter(|m| m.selection.fund_type == "ETF" && m.selection.tracked_index.is_some())
        .take(count)
        .enumerate()
        .map(|(i, m)| {
            let (key, kind, leverage, label) = variants[i % variants.len()];
            let mut clone = m.clone();
            clone.key = format!("{key}:{}", m.key);
            clone.selection.fund_type = kind.into();
            clone.selection.strategy = format!("{label} {}", m.selection.strategy);
            clone.suffix = format!("{label} {}", m.suffix);
            clone.leverage = leverage;
            clone.target_aum *= 0.22;
            clone.rebalance = false;
            clone
        })
        .collect();
    result.extend(extras);
    result
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FundHolding {
    pub ticker: String,
    pub asset_type: String,
    pub weight: f64,
}
#[derive(Clone, Debug)]
pub struct FundHoldings {
    pub entries: Vec<FundHolding>,
}
impl FundHoldings {
    pub(crate) fn totals(&self) -> BTreeMap<&'static str, f64> {
        let mut totals = BTreeMap::from([
            ("equity", 0.0),
            ("bond", 0.0),
            ("commodity", 0.0),
            ("crypto", 0.0),
        ]);
        for h in &self.entries {
            let key = match h.asset_type.as_str() {
                "Stock" | "Index" => "equity",
                "Bond" => "bond",
                "Commodity" => "commodity",
                "Crypto" => "crypto",
                _ => continue,
            };
            *totals.get_mut(key).unwrap() += h.weight;
        }
        totals
    }
}
impl Serialize for FundHoldings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let compiled: Vec<_> = self
            .entries
            .iter()
            .map(|h| (&h.asset_type, &h.ticker, h.weight))
            .collect();
        let income: Vec<_> = compiled
            .iter()
            .filter(|h| matches!(h.0.as_str(), "Stock" | "Bond"))
            .collect();
        let mut map = serializer.serialize_map(Some(4))?;
        map.serialize_entry("underlyings", &self.entries)?;
        map.serialize_entry("_compiled_underlyings", &compiled)?;
        map.serialize_entry("_compiled_income_underlyings", &income)?;
        map.serialize_entry("_compiled_allocation_totals", &self.totals())?;
        map.end()
    }
}

/// V1 stable score sorting: ties keep original book order.
pub fn select_underlyings(
    market: &MarketOpening,
    bonds: &BondOpening,
    commodities: &[ListedCommodity],
    selection: &FundSelection,
) -> Vec<FundHolding> {
    select_underlyings_in_currency(market,bonds,commodities,selection,None)
}
pub(crate) fn select_underlyings_in_currency(
    market: &MarketOpening, bonds: &BondOpening, commodities: &[ListedCommodity], selection: &FundSelection,
    fx: Option<&BTreeMap<String,f64>>,
) -> Vec<FundHolding> {
    let strength=|currency:&str|fx.map_or(1.,|fx|crate::investor_market::currency_strength(fx,currency));
    let kind = selection.fund_type.as_str();
    if is_etf(kind) {
        return selection
            .tracked_index
            .as_ref()
            .filter(|t| market.indices.iter().any(|i| i.ticker == **t))
            .map(|ticker| {
                vec![FundHolding {
                    ticker: ticker.clone(),
                    asset_type: "Index".into(),
                    weight: 1.0,
                }]
            })
            .unwrap_or_default();
    }
    if matches!(
        kind,
        "Country Fund" | "Sector Fund" | "Global Sector Fund" | "World Fund"
    ) {
        let mut scored: Vec<_> = market
            .companies
            .iter()
            .filter(|c| {
                (!matches!(kind, "Country Fund" | "Sector Fund") || c.asset.land == selection.ziel)
                    && (!matches!(kind, "Sector Fund" | "Global Sector Fund")
                        || c.asset.branche == selection.branche)
            })
            .map(|c| {
                let a = &c.asset;
                let cap = a.market_cap * strength(&a.land);
                let strategy = &selection.strategy;
                let score = if strategy.contains("Small Cap") {
                    1.0 / cap.max(1.0)
                } else if strategy.contains("Growth") {
                    (a.revenue_growth + 0.12).max(0.05)
                } else if strategy.contains("Dividend") {
                    (a.dividend_yield + 0.02).max(0.03)
                } else if strategy.contains("Value") {
                    cap.max(1.0)
                        * (1.0 - rating_index(Some(&a.rating)) as f64 / 22.0).max(0.15)
                } else {
                    cap.max(1.0)
                };
                (c.ticker.clone(), score)
            })
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.truncate(35.min(8.max(scored.len())));
        return weighted("Stock", scored);
    }
    if kind == "Bond Fund" {
        let style = selection.strategy.as_str();
        let mut scored: Vec<_> = bonds
            .bonds
            .iter()
            .filter(|b| {
                !(style == "Government Bond" && b.issuer_type != "Government"
                    || style == "Corporate Bond" && b.issuer_type != "Corporate"
                    || style == "Investment Grade"
                        && !catalog()
                            .investment_grade
                            .contains(crate::ratings::normalize_rating(Some(&b.rating)))
                    || style == "High Yield" && b.yield_to_maturity < 0.055
                    || style == "Short Duration" && b.duration >= 5.0
                    || style == "Long Duration" && b.duration <= 15.0)
            })
            .map(|b| (b.symbol.clone(), b.yield_to_maturity.max(0.01) * b.price * strength(&b.region)))
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.truncate(80);
        return weighted("Bond", scored);
    }
    let (asset_type, scored) = if kind == "Commodity Fund" {
        (
            "Commodity",
            commodities
                .iter()
                .filter(|c| c.asset.kategorie == selection.branche)
                .map(|c| (c.ticker.clone(), c.asset.market_cap))
                .collect::<Vec<_>>(),
        )
    } else if kind == "Crypto Fund" {
        (
            "Crypto",
            market
                .cryptos
                .iter()
                .filter(|c| c.asset.task_type == selection.branche)
                .map(|c| (c.ticker.clone(), c.asset.market_cap))
                .collect::<Vec<_>>(),
        )
    } else {
        return vec![];
    };
    let total: f64 = scored.iter().map(|(_, cap)| cap.max(0.0)).sum();
    if total <= 0.0 {
        return vec![];
    }
    scored
        .into_iter()
        .map(|(ticker, cap)| FundHolding {
            ticker,
            asset_type: asset_type.into(),
            weight: cap / total,
        })
        .collect()
}
fn weighted(kind: &str, scored: Vec<(String, f64)>) -> Vec<FundHolding> {
    let total: f64 = scored.iter().map(|(_, score)| score).sum();
    if total == 0.0 {
        return vec![];
    }
    scored
        .into_iter()
        .filter(|(t, _)| !t.is_empty())
        .map(|(ticker, score)| FundHolding {
            ticker,
            asset_type: kind.into(),
            weight: score / total,
        })
        .collect()
}

pub fn unique_fund_ticker(
    kind: &str,
    issuer: &str,
    mandate_key: &str,
    occupied: &HashSet<String>,
) -> String {
    let prefix = if is_etf(kind) { 'E' } else { 'F' };
    let base: String = format!("{prefix}{issuer}{mandate_key}")
        .chars()
        .filter(char::is_ascii_uppercase)
        .take(5)
        .collect();
    let mut candidate = base.clone();
    let mut counter = 1;
    while occupied.contains(&candidate) {
        let suffix = counter.to_string();
        candidate = format!(
            "{}{}",
            &base[..5_usize.saturating_sub(suffix.len()).max(1).min(base.len())],
            suffix
        );
        counter += 1;
    }
    candidate
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fund {
    #[serde(default,flatten)]
    pub seed_marks:Option<crate::prehistory::SeedPositioning>,
    #[serde(flatten)]
    pub live: Option<crate::daily_types::FundLive>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_code: Option<String>,
    pub name: String,
    pub kurs: f64,
    pub historie: Vec<crate::daily_types::PricePoint>,
    pub aenderung: f64,
    pub market_cap: f64,
    pub aum: f64,
    pub aum_change: f64,
    pub aum_history: Vec<(f64, String, String)>,
    pub typ: String,
    pub fund_type: String,
    pub strategy: String,
    pub leverage: f64,
    pub mandate_key: String,
    pub issuer: String,
    pub issuer_bank: String,
    pub ziel: String,
    pub land: String,
    pub branche: String,
    pub tracked_index: Option<String>,
    pub target_aum: f64,
    pub inception_date: String,
    pub fund_age_months: i32,
    pub last_rebalance_month: i32,
    pub rebalance_quarterly: bool,
    pub expense_ratio: f64,
    pub distribution_yield: f64,
    pub performance_1m: f64,
    pub performance_6m: f64,
    pub performance_1y: f64,
    pub performance_all: f64,
    pub cash_allocation: f64,
    pub equity_allocation: f64,
    pub bond_allocation: f64,
    pub commodity_allocation: f64,
    pub crypto_allocation: f64,
    #[serde(flatten)]
    pub holdings: FundHoldings,
    #[serde(rename = "_allocations_dirty")]
    pub allocations_dirty: bool,
    #[serde(rename = "_distribution_yield_dirty")]
    pub distribution_yield_dirty: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ListedFund {
    pub ticker: String,
    pub asset: Fund,
}

/// Fresh/reset branch only; never updates returns or moves underlying prices.
pub fn initialize_funds(
    rng: &mut PythonRandom,
    market: &MarketOpening,
    bonds: &BondOpening,
    commodities: &[ListedCommodity],
) -> Vec<ListedFund> {
    initialize_missing_funds(
        rng,
        market,
        bonds,
        commodities,
        &[],
        chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap(),
        None,
    )
}
pub(crate) fn initialize_missing_funds(
    rng: &mut PythonRandom,
    market: &MarketOpening,
    bonds: &BondOpening,
    commodities: &[ListedCommodity],
    existing: &[ListedFund],
    date: chrono::NaiveDate,
    fx: Option<&BTreeMap<String,f64>>,
) -> Vec<ListedFund> {
    use chrono::Datelike;
    let mut result = vec![];
    let mut occupied: HashSet<_> = market
        .companies
        .iter()
        .map(|c| c.ticker.clone())
        .chain(market.cryptos.iter().map(|c| c.ticker.clone()))
        .chain(market.indices.iter().map(|c| c.ticker.clone()))
        .chain(commodities.iter().map(|c| c.ticker.clone()))
        .collect();
    occupied.extend(existing.iter().map(|r| r.ticker.clone()));
    let banks: Vec<_> = market
        .companies
        .iter()
        .filter(|c| c.asset.branche == "Finanzen")
        .collect();
    let banks = if banks.is_empty() {
        market.companies.iter().collect()
    } else {
        banks
    };
    for m in target_mandates(market, commodities,fx) {
        if existing.iter().any(|r| r.asset.mandate_key == m.key) {
            continue;
        }
        let local: Vec<_> = banks
            .iter()
            .copied()
            .filter(|c| Some(c.asset.land.as_str()) == m.country.as_deref())
            .collect();
        let pool = if local.is_empty() { &banks } else { &local };
        let (issuer, bank) = if pool.is_empty() {
            ("BANK".to_owned(), "Trust Meridian".to_owned())
        } else {
            let c = *rng.choose(pool);
            (c.ticker.clone(), c.asset.name.clone())
        };
        let ticker = unique_fund_ticker(&m.selection.fund_type, &issuer, &m.key, &occupied);
        let aum = (m.target_aum * rng.uniform(0.35, 0.95)).max(MINIMUM_AUM * 1.5);
        let holdings = FundHoldings {
            entries: select_underlyings_in_currency(market, bonds, commodities, &m.selection,fx),
        };
        let totals = holdings.totals();
        let invested = totals.values().sum::<f64>();
        let denominator = if invested == 0.0 { 1.0 } else { invested };
        let payout = holdings
            .entries
            .iter()
            .map(|h| match h.asset_type.as_str() {
                "Stock" => {
                    h.weight
                        * market
                            .companies
                            .iter()
                            .find(|c| c.ticker == h.ticker)
                            .map_or(0.0, |c| c.asset.dividend_yield)
                }
                "Bond" => h.weight * bonds.get(&h.ticker).map_or(0.0, |b| b.coupon),
                _ => 0.0,
            })
            .sum::<f64>()
            .max(0.0);
        let asset = Fund {
            seed_marks:None,
            live: None,
            group_code: None,
            name: format!("{bank} {}", crate::finance_view::display_text(&m.suffix)).trim().into(),
            kurs: 100.0,
            historie: vec![(100.0, date.format("%d.%m.%Y").to_string(), "".into()).into()],
            aenderung: 0.0,
            market_cap: aum,
            aum,
            aum_change: 0.0,
            aum_history: vec![(aum, date.format("%d.%m.%Y").to_string(), "".into())],
            typ: "Funds and ETFs".into(),
            fund_type: m.selection.fund_type,
            strategy: m.selection.strategy,
            leverage: m.leverage,
            mandate_key: m.key,
            issuer,
            issuer_bank: bank,
            ziel: m.selection.ziel.clone(),
            land: m.selection.ziel,
            branche: m.selection.branche,
            tracked_index: m.selection.tracked_index,
            target_aum: m.target_aum.max(MINIMUM_AUM),
            inception_date: format!("{date}T00:00:00"),
            fund_age_months: 0,
            last_rebalance_month: date.year() * 12 + date.month() as i32,
            rebalance_quarterly: m.rebalance,
            expense_ratio: 0.0,
            distribution_yield: payout,
            performance_1m: 0.0,
            performance_6m: 0.0,
            performance_1y: 0.0,
            performance_all: 0.0,
            cash_allocation: 0.0,
            equity_allocation: totals["equity"] / denominator,
            bond_allocation: totals["bond"] / denominator,
            commodity_allocation: totals["commodity"] / denominator,
            crypto_allocation: totals["crypto"] / denominator,
            holdings,
            allocations_dirty: true,
            distribution_yield_dirty: true,
        };
        occupied.insert(ticker.clone());
        result.push(ListedFund { ticker, asset });
    }
    result
}

impl<'de> Deserialize<'de> for FundHoldings {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Holdings {
            underlyings: Vec<FundHolding>,
        }
        Holdings::deserialize(d).map(|v| Self {
            entries: v.underlyings,
        })
    }
}
