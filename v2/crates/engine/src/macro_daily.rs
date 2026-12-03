//! Existing V1 daily liquidity/expectations and monthly fiscal/policy rules.
use crate::{
    daily::{add_news, date_label, event_countries, event_number},
    opening::CountryMacro,
    python_numeric::sum,
    ratings,
    world_start::GenesisWorld,
};
use chrono::NaiveDate;

fn smooth(current: f64, target: f64, speed: f64) -> f64 {
    current + (target - current) * speed
}

pub(crate) const POLICY_EXPECTATION_SPEED: f64 = 0.018;
pub(crate) const RRP_SPEED: f64 = 0.015;
pub(crate) const TGA_SPEED: f64 = 0.012;

pub(crate) fn policy_expectation_target(inflation: f64, growth: f64) -> f64 {
    (0.035 + (inflation - 0.02) * 1.45 + (growth - 0.015) * 0.45).clamp(0.0, 0.095)
}

pub(crate) fn liquidity_targets(rate: f64, growth: f64) -> (f64, f64) {
    let rrp = 5000.0 + (rate - 0.025).max(0.0) * 180000.0;
    let tga = 3500.0 + (rate - 0.020).max(0.0) * 80000.0 + (-growth).max(0.0) * 45000.0;
    (rrp, tga)
}
pub(crate) fn record(world: &mut GenesisWorld, key: String, value: f64, date: NaiveDate) {
    let label = date_label(date);
    let history = world.finance.opening.macro_history.entry(key).or_default();
    if history.last().is_some_and(|p| p.1 == label) {
        *history.last_mut().unwrap() = (value, label, String::new());
    } else {
        crate::history_buffer::push(history,(value,label,String::new()),520);
    }
    if history.len() > 520 {
        history.drain(..history.len() - 520);
    }
}
pub(crate) fn global_histories(world: &mut GenesisWorld, date: NaiveDate) {
    let label = date_label(date);
    for (key, value) in &world.finance.opening.global_macro {
        if key=="global_gdp_growth" && crate::stable_markets::enabled(world) && crate::stable_markets::global_growth(world).is_none(){continue;}
        let history = world
            .finance
            .opening
            .global_macro_history
            .entry(key.clone())
            .or_default();
        if history.last().is_some_and(|p| p.1 == label) {
            *history.last_mut().unwrap() = (*value, label.clone(), String::new());
        } else {
            crate::history_buffer::push(history,(*value,label.clone(),String::new()),520);
        }
        if history.len() > 520 {
            history.drain(..history.len() - 520);
        }
    }
}
pub fn expectation_report(m:&mut CountryMacro,policy:bool){expectation_report_known(m,policy,true);}

pub(crate) fn macro_report_momentum(growth: f64, inflation: f64, unemployment: f64) -> f64 {
    (growth * 2.8 - inflation.max(0.0) * 1.6 - unemployment * 2.2).clamp(-0.08, 0.08)
}

pub(crate) fn policy_report_momentum(momentum: f64, rate_surprise: f64) -> f64 {
    (momentum - rate_surprise.max(0.0) * 1.8).clamp(-0.08, 0.08)
}

pub(crate) fn expectation_report_known(m: &mut CountryMacro, policy: bool,has_inflation:bool) {
    if crate::aggregate_activity::state(m).is_some() && !policy {
        let has_growth=crate::stable_markets::measured_growth(m).is_some();
        let s=m.activity.as_mut().unwrap().aggregate_activity.as_mut().unwrap();
        if has_inflation {
            s.inflation_driver=0.8*s.inflation_driver+0.2*crate::stable_markets::saturate(m.inflation,0.20);
        }
        let growth=if has_growth{s.growth_driver-m.expected_growth}else{0.};
        let inflation=if has_inflation{s.inflation_driver-m.expected_inflation}else{0.};
        let unemployment=m.arbeitslosigkeit-m.expected_unemployment;
        m.growth_surprise=crate::stable_markets::surprise(growth);
        m.inflation_surprise=crate::stable_markets::surprise(inflation);
        m.unemployment_surprise=crate::stable_markets::surprise(unemployment);
        m.macro_surprise_momentum = macro_report_momentum(m.growth_surprise, m.inflation_surprise, m.unemployment_surprise);
        m.expected_growth=s.growth_driver;m.expected_inflation=s.inflation_driver;
        m.expected_unemployment=smooth(m.expected_unemployment,m.arbeitslosigkeit,0.40);
        return;
    }
    if policy {
        m.rate_surprise = m.zins - m.expected_rate;
        m.macro_surprise_momentum = policy_report_momentum(m.macro_surprise_momentum, m.rate_surprise);
        m.expected_rate = smooth(m.expected_rate, m.zins, 0.65);
    } else {
        let growth = m.bip_prozent - m.expected_growth;
        let inflation = if has_inflation{m.inflation - m.expected_inflation}else{0.};
        let unemployment = m.arbeitslosigkeit - m.expected_unemployment;
        m.growth_surprise = growth;
        m.inflation_surprise = inflation;
        m.unemployment_surprise = unemployment;
        m.macro_surprise_momentum = macro_report_momentum(growth, inflation, unemployment);
        m.expected_growth = smooth(m.expected_growth, m.bip_prozent, 0.45);
        if has_inflation{m.expected_inflation = smooth(m.expected_inflation, m.inflation, 0.45);}
        m.expected_unemployment = smooth(m.expected_unemployment, m.arbeitslosigkeit, 0.40);
    }
}
pub fn daily_expectations(world: &mut GenesisWorld) {
    let event = world.finance.opening.status.aktives_event.clone();
    for c in &mut world.finance.opening.countries {
        let m = &mut c.values;
        let active = event_countries(event.as_ref(), &c.country);
        let drag = if active {
            event_number(event.as_ref(), "bip_makel").min(0.0)
        } else {
            0.0
        };
        let shock = drag.abs();
        if crate::aggregate_activity::state(m).is_none() {
        m.expected_growth = smooth(
            m.expected_growth,
            m.bip_prozent + drag,
            if active { 0.026 } else { 0.010 },
        );
        m.expected_inflation = smooth(
            m.expected_inflation,
            m.inflation + shock * 0.42,
            if active { 0.026 } else { 0.010 },
        );
        }
        m.expected_unemployment = smooth(
            m.expected_unemployment,
            m.arbeitslosigkeit + shock * 0.72,
            if active { 0.020 } else { 0.008 },
        );
        let target = policy_expectation_target(m.expected_inflation, m.expected_growth);
        m.expected_rate = smooth(m.expected_rate, target, POLICY_EXPECTATION_SPEED);
        m.growth_surprise *= 0.92;
        m.inflation_surprise *= 0.92;
        m.unemployment_surprise *= 0.92;
        m.rate_surprise *= 0.92;
        m.macro_surprise_momentum *= 0.90;
    }
}
fn yield_curve(quotes: impl IntoIterator<Item = (f64, f64)>, rate: f64) -> [f64; 4] {
    let tenors = [3.0_f64, 5.0, 10.0];
    let mut values = [rate + 0.003, rate + 0.005, rate + 0.010];
    let mut total = [0.0; 3];
    let mut weight = [0.0; 3];
    let mut has_bonds = false;
    for (years, quoted_yield) in quotes.into_iter().filter(|(_, y)| y.is_finite()) {
        has_bonds = true;
        for (i, tenor) in tenors.into_iter().enumerate() {
            let distance = (years - tenor).abs();
            if years <= 0.0 || distance > 1.75_f64.max(tenor * 0.45) { continue; }
            let w = 1.0 / (0.35 + distance);
            total[i] += quoted_yield * w;
            weight[i] += w;
        }
    }
    if has_bonds {
        for i in 0..3 {
            if weight[i] > 0.0 { values[i] = total[i] / weight[i]; }
        }
    }
    [values[0], values[1], values[2], values[2] - values[0]]
}

fn live_yield_curve(w: &GenesisWorld, rate: f64) -> [f64; 4] {
    yield_curve(w.finance.bonds.bonds.iter().filter(|b| b.issuer_type == "Government" && b.defaulted != Some(true))
        .map(|b| (b.maturity_years, b.yield_to_maturity)), rate)
}

pub(crate) fn project_yield_curve(w: &mut GenesisWorld, modelled: bool) {
    let countries = &w.finance.opening.countries;
    let gdp = sum(countries.iter().map(|c| c.values.bip_abs));
    let rate = sum(countries.iter().map(|c| c.values.zins * (c.values.bip_abs / gdp)));
    let values = if modelled {
        // The same reference maturities as the initial live sovereign book.
        yield_curve(countries.iter().flat_map(|c| [3.0, 10.0, 30.0].map(|tenor|
            (tenor, crate::bond_opening::sovereign_yield(Some(&c.values), &c.values.rating, tenor)))), rate)
    } else { live_yield_curve(w, rate) };
    let keys = crate::global_view::GOVERNMENT_YIELD_KEYS.into_iter().chain([crate::global_view::YIELD_CURVE_KEY]);
    w.finance.opening.global_macro.extend(keys.zip(values).map(|(key, value)| (key.into(), value)));
}

pub(crate) fn global_nonemployment(countries: &[crate::opening::CountryOpening]) -> f64 {
    let (working_age, not_employed) = countries.iter().fold((0.0, 0.0), |(total, inactive), c| {
        let population = c.values.bevoelkerung * 0.65;
        (total + population, inactive + population * c.values.arbeitslosigkeit)
    });
    if working_age > 0.0 { not_employed / working_age } else { 0.0 }
}

/// Deposit balances from the national banking books, in million GD.
pub(crate) fn bank_deposits(finance: &crate::finance_opening::FinanceOpening) -> Option<f64> {
    let mut observed = false;
    let total = sum(finance.opening.countries.iter().filter_map(|c| {
        let sector = c.values.activity.as_ref()?.banking.as_ref()?;
        observed = true;
        let deposits = sum(sector.banks.iter().map(|b| b.deposits))
            + sector.resolution.as_ref().map_or(0.0, |runoff| runoff.deposits);
        Some(deposits * crate::investor_market::currency_strength(&finance.opening.waehrungen_staerke, &c.country))
    })) / 1_000_000.0;
    observed.then_some(total)
}

pub(crate) fn liquidity_reference(finance: &crate::finance_opening::FinanceOpening) -> f64 {
    if finance.opening.worldstart.is_some() {
        (0.93 * sum(finance.opening.countries.iter().map(|c| c.values.bip_abs))).max(1.0)
    } else {
        93_000.0
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct MarketLiquidity {
    mean: f64,
    signal: f64,
}

impl MarketLiquidity {
    fn new(level: f64) -> Self {
        Self { mean: level, signal: 0.0 }
    }

    fn observe(&mut self, level: f64, elapsed_days: f64) {
        let gap = (level - self.mean) / self.mean.abs().max(0.10);
        self.signal = (gap / 0.10).tanh();
        let weight = -(-std::f64::consts::LN_2 * elapsed_days / 90.0).exp_m1();
        self.mean += weight * (level - self.mean);
    }

    pub(crate) fn valid(&self) -> bool {
        self.mean.is_finite() && (-1.0..=1.0).contains(&self.signal)
    }
}

pub(crate) fn observe_market_liquidity(finance: &mut crate::finance_opening::FinanceOpening, elapsed_days: f64) {
    let level = finance.opening.global_macro["net_liquidity"] / liquidity_reference(finance);
    if let Some(start) = &mut finance.opening.worldstart {
        match &mut start.market_liquidity {
            Some(trend) if elapsed_days > 0.0 => trend.observe(level, elapsed_days),
            Some(_) => {}
            None => start.market_liquidity = Some(MarketLiquidity::new(level)),
        }
    }
}

pub fn market_liquidity(finance: &crate::finance_opening::FinanceOpening) -> f64 {
    finance.opening.worldstart.as_ref().and_then(|s| s.market_liquidity.as_ref())
        .map_or(0.0, |trend| trend.signal)
}

// Convert the signed score to the stress model's former daily-impulse scale.
pub(crate) fn liquidity_stress_input(finance: &crate::finance_opening::FinanceOpening) -> f64 {
    0.01 * market_liquidity(finance)
}

#[cfg(test)]
mod liquidity_tests {
    use super::*;

    #[test]
    fn w131_liquidity_is_signed_and_decays_with_a_90_day_half_life() {
        let mut up = MarketLiquidity::new(1.0);
        let mut down = up.clone();
        up.observe(1.1, 1.0);
        down.observe(0.9, 1.0);
        assert!((up.signal - 1.0_f64.tanh()).abs() < 1e-12);
        assert!((up.signal + down.signal).abs() < 1e-12);
        let mut bucket = MarketLiquidity::new(1.0);
        bucket.observe(1.1, 90.0);
        for _ in 1..90 {
            up.observe(1.1, 1.0);
        }
        assert!((up.mean - 1.05).abs() < 1e-12);
        assert!((up.mean - bucket.mean).abs() < 1e-12);
        assert!((0.0..0.5).contains(&up.signal));
        for _ in 0..720 {
            up.observe(1.1, 1.0);
        }
        assert!(up.signal.abs() < 0.002);
    }

    #[test]
    fn w131_publication_does_not_advance_the_trend() {
        let mut world = crate::world_start::initialize_genesis(
            crate::world_config::WorldGenerationConfig::new_world(),
        ).unwrap();
        assert_eq!(market_liquidity(&world.finance), 0.0);
        let reference = liquidity_reference(&world.finance);
        *world.finance.opening.global_macro.get_mut("net_liquidity").unwrap() += reference * 0.1;
        observe_market_liquidity(&mut world.finance, 1.0);
        let before = world.finance.opening.worldstart.as_ref().unwrap().market_liquidity.as_ref().unwrap().clone();
        assert!(before.signal > 0.0);
        public_headlines(&mut world);
        public_headlines(&mut world);
        let after = world.finance.opening.worldstart.as_ref().unwrap().market_liquidity.as_ref().unwrap();
        assert_eq!(before.mean, after.mean);
        assert_eq!(before.signal, after.signal);
        crate::world_start::regime(&mut world.finance);
        assert_eq!(world.finance.opening.global_macro["regime_liquidity_score"], before.signal);
    }
}

fn deposits_for_composite(finance: &mut crate::finance_opening::FinanceOpening, observed: Option<f64>) -> f64 {
    let Some(deposits) = observed else { return finance.opening.global_macro["global_m2"]; };
    let Some(start) = &mut finance.opening.worldstart else { return deposits; };
    if start.deposit_reference.is_none() && deposits > 0.0 {
        start.deposit_reference = Some(deposits);
    }
    // National macro aggregates and bank balances use different scales.
    // Keep the reported deposits in GD and convert only the composite input,
    // using an immutable observation of each world's opening bank books.
    let opening_gdp = sum(start.roots.iter().map(|root| 5000.0 * root.economy));
    start.deposit_reference.map_or(0.0, |reference| deposits / reference * opening_gdp)
}

pub(crate) fn publish_liquidity(finance: &mut crate::finance_opening::FinanceOpening, balances: f64) {
    let observed = bank_deposits(finance);
    let component = deposits_for_composite(finance, observed);
    let m = &mut finance.opening.global_macro;
    if let Some(observed) = observed { m.insert("global_m2".into(), observed); }
    m.insert("central_bank_balance_sheets".into(), balances);
    let net = component + balances - m["rrp"] - m["tga"];
    m.insert("net_liquidity".into(), net);
    update_liquidity_index(finance);
    observe_market_liquidity(finance, 0.0);
}

pub(crate) fn update_liquidity_index(finance: &mut crate::finance_opening::FinanceOpening) {
    let reference = liquidity_reference(finance);
    finance.opening.gli_index = 15420.0 * (finance.opening.global_macro["net_liquidity"] / reference).max(0.0);
}

pub(crate) fn volatility_market_pressure(changes: &[f64], sessions: f64) -> f64 {
    let count = changes.len().max(1) as f64;
    let average = sum(changes.iter().copied()) / count;
    let dispersion = sum(changes.iter().map(|change| (change - average).abs())) / count;
    ((-average).max(0.0) / sessions * 520.0 + dispersion / sessions.sqrt() * 120.0).min(18.0)
}

pub(crate) struct VolatilityInputs {
    pub growth: f64,
    pub inflation: f64,
    pub unemployment: f64,
    pub curve: f64,
    pub surprise: f64,
    pub impulse: f64,
    pub market_pressure: f64,
    pub active_event: bool,
}

impl VolatilityInputs {
    pub(crate) fn target(self) -> f64 {
        let mut stress = 16.0
            + (-self.growth).max(0.0) * 280.0
            + (self.inflation - 0.035).max(0.0) * 180.0
            + (self.unemployment - 0.07).max(0.0) * 150.0
            + (-self.curve).max(0.0) * 260.0
            + (-self.surprise).max(0.0) * 90.0;
        stress -= self.impulse * 220.0;
        stress += self.market_pressure;
        if self.active_event {
            stress += 8.0;
        }
        stress
    }
}

pub fn global(world: &mut GenesisWorld, date: NaiveDate) {
    // ensure_global_macro records current values before today's expectations change.
    global_histories(world, date);
    daily_expectations(world);
    let countries = &world.finance.opening.countries;
    let gdp = sum(countries.iter().map(|c| c.values.bip_abs));
    let weighted = |field: fn(&CountryMacro) -> f64| {
        sum(countries.iter().map(|c| {
            field(&c.values)
                * if gdp > 0.0 {
                    c.values.bip_abs / gdp
                } else {
                    1.0 / countries.len() as f64
                }
        }))
    };
    let rate = weighted(|m| m.zins);
    let published_growth = crate::stable_markets::global_growth(world).unwrap_or_else(|| if crate::stable_markets::enabled(world){world.finance.opening.global_macro.get("global_gdp_growth").copied().unwrap_or(0.)}else{weighted(|m|m.bip_prozent)});
    let growth=weighted(crate::stable_markets::growth);
    let published_inflation=weighted(|m|m.inflation);
    let inflation=weighted(crate::stable_markets::inflation);
    let unemployment = global_nonemployment(countries);
    let bs = sum(countries.iter().map(|c| c.values.balance_sheet));
    let expected_growth = weighted(|m| m.expected_growth);
    let expected_inf = weighted(|m| m.expected_inflation);
    let expected_rate = weighted(|m| m.expected_rate);
    let surprise = weighted(|m| m.macro_surprise_momentum);
    let [y3, y5, y10, curve] = live_yield_curve(world, rate);
    let changes: Vec<f64> = world
        .finance
        .market
        .companies
        .iter()
        .map(|c| c.asset.aenderung / 100.0)
        .chain(
            world
                .finance
                .market
                .cryptos
                .iter()
                .map(|c| c.asset.aenderung / 100.0),
        )
        .chain(
            world
                .finance
                .funds
                .iter()
                .map(|f| f.asset.aenderung / 100.0),
        )
        .chain(
            world
                .finance
                .market
                .indices
                .iter()
                .map(|i| i.asset.aenderung / 100.0),
        )
        .collect();
    let market_pressure = volatility_market_pressure(&changes, 1.0);
    let deposits = bank_deposits(&world.finance);
    let deposit_component = deposits_for_composite(&mut world.finance, deposits);
    let m = &mut world.finance.opening.global_macro;
    let old_vix = m["vix"];
    let m2 = deposits.unwrap_or(m["global_m2"]);
    let (rrp_target, tga_target) = liquidity_targets(rate, growth);
    let rrp =
        (m["rrp"] + (rrp_target - m["rrp"]) * RRP_SPEED + world.rng.uniform(-120.0, 160.0)).max(0.0);
    let tga =
        (m["tga"] + (tga_target - m["tga"]) * TGA_SPEED + world.rng.uniform(-100.0, 140.0)).max(0.0);
    let net = deposit_component + bs - rrp - tga;
    for (key, value) in [
        ("global_m2", m2),
        ("central_bank_balance_sheets", bs),
        ("rrp", rrp),
        ("tga", tga),
        ("avg_3y_yield", y3),
        ("avg_5y_yield", y5),
        ("avg_10y_yield", y10),
        ("yield_curve_3y10y", curve),
        ("global_cpi", published_inflation),
        ("global_gdp_growth", published_growth),
        ("global_unemployment", unemployment),
        ("expected_global_growth", expected_growth),
        ("expected_global_cpi", expected_inf),
        ("expected_avg_policy_rate", expected_rate),
        ("macro_surprise_index", surprise),
        ("net_liquidity", net),
    ] {
        m.insert(key.into(), value);
    }
    update_liquidity_index(&mut world.finance);
    observe_market_liquidity(&mut world.finance, 1.0);
    let stress = VolatilityInputs { growth, inflation, unemployment, curve, surprise,
        impulse: liquidity_stress_input(&world.finance), market_pressure,
        active_event: world.finance.opening.status.aktives_event.is_some() }.target();
    let vix = (old_vix * 0.88 + stress * 0.12 + world.rng.uniform(-0.45, 0.55)).clamp(8.0, 90.0);
    world.finance.opening.global_macro.insert("vix".into(), vix);
    crate::history_buffer::push(&mut world.finance.opening.gli_history, world.finance.opening.gli_index, 520);
    global_histories(world, date);
}

fn fiscal(m: &mut CountryMacro,date:NaiveDate) {
    if crate::sovereign::seen(m,date){return;}
    let gdp = m.bip_abs.max(1.0);
    let debt = m.government_debt.max(0.0);
    let private = m.private_credit.max(1.0);
    let ratio = debt / gdp;
    let stabilizers =
        (m.arbeitslosigkeit - 0.052).max(0.0) * 0.42 + (-crate::stable_markets::growth(m)).max(0.0) * 0.24;
    let target =
        (m.zins + ratings::rating_spread(Some(&m.rating)) + (ratio - 0.75).max(0.0) * 0.012)
            .clamp(0.002, 0.25);
    let funding = smooth(m.sovereign_funding_rate, target, 0.20);
    let burden = ratio * funding;
    let adjust_target = ((ratio - 0.75).max(0.0) * 0.030
        + (burden - 0.035).max(0.0) * 0.45
        + (ratio - 1.50).max(0.0) * 0.020)
        .clamp(0.0, 0.11);
    let adjustment = smooth(m.fiscal_adjustment, adjust_target, 0.18);
    let relief = (crate::stable_markets::growth(m) - 0.02).max(0.0) * 0.18 + (crate::stable_markets::inflation(m) - 0.03).max(0.0) * 0.08;
    if crate::fiscal_policy::state(m).is_some() {
        m.sovereign_funding_rate=funding;m.fiscal_adjustment=adjustment;
        m.debt_to_gdp=ratio;m.interest_burden=burden;
        crate::fiscal_policy::plan(m,date,stabilizers-adjustment-relief);
        crate::sovereign::finance(m,date);
        crate::fiscal_policy::funded(m);
        return;
    }
    let deficit = (0.018 + stabilizers + burden * 0.18 - adjustment - relief).clamp(-0.045, 0.14);
    let debt = if crate::sovereign::state(m).is_some(){debt}else{(debt + gdp * deficit / 12.0).max(0.0)};
    m.government_debt = debt;
    m.fiscal_deficit = gdp * deficit;
    m.debt_to_gdp = debt / gdp;
    m.interest_burden = debt / gdp * funding;
    m.sovereign_funding_rate = funding;
    m.fiscal_adjustment = adjustment;
    m.fiscal_impulse = (deficit - 0.025).clamp(-0.04, 0.08);
    crate::sovereign::finance(m,date);
    if m.activity.as_ref().and_then(|a|a.banking.as_ref()).is_none(){
    let credit_target = (0.024 + crate::stable_markets::growth(m) * 0.42
        - (m.zins - 0.035).max(0.0) * 0.85
        - (crate::stable_markets::inflation(m) - 0.04).max(0.0) * 0.30)
        .clamp(-0.10, 0.12);
    let credit = smooth(m.credit_growth, credit_target, 0.28);
    m.private_credit = (private * (1.0 + credit / 12.0)).max(gdp * 0.18);
    m.credit_growth = credit;
    }
}
fn cpi(world: &GenesisWorld, country: usize) -> f64 {
    let goods = &world.finance.opening.commodities;
    let average = |codes: &[&str]| {
        let values: Vec<_> = codes
            .iter()
            .filter_map(|code| {
                goods
                    .iter()
                    .find(|g| g.ticker == *code)
                    .map(|g| g.asset.kurs / 100.0)
            })
            .collect();
        if values.is_empty() {
            1.0
        } else {
            sum(values.iter().copied()) / values.len() as f64
        }
    };
    let energy = average(&["CL", "TTF", "NEWC"]);
    let metals = average(&["HG", "LIT", "COB"]);
    let food = average(&["ZW", "ZRC", "COF", "COC", "SUG", "MEAT", "FISH"]);
    let mut scarcity = 0.0;
    for g in goods {
        let q = g.asset.quantities.as_ref().unwrap();
        scarcity += (-q.inventories_change).max(0.0)
            + (q.demand_change - q.production_change.unwrap_or(0.0)).max(0.0);
    }
    scarcity /= goods.len().max(1) as f64;
    let a = world.finance.opening.countries[country]
        .values
        .activity
        .as_ref()
        .unwrap();
    let (mut weighted, mut total) = (0.0, 0.0);
    for (code, w) in [
        ("FOOD", 1.20),
        ("DRINK", 0.55),
        ("ELC", 0.70),
        ("REAL", 0.50),
        ("HLTH", 0.42),
        ("FUEL", 0.18),
        ("MOB", 0.16),
        ("DATA", 0.14),
    ] {
        weighted += a
            .regional_pressure
            .get(code)
            .copied()
            .unwrap_or(0.0)
            .clamp(-0.10, 0.35)
            * w;
        total += w;
    }
    ((energy - 1.0) * 0.0035
        + (food - 1.0) * 0.0025
        + (metals - 1.0) * 0.0018
        + scarcity * 0.038
        + weighted / total * 0.018)
        .clamp(-0.0035, 0.0060)
}
pub fn monthly(world: &mut GenesisWorld, date: NaiveDate) {
    let event = world.finance.opening.status.aktives_event.clone();
    let mut lines = vec![];
    for index in 0..world.finance.opening.countries.len() {
        let noise_gdp = world.rng.uniform(-0.008, 0.006);
        let noise_inf = world.rng.uniform(-0.003, 0.003);
        let cpi = cpi(world, index);
        let country = &world.finance.opening.countries[index].country.clone();
        let history = world
            .finance
            .opening
            .macro_history
            .get(&format!("{country}_BS"));
        let m = &mut world.finance.opening.countries[index].values;
        let growth_impulse = (m.credit_growth * 0.10 + m.fiscal_impulse * 0.08
            - (m.interest_burden - 0.035).max(0.0) * 0.06)
            .clamp(-0.012, 0.012);
        let inflation_impulse =
            (m.credit_growth * 0.025 + m.fiscal_impulse.max(0.0) * 0.030).clamp(-0.003, 0.004);
        let mut drag = 0.0;
        if event_countries(event.as_ref(), country) {
            drag = event_number(event.as_ref(), "bip_makel");
            m.arbeitslosigkeit += world.rng.uniform(0.015, 0.030);
            m.inflation += world.rng.uniform(0.010, 0.025);
        }
        let mut rate_brake = ((m.zins - 0.035) * 0.65).max(0.0);
        if m.zins > 0.05 {
            rate_brake *= 1.8;
        }
        let bs_growth = history.filter(|h| h.len() > 1).map_or(0.0, |h| {
            let old = h[h.len() - 2].0;
            if old > 0.0 {
                (m.balance_sheet - old) / old
            } else {
                0.0
            }
        });
        let qe_growth = (bs_growth * 0.12).max(0.0);
        let qe_inf = bs_growth * 0.22;
        let inf_brake = ((m.inflation - 0.03) * 0.25).max(0.0);
        let mean = (0.015 - m.bip_prozent) * 0.22;
        let rate = (0.035 - m.zins) * 0.25;
        m.bip_prozent = (m.bip_prozent + rate + mean - rate_brake - inf_brake
            + noise_gdp
            + drag
            + qe_growth
            + growth_impulse)
            .clamp(-0.060, 0.045);
        m.bip_abs = (m.bip_abs * (1.0 + m.bip_prozent / 12.0)).max(if crate::countries::reference(country).is_some(){1e-9}else{1000.0});
        m.arbeitslosigkeit += (0.015 - m.bip_prozent) * 0.45
            + (0.052 - m.arbeitslosigkeit) * 0.18
            + world.rng.uniform(-0.001, 0.001);
        m.arbeitslosigkeit = m.arbeitslosigkeit.max(0.020);
        m.inflation = (m.inflation
            + (0.048 - m.arbeitslosigkeit) * 0.25
            + (0.020 - m.inflation) * 0.28
            + qe_inf
            + inflation_impulse
            + cpi
            + noise_inf)
            .clamp(-0.080, 0.120);
        fiscal(m,date);
        lines.push(format!(
            "- {}: BIP: {:+.1}% | Inf: {:+.1}% | Alo: {:.1}% | Debt/GDP: {:.0}%",
            country.chars().take(3).collect::<String>().to_uppercase(),
            m.bip_prozent * 100.0,
            m.inflation * 100.0,
            m.arbeitslosigkeit * 100.0,
            m.debt_to_gdp * 100.0
        ));
    }
    add_news(
        world,
        format!(
            " MONATLICHER WIRTSCHAFTSBERICHT ({}):\n{}",
            date.format("%B %Y"),
            lines.join("\n")
        ),
        "ZENTRALBANK",
    );
    let mut values = vec![];
    for c in &mut world.finance.opening.countries {
        expectation_report(&mut c.values, false);
        let m = &c.values;
        for (suffix, value) in [
            ("BIP", m.bip_abs),
            ("INF", m.inflation),
            ("ALO", m.arbeitslosigkeit),
            ("DEBT_GDP", m.debt_to_gdp),
            ("CREDIT", m.credit_growth),
            ("DEFICIT", m.fiscal_deficit),
        ] {
            values.push((format!("{}_{suffix}", c.country), value));
        }
    }
    for (key, value) in values {
        record(world, key, value, date);
    }
    update_sovereign_ratings(world);
}
pub fn update_sovereign_ratings(world:&mut GenesisWorld){for c in &mut world.finance.opening.countries{sovereign_country(&mut c.values);}}
fn sovereign_country(m:&mut CountryMacro){
        let index = ratings::rating_index(Some(&m.rating));
        let score = ((crate::stable_markets::growth(m) - 0.015) * 10.0).clamp(-1.0, 1.0)
            + ((0.045 - crate::stable_markets::inflation(m)) * 8.0).clamp(-2.0, 0.5)
            + ((0.08 - m.arbeitslosigkeit) * 8.0).clamp(-1.5, 0.4)
            + ((0.90 - m.debt_to_gdp) * 3.0).clamp(-3.0, 0.6)
            + ((0.06 - m.interest_burden) * 12.0).clamp(-3.0, 0.5);
        let target = if score >= 1.60 {
            "AA"
        } else if score >= 1.00 {
            "A"
        } else if score >= 0.35 {
            "BBB+"
        } else if score >= -0.50 {
            "BBB"
        } else if score >= -1.25 {
            "BBB-"
        } else if score >= -2.00 {
            "BB"
        } else if score >= -2.75 {
            "B"
        } else if score >= -3.50 {
            "CCC"
        } else {
            "CC"
        };
        let gap = ratings::rating_index(Some(target)) as i32 - index as i32;
        let mut pressure = m
            .credit
            .as_ref()
            .map_or(0.0, |c| c.sovereign_rating_pressure);
        if gap < 0 {
            pressure -= (0.45 + (gap.abs() as f64) * 0.10).min(1.25);
        } else if gap > 0 {
            pressure += (0.55 + gap as f64 * 0.12).min(1.50);
        } else {
            pressure *= 0.50;
        }
        let mut next = index;
        if pressure <= -7.0 {
            next = index.saturating_sub(1);
            pressure = 0.0;
        } else if pressure >= 5.0 {
            next = (index + 1).min(21);
            pressure = 0.0;
        }
        m.rating = crate::opening_catalog::catalog().ratings[next].name.clone();
        m.credit = Some(crate::daily_types::SovereignCredit {
            default_probability: ratings::default_probability(Some(&m.rating)),
            sovereign_credit_score: score,
            sovereign_rating_pressure: pressure,
            sovereign_rating_target: target.into(),
        });
}

pub(crate) fn policy_rate_on_grid(rate: f64) -> f64 {
    ((rate * 2_000.0).round() / 2_000.0).clamp(0.0, 0.095)
}

pub(crate) fn next_policy_rate(rate: f64, inflation: f64, growth: f64) -> f64 {
    let current = (policy_rate_on_grid(rate) * 10_000.0).round() as i32;
    let target = (0.035 + (inflation - 0.02) * 1.6 + (growth - 0.015) * 0.6)
        .clamp(0.0, 0.095) * 10_000.0;
    let gap = target - f64::from(current);
    let max_step = if gap.abs() > 300.0 { 100 } else if gap.abs() > 120.0 { 50 } else { 25 };
    let direction = if gap > 0.0 { 1 } else { -1 };
    // A decision must improve the distance to target and fit within the
    // policy corridor. A smaller allowed step can fit near a boundary.
    let next = [100, 50, 25, 10].into_iter().find_map(|step| {
        let candidate = current + direction * step;
        (step <= max_step && gap.abs() > f64::from(step) / 2.0
            && (0..=950).contains(&candidate)).then_some(candidate)
    }).unwrap_or(current);
    f64::from(next) / 10_000.0
}

pub fn policy(world: &mut GenesisWorld, date: NaiveDate) {
    let mut lines = vec![];
    for c in &mut world.finance.opening.countries {
        let m = &mut c.values;
        let old_rate = m.zins;
        let old_bs = m.balance_sheet;
        m.zins = next_policy_rate(m.zins, m.inflation, m.bip_prozent);
        let balance_floor=if crate::countries::reference(&c.country).is_some(){m.bip_abs*0.2}else{1000.0};
        if m.zins <= 0.0001 && m.bip_prozent < 0.015 {
            m.balance_sheet *= 1.0 + ((0.015 - m.bip_prozent) * 2.5).max(0.01);
        } else if m.zins > 0.020 && m.inflation > 0.025 && m.balance_sheet > balance_floor {
            m.balance_sheet = (m.balance_sheet * 0.975).max(balance_floor);
        }
        let mut text = format!(
            "Policy rate{} auf {:.2}%",
            if m.zins > old_rate {
                " ERHÖHT"
            } else if m.zins < old_rate {
                " GESENKT"
            } else {
                " KONSTANT"
            },
            m.zins * 100.0
        );
        if m.balance_sheet > old_bs {
            text += &format!(
                " | [QE]: Bilanz auf {:.0} Mrd. ausgeweitet",
                m.balance_sheet
            );
        } else if m.balance_sheet < old_bs {
            text += &format!(" | [QT]: Bilanz auf {:.0} Mrd. verkürzt", m.balance_sheet);
        }
        lines.push(format!(
            "- {}: {text}",
            c.country.chars().take(3).collect::<String>().to_uppercase()
        ));
    }
    add_news(
        world,
        format!(
            " ZENTRALBANK-ENTSCHEID & NOTENBANK-BILANZEN ({}):\n{}",
            date.format("%B %Y"),
            lines.join("\n")
        ),
        "ZENTRALBANK",
    );
    let mut values = vec![];
    for c in &mut world.finance.opening.countries {
        expectation_report(&mut c.values, true);
        values.push((format!("{}_ZINS", c.country), c.values.zins));
        values.push((format!("{}_BS", c.country), c.values.balance_sheet));
    }
    for (key, value) in values {
        record(world, key, value, date);
    }
}

pub(crate) fn record_bank_credit(world:&mut GenesisWorld,date:NaiveDate){
    let values:Vec<_>=world.finance.opening.countries.iter().map(|c|(format!("{}_CREDIT",c.country),c.values.credit_growth)).collect();
    for (key,value)in values{record(world,key,value,date);}
}

pub fn monthly_country(world:&mut GenesisWorld,date:NaiveDate,index:usize){
 let at=crate::world_clock::now(world);
 monthly_country_at(world,date,index,at);
}
pub fn monthly_country_at(world:&mut GenesisWorld,date:NaiveDate,index:usize,at:chrono::NaiveDateTime){
 if crate::aggregate_activity::state(&world.finance.opening.countries[index].values).is_some(){
    let measured=crate::aggregate_activity::publish(world,index,at);
    let c=&mut world.finance.opening.countries[index];
    fiscal(&mut c.values,date);
    let name=c.country.clone();let m=&c.values;
    let values=[("BIP",m.bip_abs),("ALO",m.arbeitslosigkeit),("DEBT_GDP",m.debt_to_gdp),("CREDIT",m.credit_growth),("DEFICIT",m.fiscal_deficit)];
    for (suffix,value) in values{if measured.is_some()||!matches!(suffix,"BIP"|"ALO"){record(world,format!("{name}_{suffix}"),value,date);}}
    return;
 }

 let organic=crate::prices::enabled(world);
 let event=world.finance.opening.status.aktives_event.clone();
        let noise_gdp = world.rng.uniform(-0.008, 0.006);
        let noise_inf = if organic{0.}else{world.rng.uniform(-0.003, 0.003)};
        let cpi = if organic{0.}else{cpi(world, index)};
        let country = &world.finance.opening.countries[index].country.clone();
        let history = world
            .finance
            .opening
            .macro_history
            .get(&format!("{country}_BS"));
        let m = &mut world.finance.opening.countries[index].values;
        let growth_impulse = (m.credit_growth * 0.10 + m.fiscal_impulse * 0.08
            - (m.interest_burden - 0.035).max(0.0) * 0.06)
            .clamp(-0.012, 0.012);
        let inflation_impulse =
            (m.credit_growth * 0.025 + m.fiscal_impulse.max(0.0) * 0.030).clamp(-0.003, 0.004);
        let mut drag = 0.0;
        if event_countries(event.as_ref(), country) {
            drag = event_number(event.as_ref(), "bip_makel");
            m.arbeitslosigkeit += world.rng.uniform(0.015, 0.030);
            if !organic{m.inflation += world.rng.uniform(0.010, 0.025);}
        }
        let mut rate_brake = ((m.zins - 0.035) * 0.65).max(0.0);
        if m.zins > 0.05 {
            rate_brake *= 1.8;
        }
        let bs_growth = history.filter(|h| h.len() > 1).map_or(0.0, |h| {
            let old = h[h.len() - 2].0;
            if old > 0.0 {
                (m.balance_sheet - old) / old
            } else {
                0.0
            }
        });
        let qe_growth = (bs_growth * 0.12).max(0.0);
        let qe_inf = bs_growth * 0.22;
        let inf_brake = ((m.inflation - 0.03) * 0.25).max(0.0);
        let mean = (0.015 - m.bip_prozent) * 0.22;
        let rate = (0.035 - m.zins) * 0.25;
        m.bip_prozent = (m.bip_prozent + rate + mean - rate_brake - inf_brake
            + noise_gdp
            + drag
            + qe_growth
            + growth_impulse)
            .clamp(-0.060, 0.045);
        m.bip_abs = (m.bip_abs * (1.0 + m.bip_prozent / 12.0)).max(if crate::countries::reference(country).is_some(){1e-9}else{1000.0});
        m.arbeitslosigkeit += (0.015 - m.bip_prozent) * 0.45
            + (0.052 - m.arbeitslosigkeit) * 0.18
            + world.rng.uniform(-0.001, 0.001);
        m.arbeitslosigkeit = m.arbeitslosigkeit.max(0.020);
        if !organic{m.inflation = (m.inflation
            + (0.048 - m.arbeitslosigkeit) * 0.25
            + (0.020 - m.inflation) * 0.28
            + qe_inf
            + inflation_impulse
            + cpi
            + noise_inf)
            .clamp(-0.080, 0.120);}
        fiscal(m,date);

 let c=&mut world.finance.opening.countries[index];if !organic{expectation_report(&mut c.values,false);sovereign_country(&mut c.values);}
 let m=&c.values;let name=c.country.clone();let values=[("BIP",m.bip_abs),("INF",m.inflation),("ALO",m.arbeitslosigkeit),("DEBT_GDP",m.debt_to_gdp),("CREDIT",m.credit_growth),("DEFICIT",m.fiscal_deficit)];
 for (suffix,value) in values{if !organic||suffix!="INF"{record(world,format!("{name}_{suffix}"),value,date);}}
}

/// Reproject only released headlines. No daily money/GLI/noise step is repeated.
pub fn public_headlines(world:&mut GenesisWorld){
 let countries=&world.finance.opening.countries;
 let gdp=sum(countries.iter().map(|c|c.values.bip_abs));
 let weighted=|field:fn(&CountryMacro)->f64|sum(countries.iter().map(|c|field(&c.values)*if gdp>0.{c.values.bip_abs/gdp}else{1./countries.len().max(1)as f64}));
 let values=[("global_cpi",weighted(|m|m.inflation)),("global_gdp_growth",crate::stable_markets::global_growth(world).unwrap_or_else(||if crate::stable_markets::enabled(world){world.finance.opening.global_macro["global_gdp_growth"]}else{weighted(|m|m.bip_prozent)})),("global_unemployment",global_nonemployment(countries)),("expected_global_growth",weighted(|m|m.expected_growth)),("expected_global_cpi",weighted(|m|m.expected_inflation)),("expected_avg_policy_rate",weighted(|m|m.expected_rate)),("macro_surprise_index",weighted(|m|m.macro_surprise_momentum))];
 let balances = sum(countries.iter().map(|c| c.values.balance_sheet));
 let m=&mut world.finance.opening.global_macro;for(k,v)in values{m.insert(k.into(),v);}
 publish_liquidity(&mut world.finance, balances);
}
pub fn policy_country(world:&mut GenesisWorld,date:NaiveDate,index:usize){
 let c=&mut world.finance.opening.countries[index];
        let m = &mut c.values;
        m.zins = next_policy_rate(m.zins, crate::stable_markets::inflation(m), crate::stable_markets::growth(m));
        let balance_floor=if crate::countries::reference(&c.country).is_some(){m.bip_abs*0.2}else{1000.0};
        if m.zins <= 0.0001 && crate::stable_markets::growth(m) < 0.015 {
            m.balance_sheet *= 1.0 + ((0.015 - crate::stable_markets::growth(m)) * 2.5).max(0.01);
        } else if m.zins > 0.020 && crate::stable_markets::inflation(m) > 0.025 && m.balance_sheet > balance_floor {
            m.balance_sheet = (m.balance_sheet * 0.975).max(balance_floor);
        }

 expectation_report(m,true);let name=c.country.clone();let rate=m.zins;let bs=m.balance_sheet;
 record(world,format!("{name}_ZINS"),rate,date);record(world,format!("{name}_BS"),bs,date);
}

pub(crate) fn measured_macro_finish(w:&mut GenesisWorld,index:usize,has_inflation:bool){let m=&mut w.finance.opening.countries[index].values;expectation_report_known(m,false,has_inflation);sovereign_country(m);}
