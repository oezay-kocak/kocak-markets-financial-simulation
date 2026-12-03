//! Country CPI, monetary policy and global indicators on the fast calendar.
use crate::{macro_daily, opening::CountryMacro, prices, stable_markets, world_start::GenesisWorld};
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::VecDeque;

pub(super) struct History {
    pub countries: Vec<CountryHistory>,
    commodity_index: f64,
    last_duration: f64,
    pub import_price_change: f64,
    pub signal_duration: f64,
    world_gdp: VecDeque<f64>,
    market_open: Vec<f64>,
}

pub(super) struct CountryHistory {
    next_month: NaiveDate,
    previous_fx: f64,
    anchor: f64,
    annual_pressure: f64,
    pending_policy: Option<(NaiveDate, f64, f64)>,
    pub months: VecDeque<prices::Month>,
    gdp: VecDeque<f64>,
    growth_expectation: f64,
    expected_inflation: f64,
    expected_unemployment: f64,
    expected_rate: f64,
}

fn year_over_year(levels: &mut VecDeque<f64>, gdp: f64, months: i32) -> f64 {
    let previous = levels.back().copied().unwrap();
    for elapsed in 1..=months {
        let level = if elapsed == months { gdp }
            else { previous * (gdp / previous).powf(f64::from(elapsed) / f64::from(months)) };
        levels.push_back(level);
        if levels.len() > 13 { levels.pop_front(); }
    }
    debug_assert_eq!(levels.len(), 13);
    gdp / levels[0] - 1.0
}

fn commodity_index(w: &GenesisWorld) -> f64 {
    let quotes = &w.finance.opening.commodities;
    quotes.iter().map(|r| r.asset.kurs.ln()).sum::<f64>() / quotes.len().max(1) as f64
}

fn market_quotes(w: &GenesisWorld) -> impl Iterator<Item = f64> + '_ {
    let f = &w.finance;
    f.market.companies.iter().map(|c| c.asset.kurs)
        .chain(f.market.cryptos.iter().map(|c| c.asset.kurs))
        .chain(f.funds.iter().map(|f| f.asset.kurs))
        .chain(f.market.indices.iter().map(|i| i.asset.kurs))
}

impl History {
    pub(super) fn new(w: &GenesisWorld, start: NaiveDate) -> Self {
        let opening = &w.finance.opening;
        let countries = opening.countries.iter().map(|c| CountryHistory {
            next_month: start,
            previous_fx: opening.waehrungen_staerke[&c.country],
            anchor: 0.02 + super::uniform(w.config.seed, start, &format!("cpi-anchor:{}", c.country), -0.012, 0.028),
            annual_pressure: c.values.inflation,
            pending_policy: None,
            months: VecDeque::new(),
            gdp: VecDeque::from([c.values.bip_abs]),
            growth_expectation: c.values.expected_growth,
            expected_inflation: c.values.expected_inflation,
            expected_unemployment: c.values.expected_unemployment,
            expected_rate: c.values.expected_rate,
        }).collect();
        Self { countries, commodity_index: commodity_index(w), last_duration: 1.0,
            import_price_change: 0.0, signal_duration: 1.0,
            world_gdp: VecDeque::from([world_gdp(w)]), market_open: Vec::new() }
    }

    pub(super) fn begin_bucket(&mut self, w: &GenesisWorld, duration: f64) {
        // Carry the last completed international commodity signal into the
        // next bucket, the same directional timing as the live price inputs.
        let index = commodity_index(w);
        self.signal_duration = self.last_duration;
        self.import_price_change = ((index - self.commodity_index) / self.last_duration).clamp(-0.15, 0.15);
        self.commodity_index = index;
        self.last_duration = duration;
        self.market_open.clear();
        self.market_open.extend(market_quotes(w));
    }

    pub(super) fn close_bucket(&mut self, w: &mut GenesisWorld, bucket: &super::Bucket) {
        let gdp = world_gdp(w);
        let months = (bucket.end.year() - bucket.start.year()) * 12
            + bucket.end.month() as i32 - bucket.start.month() as i32 + 1;
        // Annual buckets supply a modelled path between annual levels. Keep
        // just enough levels for same-period year-over-year comparisons.
        let growth = year_over_year(&mut self.world_gdp, gdp, months);
        let days = ((bucket.end - bucket.start).num_days() + 1) as f64;
        let retention = 0.8_f64.powi(months);
        let policy_retention = (1.0 - macro_daily::POLICY_EXPECTATION_SPEED).powf(days);
        for (history, country) in self.countries.iter_mut().zip(&mut w.finance.opening.countries) {
            history.close_signals(&mut country.values, months, retention, policy_retention);
        }
        w.finance.opening.global_macro.insert("global_gdp_growth".into(), growth);
        project_global_levels(w, Some((growth, days)));
        macro_daily::observe_market_liquidity(&mut w.finance, days);
        macro_daily::project_yield_curve(w, true);

        // One observation per bucket. Convert trend and dispersion to
        // comparable daily terms before using the live volatility model.
        let sessions = (days * 5.0 / 7.0).max(1.0);
        debug_assert_eq!(self.market_open.len(), market_quotes(w).count());
        let changes: Vec<_> = self.market_open.iter().copied().zip(market_quotes(w))
            .filter(|(open, close)| *open > 0.0 && *close > 0.0)
            .map(|(open, close)| (close / open).ln()).collect();
        let impulse = macro_daily::liquidity_stress_input(&w.finance);
        let values = &mut w.finance.opening.global_macro;
        let stress = macro_daily::VolatilityInputs {
            growth,
            inflation: values["global_cpi"],
            unemployment: values["global_unemployment"],
            curve: values["yield_curve_3y10y"],
            surprise: values["macro_surprise_index"],
            impulse,
            market_pressure: macro_daily::volatility_market_pressure(&changes, sessions),
            active_event: w.finance.opening.status.aktives_event.is_some(),
        }.target();
        let retention = 0.88_f64.powf(days);
        let vix = (values["vix"] * retention + stress * (1.0 - retention)).clamp(8.0, 90.0);
        values.insert("vix".into(), vix);
        w.market_regime = crate::world_start::regime(&mut w.finance);
    }
}

fn world_gdp(w: &GenesisWorld) -> f64 {
    crate::python_numeric::sum(w.finance.opening.countries.iter().map(|c| c.values.bip_abs))
}

pub(super) fn project_global_levels(w: &mut GenesisWorld, historical_period: Option<(f64, f64)>) {
    let countries = &w.finance.opening.countries;
    let gdp = world_gdp(w);
    let weighted = |field: fn(&CountryMacro) -> f64| crate::python_numeric::sum(
        countries.iter().map(|c| field(&c.values) * c.values.bip_abs / gdp));
    let balances = crate::python_numeric::sum(countries.iter().map(|c| c.values.balance_sheet));
    let rates = [
        ("global_unemployment", macro_daily::global_nonemployment(countries)),
        ("global_cpi", weighted(|m| m.inflation)),
        ("expected_global_growth", weighted(|m| m.expected_growth)),
        ("expected_global_cpi", weighted(|m| m.expected_inflation)),
        ("expected_avg_policy_rate", weighted(|m| m.expected_rate)),
        ("macro_surprise_index", weighted(|m| m.macro_surprise_momentum)),
    ];
    let liquidity = historical_period.map(|(growth, days)| {
        (macro_daily::liquidity_targets(weighted(|m| m.zins), growth), days)
    });
    let macro_values = &mut w.finance.opening.global_macro;
    for (key, value) in rates { macro_values.insert(key.into(), value); }
    if let Some(((rrp, tga), days)) = liquidity {
        // Apply the live mean reversion over the whole bucket in one step.
        for (key, target, speed) in [("rrp", rrp, macro_daily::RRP_SPEED), ("tga", tga, macro_daily::TGA_SPEED)] {
            let current = macro_values[key];
            let next = target + (current - target) * (1.0 - speed).powf(days);
            macro_values.insert(key.into(), next);
        }
    }
    macro_daily::publish_liquidity(&mut w.finance, balances);
}

impl CountryHistory {
    fn close_signals(&mut self, m: &mut CountryMacro, months: i32, retention: f64, policy_retention: f64) {
        let growth = year_over_year(&mut self.gdp, m.bip_abs, months).ln_1p();
        let observed_growth = stable_markets::saturate(growth, 0.15);
        // Compare with the expectations known at the previous close before
        // updating them. These are bucket-end signals, not daily releases.
        m.growth_surprise = stable_markets::surprise(observed_growth - self.growth_expectation);
        m.inflation_surprise = stable_markets::surprise(m.inflation - self.expected_inflation);
        m.unemployment_surprise = stable_markets::surprise(m.arbeitslosigkeit - self.expected_unemployment);
        m.rate_surprise = m.zins - self.expected_rate;
        let momentum = macro_daily::macro_report_momentum(m.growth_surprise, m.inflation_surprise, m.unemployment_surprise);
        m.macro_surprise_momentum = macro_daily::policy_report_momentum(momentum, m.rate_surprise);
        m.coarse_macro_surprise = Some(m.macro_surprise_momentum);
        self.growth_expectation = retention * self.growth_expectation + (1.0 - retention) * observed_growth;
        let observed_inflation = stable_markets::saturate(m.inflation, 0.20);
        self.expected_inflation = retention * self.expected_inflation + (1.0 - retention) * observed_inflation;
        let policy_target = macro_daily::policy_expectation_target(self.expected_inflation, self.growth_expectation);
        self.expected_rate = policy_retention * self.expected_rate + (1.0 - policy_retention) * policy_target;
        m.expected_growth = self.growth_expectation;
        m.expected_inflation = self.expected_inflation;
        self.expected_unemployment = m.expected_unemployment;
        m.expected_rate = self.expected_rate;
    }

    pub(super) fn advance(
        &mut self, country: &str, m: &CountryMacro, end: NaiveDate, global_cycle: f64, annual_growth: f64,
        fx: f64, import_change: f64, prior_duration: f64,
    ) -> (f64, f64) {
        let a = m.activity.as_ref().unwrap();
        let import_share = crate::households::basket().iter().map(|(code, weight)| {
            let demand = a.regional_demand.get(code).copied().unwrap_or(0.0);
            let shipped = a.imports.get(code).copied().unwrap_or(0.0);
            weight * if demand > 0.0 { (shipped / demand).clamp(0.0, 1.0) } else { 0.0 }
        }).sum::<f64>();
        let depreciation = ((self.previous_fx / fx).ln() / prior_duration).clamp(-0.15, 0.15);
        self.previous_fx = fx;
        let target = (self.anchor + 0.25 * global_cycle + 0.16 * (annual_growth - 0.015)
            + import_share * (0.20 * depreciation + 0.10 * import_change)).clamp(-0.025, 0.14);
        let mut reported = m.inflation;
        let mut rate = macro_daily::policy_rate_on_grid(m.zins);
        if let Some((due, inflation, growth)) = self.pending_policy.filter(|p| p.0 <= end) {
            debug_assert!(due <= end);
            rate = macro_daily::next_policy_rate(rate, inflation, growth);
            self.pending_policy = None;
        }
        while self.next_month <= end {
            let date = self.next_month;
            let next = (date + Duration::days(32)).with_day(1).unwrap();
            self.annual_pressure += 0.20 * (target - self.annual_pressure);
            let previous = self.months.back();
            let serial = previous.map_or(1, |p| p.serial + 1);
            let prev_index = previous.map_or(100.0, |p| p.index);
            reported = previous.map_or(reported, |p| p.annual);
            let index = prev_index * (self.annual_pressure.ln_1p() / 12.0).exp();
            let year_base = if serial > 12 { self.months[self.months.len() - 12].index } else { 100.0 };
            self.months.push_back(prices::measured(date.format("%Y-%m").to_string(), serial, index,
                (next - date).num_days() as u32, prev_index, year_base));
            if self.months.len() > 13 { self.months.pop_front(); }
            let due = crate::releases::due(next.pred_opt().unwrap(), country).date();
            if due <= end { rate = macro_daily::next_policy_rate(rate, reported, m.bip_prozent); }
            else { self.pending_policy = Some((due, reported, m.bip_prozent)); }
            self.next_month = next;
        }
        (reported, rate)
    }
}
