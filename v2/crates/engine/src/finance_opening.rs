//! Connected V1 opening through the first fund initialization, before derivatives.
use crate::{
    bond_opening::{BondOpening, initialize_bonds},
    fund_opening::{ListedFund, initialize_funds},
    market_opening::MarketOpening,
    opening::{OpeningStocks, START_DATE_LABEL, initialize_opening_stocks},
    python_random::PythonRandom,
};
use chrono::NaiveDate;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct FinanceOpening {
    pub opening: OpeningStocks,
    pub market: MarketOpening,
    pub bonds: BondOpening,
    pub funds: Vec<ListedFund>,
    pub fund_universe_complete: bool,
    pub fund_runtime_cache_dirty: bool,
}
/// Uses one caller-owned RNG; subsequent financial-product initialization continues it.
pub fn initialize_finance_opening(rng: &mut PythonRandom) -> FinanceOpening {
    initialize_finance_with_roots(rng,None)
}
pub fn initialize_finance_with_roots(rng:&mut PythonRandom,roots:Option<&crate::heterogeneous::Roots>)->FinanceOpening {
    let mut opening = initialize_opening_stocks();
    if let Some(roots)=roots {
        for c in &mut opening.countries {c.values=crate::opening::CountryMacro::from_roots(roots.gdp[&c.country],roots.population[&c.country]as f64);}
        opening.macro_history=crate::opening::initial_macro_history(&opening.countries);
    }
    let mut market = crate::market_opening::initialize_market_with_roots(rng, START_DATE_LABEL,roots);
    let bonds = initialize_bonds(
        rng,
        &mut market.companies,
        &mut opening.countries,
        NaiveDate::from_ymd_opt(1990, 1, 1).unwrap(),
    );
    let funds = initialize_funds(rng, &market, &bonds, &opening.commodities);
    FinanceOpening {
        opening,
        market,
        bonds,
        funds,
        fund_universe_complete: true,
        fund_runtime_cache_dirty: true,
    }
}
