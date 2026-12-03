//! Fresh V1 company -> crypto -> index phases, before funds and final startup.
//! This is an in-memory domain boundary, not a complete world or save format.
use crate::{
    companies::{ListedCompany, NameParts},
    python_random::{PythonRandom, round_price},
};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeMap};
use std::{
    collections::{BTreeMap, HashSet},
    sync::OnceLock,
};

pub const TARGET_CRYPTO_COUNT: usize = 32;
pub const START_CHAINS_PER_TASK: usize = 8;
pub const START_INDEX_LEVEL: f64 = 1000.0;

#[derive(Deserialize)]
pub struct CryptoTaskDefinition {
    pub code: String,
    pub label: String,
    pub description: String,
    pub fixed_supply: bool,
    pub base_demand: f64,
}

#[derive(Clone, Deserialize)]
pub struct IndexDefinition {
    pub ticker: String,
    pub name: String,
    pub country: String,
    pub branch: Option<String>,
}

#[derive(Deserialize)]
pub struct MarketCatalog {
    pub tasks: Vec<CryptoTaskDefinition>,
    pub name_parts: BTreeMap<String, NameParts>,
    pub task_metric_keys: BTreeMap<String, Vec<String>>,
    pub service_codes: BTreeMap<String, String>,
    pub indices: Vec<IndexDefinition>,
}

pub fn catalog() -> &'static MarketCatalog {
    static DATA: OnceLock<MarketCatalog> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/v1-market-catalog.json"))
            .expect("Checked V1 market catalog")
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CryptoChain {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub prognose_target:Option<f64>,
    #[serde(flatten)]
    pub live: Option<crate::daily_types::LiveMarket>,
    #[serde(flatten)]
    pub economy: Option<crate::daily_types::CryptoEconomy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gebuehren: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_cap_change: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news_momentum: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub production_capacity: Option<f64>,
    #[serde(flatten)]
    pub psychology: Option<crate::real_state::Psychology>,
    pub name: String,
    pub kurs: f64,
    pub historie: Vec<crate::daily_types::PricePoint>,
    pub aenderung: f64,
    pub task_type: String,
    pub service_code: String,
    pub branche: String,
    pub kategorie: String,
    pub typ: String,
    pub circulating_supply: f64,
    pub previous_circulating_supply: f64,
    pub circulating_supply_change: f64,
    pub network_capacity: f64,
    pub demand: f64,
    pub demand_change: f64,
    pub market_share: f64,
    pub network_utilization: f64,
    pub adoption_score: f64,
    pub netzwerk_aktivitaet: f64,
    pub netzwerk_fees: f64,
    pub transactions: f64,
    pub previous_transactions: f64,
    pub transaction_change: f64,
    pub chain_fees: f64,
    pub previous_chain_fees: f64,
    pub fee_change: f64,
    pub average_fee: f64,
    pub previous_average_fee: f64,
    pub average_fee_change: f64,
    pub inflation_rate: f64,
    pub active_wallets: f64,
    pub previous_active_wallets: f64,
    pub wallet_change: f64,
    pub market_cap: f64,
    pub long_interest: f64,
    pub short_interest: f64,
    pub open_interest: f64,
    pub open_interest_history: Vec<(f64, f64)>,
    /// Only the existing task-specific numeric metrics (and previous/change fields).
    #[serde(flatten)]
    pub task_metrics: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ListedCrypto {
    pub ticker: String,
    pub asset: CryptoChain,
}

/// V1's bounded random ticker search, including the original fallback spelling.
pub fn unique_crypto_ticker(rng: &mut PythonRandom, existing: &HashSet<String>) -> String {
    for _ in 0..500 {
        let length = *rng.choose(&[3, 4, 5]);
        let ticker: String = (0..length)
            .map(|_| *rng.choose(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ") as char)
            .collect();
        if !existing.contains(&ticker) {
            return ticker;
        }
    }
    format!("C{:04}", existing.len() + 1)
}

/// Fresh/reset branch of ensure_crypto_universe; no replacement or delisting.
pub fn initialize_crypto_universe(rng: &mut PythonRandom) -> Vec<ListedCrypto> {
    let data = catalog();
    let mut chains: Vec<ListedCrypto> = Vec::with_capacity(TARGET_CRYPTO_COUNT);
    let mut tickers = HashSet::new();
    while chains.len() < TARGET_CRYPTO_COUNT {
        let task = data
            .tasks
            .iter()
            .min_by_key(|task| {
                (
                    chains
                        .iter()
                        .filter(|chain| chain.asset.task_type == task.code)
                        .count(),
                    task.code.as_str(),
                )
            })
            .expect("V1 task definitions");
        let ticker = unique_crypto_ticker(rng, &tickers);
        let asset = new_crypto(rng, &task.code);
        tickers.insert(ticker.clone());
        chains.push(ListedCrypto { ticker, asset });
    }
    chains
}

/// Preserve original company-book iteration order for subsequent consumers.
pub fn new_crypto(rng: &mut PythonRandom, task_code: &str) -> CryptoChain {
    let data = catalog();
    let task = data.tasks.iter().find(|t| t.code == task_code).unwrap();
    let price = rng.uniform(12.0, 180.0);
    let supply = if task.fixed_supply {
        rng.uniform(5_000_000.0, 50_000_000.0)
    } else {
        rng.uniform(18_000_000.0, 220_000_000.0)
    };
    let capacity = rng.uniform(360.0, 920.0);
    let parts = &data.name_parts[&task.code];
    let name = format!(
        "{}{} {}",
        rng.choose(&parts.prefix),
        rng.choose(&parts.core),
        rng.choose(&parts.suffix)
    );
    let transactions = rng.uniform(35_000.0, 260_000.0);
    let fees = rng.uniform(8_000.0, 95_000.0);
    let wallets = rng.uniform(18_000.0, 160_000.0);
    let demand = task.base_demand / START_CHAINS_PER_TASK as f64;
    let utilization = 0.7_f64;
    let initial_metrics: Vec<(&str, f64)> = match task.code.as_str() {
        "STORE" => vec![("hashrate", capacity.max(1.0) * 0.9)],
        "PAY" => vec![
            ("tps", capacity.max(1.0) * 2.4),
            ("confirmation_time", (4.0 / utilization).max(0.2)),
            ("merchant_adoption", 0.15),
        ],
        "DATA" => vec![
            ("storage_capacity", capacity.max(1.0)),
            ("used_storage", demand.max(1.0)),
            ("price_per_tb", (5.0 * utilization).max(0.1)),
        ],
        "GRID" => vec![
            ("energy_volume", demand.max(1.0)),
            ("smart_meter_nodes", 25_000.0),
            ("grid_capacity", capacity.max(1.0)),
            ("energy_transactions", 40_000.0),
            ("settlement_speed", (6.0 / utilization).max(0.2)),
        ],
        _ => unreachable!("V1 has exactly four crypto tasks"),
    };
    let mut metrics = BTreeMap::new();
    for (key, value) in initial_metrics {
        metrics.insert(key.into(), value);
    }
    for key in &data.task_metric_keys[&task.code] {
        metrics.insert(format!("previous_{key}"), metrics[key]);
        metrics.insert(format!("{key}_change"), 0.0);
    }
    let kurs = round_price(price);
    // Source capitalization uses the unrounded draw, not the displayed price.
    let market_cap = price * supply;
    let average_fee = fees / transactions.max(1.0);
    let asset = CryptoChain {
        prognose_target:None,
        live: None,
        economy: None,
        gebuehren: None,
        market_cap_change: None,
        news_momentum: None,
        production_capacity: None,
        psychology: None,
        name,
        kurs,
        historie: vec![(kurs, "01.01.1990".into(), "".into()).into()],
        aenderung: 0.0,
        task_type: task.code.clone(),
        service_code: data.service_codes[&task.code].clone(),
        branche: task.label.clone(),
        kategorie: task.label.clone(),
        typ: "Crypto Chain".into(),
        circulating_supply: supply,
        previous_circulating_supply: supply,
        circulating_supply_change: 0.0,
        network_capacity: capacity,
        demand,
        demand_change: 0.0,
        market_share: 1.0 / START_CHAINS_PER_TASK as f64,
        network_utilization: utilization,
        adoption_score: 1.0,
        netzwerk_aktivitaet: 0.0,
        netzwerk_fees: 0.0,
        transactions,
        previous_transactions: transactions,
        transaction_change: 0.0,
        chain_fees: fees,
        previous_chain_fees: fees,
        fee_change: 0.0,
        average_fee,
        previous_average_fee: average_fee,
        average_fee_change: 0.0,
        inflation_rate: 0.0,
        active_wallets: wallets,
        previous_active_wallets: wallets,
        wallet_change: 0.0,
        market_cap,
        long_interest: market_cap * 0.035,
        short_interest: market_cap * 0.030,
        open_interest: market_cap * 0.065,
        open_interest_history: vec![],
        task_metrics: metrics,
    };

    asset
}

#[derive(Clone, Debug)]
pub struct IndexConstituents(pub Vec<(String, f64)>);
impl Serialize for IndexConstituents {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (ticker, weight) in &self.0 {
            map.serialize_entry(ticker, weight)?;
        }
        map.end()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EquityIndex {
    #[serde(default,flatten)]
    pub seed_marks:Option<crate::prehistory::SeedPositioning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sector_code: Option<String>,
    pub kurs: f64,
    pub historie: Vec<crate::daily_types::PricePoint>,
    pub aenderung: f64,
    pub name: String,
    pub land: String,
    pub branche: String,
    pub typ: String,
    pub index_type: String,
    pub methodology: String,
    pub base_level: f64,
    pub market_cap: f64,
    pub constituent_count: usize,
    pub constituents: IndexConstituents,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ListedIndex {
    pub ticker: String,
    pub asset: EquityIndex,
}

/// Fresh branch of ensure_index_universe with V1's actual listed-company book.
pub fn initialize_indices(companies: &[ListedCompany]) -> Vec<ListedIndex> {
    indices_from_definitions(companies,&catalog().indices)
}
fn indices_from_definitions(companies:&[ListedCompany], definitions:&[IndexDefinition])->Vec<ListedIndex>{
    definitions
        .iter()
        .map(|definition| {
            let components: Vec<_> = companies
                .iter()
                .filter(|company| {
                    company.asset.land == definition.country
                        && definition
                            .branch
                            .as_ref()
                            .is_none_or(|branch| company.asset.branche == *branch)
                })
                .collect();
            let total: f64 = components
                .iter()
                .map(|company| company.asset.market_cap)
                .sum();
            let constituents = IndexConstituents(
                components
                    .iter()
                    .map(|company| {
                        (
                            company.ticker.clone(),
                            if total != 0.0 {
                                company.asset.market_cap / total
                            } else {
                                0.0
                            },
                        )
                    })
                    .collect(),
            );
            ListedIndex {
                ticker: definition.ticker.clone(),
                asset: EquityIndex {
                seed_marks:None,
                    sector_code: None,
                    kurs: START_INDEX_LEVEL,
                    historie: vec![(START_INDEX_LEVEL, "01.01.1990".into(), "".into()).into()],
                    aenderung: 0.0,
                    name: definition.name.clone(),
                    land: definition.country.clone(),
                    branche: definition
                        .branch
                        .clone()
                        .unwrap_or_else(|| "All Sectors".into()),
                    typ: "Equity Index".into(),
                    index_type: if definition.branch.is_none() {
                        "Country"
                    } else {
                        "Sector"
                    }
                    .into(),
                    methodology: "Market-cap weighted".into(),
                    base_level: START_INDEX_LEVEL,
                    market_cap: total,
                    constituent_count: components.len(),
                    constituents,
                },
            }
        })
        .collect()
}
pub fn initialize_real_indices(
    companies: &[ListedCompany],
    start: &crate::worldstart::WorldStart,
) -> Vec<ListedIndex> {
    let mut defs=vec![];
    for c in crate::countries::real_countries(){
        defs.push(IndexDefinition{ticker:format!("{}X",c.iso),name:format!("{} Composite",c.name),country:c.name.clone(),branch:None});
        for s in &crate::companies::catalog().sectors{
            if companies.iter().any(|v|v.asset.land==c.name&&v.asset.branche==*s){
                defs.push(IndexDefinition{ticker:format!("{}-{}",c.iso,crate::world_catalog::sector_code(s)),name:format!("{} {} Index",c.name,s),country:c.name.clone(),branch:Some(s.clone())});
            }
        }
    }
    let mut indices = indices_from_definitions(companies, &defs);
    if !start.homogeneous {
        let economies: BTreeMap<_, _> = start
            .roots
            .iter()
            .map(|root| (root.country.as_str(), root.economy))
            .collect();
        for index in indices.iter_mut().filter(|index| index.asset.index_type == "Country") {
            let asset = &mut index.asset;
            // A reference economy starts at 1,000 points. The cube root
            // preserves the size ranking within a usable range of quote values.
            let level = START_INDEX_LEVEL * economies[asset.land.as_str()].cbrt();
            asset.base_level = level;
            asset.kurs = level;
            asset.historie[0] = (level, crate::opening::START_DATE_LABEL.into(), String::new()).into();
        }
    }
    indices
}
pub fn ensure_real_sector_index(m:&mut MarketOpening,country:&str,sector:&str,date:&str){
    if m.indices.iter().any(|i|i.asset.land==country&&i.asset.index_type=="Sector"&&i.asset.branche==sector){return;}
    let Some(c)=crate::countries::reference(country)else{return;};
    let d=IndexDefinition{ticker:format!("{}-{}",c.iso,crate::world_catalog::sector_code(sector)),name:format!("{country} {sector} Index"),country:country.into(),branch:Some(sector.into())};
    let mut index=indices_from_definitions(&m.companies,&[d]).pop().unwrap();
    index.asset.historie=vec![(START_INDEX_LEVEL,date.into(),"".into()).into()];m.indices.push(index);
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarketOpening {
    #[serde(deserialize_with="crate::checkpoint::load_company_json")]
    pub companies: Vec<ListedCompany>,
    #[serde(deserialize_with="crate::checkpoint::load_crypto_json")]
    pub cryptos: Vec<ListedCrypto>,
    #[serde(deserialize_with="crate::checkpoint::load_index_json")]
    pub indices: Vec<ListedIndex>,
}

/// Caller retains the same RNG for the next V1 phase; no phase-local reseeding.
pub fn initialize_market_opening(rng: &mut PythonRandom, date: &str) -> MarketOpening {
    initialize_market_with_roots(rng,date,None)
}
pub fn initialize_market_with_roots(rng:&mut PythonRandom,date:&str,roots:Option<&crate::heterogeneous::Roots>)->MarketOpening {
    let companies = crate::companies::initialize_companies_with_roots(rng, date,roots);
    let cryptos = initialize_crypto_universe(rng);
    let indices = initialize_indices(&companies);
    MarketOpening {
        companies,
        cryptos,
        indices,
    }
}

impl<'de> Deserialize<'de> for IndexConstituents {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        crate::companies::OutputMix::deserialize(d).map(|v| Self(v.0))
    }
}
