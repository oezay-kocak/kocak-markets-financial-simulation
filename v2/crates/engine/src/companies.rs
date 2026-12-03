//! V1's fresh public-company initialization. No lifecycle, trading or world tick.
use crate::{
    countries::COUNTRIES,
    python_random::{PythonRandom, round_price},
};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeMap};
use std::{
    collections::{BTreeMap, HashSet},
    sync::OnceLock,
};

pub const START_COMPANIES_PER_COUNTRY_SECTOR: usize = 4;
pub const TARGET_COMPANY_COUNT: usize = 1280;
pub const INITIAL_MARKET_CAP: f64 = 1_000_000_000.0;

#[derive(Deserialize)]
pub struct NameParts {
    pub prefix: Vec<String>,
    pub core: Vec<String>,
    pub suffix: Vec<String>,
}
#[derive(Clone, Copy, Deserialize)]
pub struct SectorProfile {
    pub ps: f64,
    pub fcf_margin: f64,
    pub dividend_yield: f64,
}
#[derive(Deserialize)]
pub struct CompanyCatalog {
    pub sectors: Vec<String>,
    pub style_name_parts: BTreeMap<String, NameParts>,
    pub sector_terms: BTreeMap<String, Vec<String>>,
    pub profiles: BTreeMap<String, SectorProfile>,
    pub default_profile: SectorProfile,
    pub sector_outputs: BTreeMap<String, Vec<String>>,
    pub output_names: BTreeMap<String, String>,
    pub commodity_codes: HashSet<String>,
}

pub fn catalog() -> &'static CompanyCatalog {
    static DATA: OnceLock<CompanyCatalog> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/v1-company-catalog.json"))
            .expect("Checked V1 company catalog")
    })
}

/// Ordered like Python's dict; repeated production codes replace values in place.
#[derive(Clone, Debug)]
pub struct OutputMix(pub Vec<(String, f64)>);
impl Serialize for OutputMix {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (code, share) in &self.0 {
            map.serialize_entry(code, share)?;
        }
        map.end()
    }
}
impl<'de> Deserialize<'de> for OutputMix {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = OutputMix;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an ordered numeric map")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> Result<Self::Value, M::Error> {
                let mut entries = vec![];
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(OutputMix(entries))
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct ProductionAssignment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity_per_revenue: Option<f64>,
    pub output_mix: OutputMix,
    pub production_role: String,
    pub specialization: String,
    pub specialization_name: String,
    pub production_capacity: f64,
    pub capacity_utilization: f64,
}
impl Serialize for ProductionAssignment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(8+usize::from(self.capacity_per_revenue.is_some())))?;
        map.serialize_entry("output_mix", &self.output_mix)?;
        // V1's cache is an alias. Serialize the same mix without storing a second authority.
        map.serialize_entry("_output_mix_normalized", &self.output_mix)?;
        map.serialize_entry("_output_mix_version", &2)?;
        map.serialize_entry("production_role", &self.production_role)?;
        map.serialize_entry("specialization", &self.specialization)?;
        map.serialize_entry("specialization_name", &self.specialization_name)?;
        map.serialize_entry("production_capacity", &self.production_capacity)?;
        map.serialize_entry("capacity_utilization", &self.capacity_utilization)?;
        if let Some(v)=self.capacity_per_revenue {map.serialize_entry("capacity_per_revenue",&v)?;}
        map.end()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Company {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub sales:Option<crate::company_sales::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub funded:Option<crate::funded_companies::State>,
    #[serde(default,flatten)]
    pub coarse:Option<crate::prehistory::CoarseCompany>,
    #[serde(flatten)]
    pub live: Option<crate::daily_types::LiveMarket>,
    #[serde(flatten)]
    pub report: Option<crate::daily_types::CompanyReport>,
    #[serde(flatten)]
    pub hedge: Option<crate::real_state::HedgeData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sector_code: Option<String>,
    #[serde(flatten)]
    pub activity: Option<crate::shared_state::Shared<crate::real_state::CompanyActivity>>,
    #[serde(flatten)]
    pub psychology: Option<crate::real_state::Psychology>,
    pub name: String,
    pub land: String,
    pub branche: String,
    pub kurs: f64,
    pub historie: Vec<crate::daily_types::PricePoint>,
    pub news_momentum: f64,
    pub aenderung: f64,
    pub aktien_anzahl: f64,
    pub market_cap: f64,
    pub long_interest: f64,
    pub short_interest: f64,
    pub open_interest: f64,
    pub open_interest_history: Vec<(f64, f64)>,
    pub eps: f64,
    pub prognose_target: f64,
    pub rating: String,
    pub cash_reserves: f64,
    pub debt: f64,
    pub debt_to_market_cap: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refinancing_momentum: Option<f64>,
    pub credit_rating_pressure: f64,
    pub distress_months: u32,
    pub rating_migrations: u32,
    pub status: String,
    pub founded: String,
    pub revenue: f64,
    pub previous_revenue: f64,
    pub previous_revenue_growth: f64,
    pub revenue_growth: f64,
    pub free_cash_flow: f64,
    pub previous_free_cash_flow: f64,
    pub fcf_margin: f64,
    pub previous_fcf_margin: f64,
    pub dividend_yield: f64,
    pub previous_dividend_yield: f64,
    pub previous_eps: f64,
    pub operating_health: f64,
    pub fundamental_repricing_remaining: f64,
    pub fundamental_repricing_days: u32,
    #[serde(flatten)]
    pub production: ProductionAssignment,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ListedCompany {
    pub ticker: String,
    pub asset: Company,
}

pub fn stable_unit_interval(text: &str) -> f64 {
    let value = text
        .chars()
        .fold(0_u32, |value, c| (value * 131 + c as u32) % 10_000);
    value as f64 / 10_000.0
}

fn assign_production(
    name: &str,
    country: &str,
    sector: &str,
    hint: usize,
    revenue: f64,
    margin: f64,
) -> ProductionAssignment {
    let data = catalog();
    let fallback = vec!["SDIG".to_owned()];
    let outputs = data
        .sector_outputs
        .get(sector)
        .filter(|rows| !rows.is_empty())
        .unwrap_or(&fallback);
    let offset = (stable_unit_interval(&format!("{country}:{sector}:offset"))
        * outputs.len() as f64) as usize;
    let primary = (offset + hint) % outputs.len();
    let initial_specialization = &outputs[primary];
    let mut mix: Vec<(String, f64)> = Vec::new();
    let mut insert = |index: usize, weight: f64| {
        let code = &outputs[index % outputs.len()];
        if let Some(pair) = mix.iter_mut().find(|p| &p.0 == code) {
            pair.1 = weight;
        } else {
            mix.push((code.clone(), weight));
        }
    };
    if outputs.len() == 1 {
        insert(primary, 1.0);
    } else {
        insert(
            primary,
            0.58 + stable_unit_interval(&format!("{country}:{sector}:{name}:concentration")) * 0.24,
        );
        insert(
            primary + 4,
            0.12 + stable_unit_interval(&format!("{name}:secondary_weight")) * 0.15,
        );
        insert(
            primary + 8,
            0.05 + stable_unit_interval(&format!("{name}:tertiary_weight")) * 0.08,
        );
        if stable_unit_interval(&format!("{name}:wide_mix")) > 0.36 {
            insert(
                primary + 12,
                0.03 + stable_unit_interval(&format!("{name}:quaternary_weight")) * 0.06,
            );
        }
    }
    let total: f64 = mix.iter().map(|p| p.1).sum();
    for pair in &mut mix {
        pair.1 /= total;
    }
    let mut best = &mix[0];
    for pair in &mix[1..] {
        if pair.1 > best.1 {
            best = pair;
        }
    }
    let specialization = best.0.clone();
    let base = 12.0_f64.max((revenue.max(1.0).sqrt() / 95.0) * (1.0 + margin.clamp(-0.35, 0.45)));
    ProductionAssignment {
        capacity_per_revenue: None,
        output_mix: OutputMix(mix),
        production_role: if data.commodity_codes.contains(initial_specialization) {
            "extractor"
        } else {
            "processor"
        }
        .into(),
        specialization_name: data
            .output_names
            .get(&specialization)
            .cloned()
            .unwrap_or_else(|| specialization.clone()),
        specialization,
        production_capacity: 8.0_f64.max(base * 0.75 + base * 0.25),
        capacity_utilization: 0.0,
    }
}

fn short_name(rng: &mut PythonRandom, parts: &NameParts, terms: &[String]) -> String {
    // Python eagerly evaluates all six alternatives, not just the chosen one.
    let variants = [
        vec![rng.choose(&parts.prefix).clone()],
        vec![rng.choose(&parts.core).clone()],
        vec![rng.choose(&parts.prefix).clone(), rng.choose(terms).clone()],
        vec![rng.choose(&parts.core).clone(), rng.choose(terms).clone()],
        vec![
            rng.choose(&parts.prefix).clone(),
            rng.choose(&parts.suffix).clone(),
        ],
        vec![
            rng.choose(&parts.core).clone(),
            rng.choose(&parts.suffix).clone(),
        ],
    ];
    rng.choose(&variants).join(" ")
}

fn company_name(
    rng: &mut PythonRandom,
    country: &str,
    sector: &str,
    used: &HashSet<String>,
) -> String {
    if let Some(name)=crate::company_names::generate(rng,country,sector,used){return name;}
    let data = catalog();
    let style = crate::countries::definition(country)
        .map(|c| c.style)
        .unwrap_or("american");
    let parts = data
        .style_name_parts
        .get(style)
        .unwrap_or(&data.style_name_parts["american"]);
    let fallback = vec!["Industries".into()];
    let terms = data.sector_terms.get(sector).unwrap_or(&fallback);
    for _ in 0..100 {
        let name = short_name(rng, parts, terms);
        if !used.contains(&name) {
            return name;
        }
    }
    let prefix = rng.choose(&parts.prefix).clone();
    let number = rng.randint(100, 999);
    format!("{prefix}{number} {}", rng.choose(terms))
}

fn fit_ticker(value: &str) -> String {
    let clean: String = value
        .to_uppercase()
        .chars()
        .filter(char::is_ascii_uppercase)
        .collect();
    if clean.len() >= 3 {
        clean.chars().take(5).collect()
    } else {
        (clean + "XXX").chars().take(3).collect()
    }
}

pub fn ticker_candidates(name: &str) -> Vec<String> {
    let words: Vec<String> = name
        .split_whitespace()
        .map(|w| {
            w.to_uppercase()
                .chars()
                .filter(char::is_ascii_uppercase)
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect();
    let Some(base) = words.first() else {
        return Vec::new();
    };
    let mut candidates = vec![fit_ticker(base)];
    if let Some(second) = words.get(1) {
        let b = |n| &base[..base.len().min(n)];
        let s = |n| &second[..second.len().min(n)];
        candidates.extend([
            fit_ticker(&format!("{}{}", b(1), s(4))),
            fit_ticker(&format!("{}{}", b(2), s(3))),
            fit_ticker(&format!("{}{}", b(3), s(2))),
            fit_ticker(&format!("{}{}{}", b(1), s(1), &base[1..base.len().min(4)])),
        ]);
    }
    let joined = words.join("");
    let consonants: String = joined.chars().filter(|c| !"AEIOU".contains(*c)).collect();
    candidates.push(fit_ticker(if consonants.is_empty() {
        &joined
    } else {
        &consonants
    }));
    let mut used = HashSet::new();
    candidates
        .into_iter()
        .filter(|c| !c.is_empty() && used.insert(c.clone()))
        .collect()
}

pub fn unique_ticker(rng: &mut PythonRandom, existing: &HashSet<String>, name: &str) -> String {
    for candidate in ticker_candidates(name) {
        if !existing.contains(&candidate) {
            return candidate;
        }
    }
    for _ in 0..1000 {
        let length = rng.randint(3, 5);
        let ticker: String = (0..length)
            .map(|_| (b'A' + rng.randbelow(26) as u8) as char)
            .collect();
        if !existing.contains(&ticker) {
            return ticker;
        }
    }
    format!("X{:04}", existing.len())
}

pub(crate) fn spawn(
    rng: &mut PythonRandom,
    country: &str,
    sector: &str,
    names: &HashSet<String>,
    tickers: &HashSet<String>,
    index: usize,
    date: &str,
    initial_cap: Option<f64>,
) -> ListedCompany {
    let name = company_name(rng, country, sector, names);
    let ticker = unique_ticker(rng, tickers, &name);
    let price = round_price(rng.uniform(18.0, 145.0));
    let shares = initial_cap.unwrap_or(INITIAL_MARKET_CAP) / price;
    let cap = initial_cap.unwrap_or(price * shares);
    let mut eps = 0.1_f64.max(price / rng.uniform(14.0, 28.0));
    let rating = rng
        .choose(&["A-", "BBB+", "BBB", "BBB-", "BB+"])
        .to_string();
    let cash = cap * rng.uniform(0.04, 0.22);
    let debt = cap * rng.uniform(0.05, 0.45);
    let profile = catalog()
        .profiles
        .get(sector)
        .copied()
        .unwrap_or(catalog().default_profile);
    let revenue = cap / profile.ps;
    let fcf = revenue * profile.fcf_margin;
    if initial_cap.is_some() {
        eps = 0.1_f64.max(fcf / shares);
    }
    let production = assign_production(&name, country, sector, index, revenue, profile.fcf_margin);
    ListedCompany {
        ticker,
        asset: Company {
            coarse:None,
            live: None,
            report: None,
            hedge: None,
            funded:None, sales:None,
            sector_code: None,
            activity: None,
            psychology: None,
            name,
            land: country.into(),
            branche: sector.into(),
            kurs: price,
            historie: vec![(price, date.into(), "IPO".into()).into()],
            news_momentum: 0.0,
            aenderung: 0.0,
            aktien_anzahl: shares,
            market_cap: cap,
            long_interest: cap * 0.020,
            short_interest: cap * 0.016,
            open_interest: cap * 0.036,
            open_interest_history: Vec::new(),
            eps,
            prognose_target: price,
            rating,
            cash_reserves: cash,
            debt,
            debt_to_market_cap: debt / cap.max(1.0),
            refinancing_momentum: None,
            credit_rating_pressure: 0.0,
            distress_months: 0,
            rating_migrations: 0,
            status: "active".into(),
            founded: date.into(),
            revenue,
            previous_revenue: revenue,
            previous_revenue_growth: 0.0,
            revenue_growth: 0.0,
            free_cash_flow: fcf,
            previous_free_cash_flow: fcf,
            fcf_margin: profile.fcf_margin,
            previous_fcf_margin: profile.fcf_margin,
            dividend_yield: profile.dividend_yield,
            previous_dividend_yield: profile.dividend_yield,
            previous_eps: eps,
            operating_health: 0.0,
            fundamental_repricing_remaining: 0.0,
            fundamental_repricing_days: 0,
            production,
        },
    }
}

/// Same first phase as V1 ensure_company_universe(reset=True); RNG remains available
/// to the eventual world initializer, so later phases can preserve consumption order.
pub fn initialize_companies(rng: &mut PythonRandom, date: &str) -> Vec<ListedCompany> {
    initialize_companies_with_roots(rng,date,None)
}
pub fn initialize_companies_with_roots(rng:&mut PythonRandom,date:&str,roots:Option<&crate::heterogeneous::Roots>)->Vec<ListedCompany> {
    let mut companies = Vec::with_capacity(TARGET_COMPANY_COUNT);
    let (mut names, mut tickers) = (HashSet::new(), HashSet::new());
    for country in &COUNTRIES {
        for sector in &catalog().sectors {
            for slot in 0..START_COMPANIES_PER_COUNTRY_SECTOR {
                let company = spawn(
                    rng,
                    country.name,
                    sector,
                    &names,
                    &tickers,
                    companies.len(),
                    date,
                    roots.map(|r|r.cap(country.name,sector,slot)),
                );
                names.insert(company.asset.name.clone());
                tickers.insert(company.ticker.clone());
                companies.push(company);
            }
        }
    }
    // V1 realigns all tickers after filling the universe. Random fallback draws
    // must happen a second time if the deterministic name candidates are full.
    tickers.clear();
    for company in &mut companies {
        company.ticker = unique_ticker(rng, &tickers, &company.asset.name);
        tickers.insert(company.ticker.clone());
    }
    companies
}

#[cfg(test)]
mod tests {
    use super::*;
    mod reference_compare {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/v1_compare.rs"
        ));
    }

    #[test]
    fn explicit_v1_start_caps_preserve_eps_fundamentals_and_capacity() {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/v1-company-caps.json")).unwrap();
        for case in data["cases"].as_array().unwrap() {
            let mut rng = PythonRandom::new(case["seed"].as_i64().unwrap());
            let company = spawn(
                &mut rng,
                case["country"].as_str().unwrap(),
                case["sector"].as_str().unwrap(),
                &HashSet::new(),
                &HashSet::new(),
                0,
                case["date"].as_str().unwrap(),
                Some(case["cap"].as_f64().unwrap()),
            );
            assert_eq!(company.ticker, case["ticker"].as_str().unwrap());
            reference_compare::compare(
                &serde_json::to_value(company.asset).unwrap(),
                &case["asset"],
                "explicit cap",
            );
        }
    }
}
