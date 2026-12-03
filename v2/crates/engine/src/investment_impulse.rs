//! W06: dimensionless household preferences, not cash, positions or executions.
//! Derived from existing authoritative state on each day; nothing is accumulated
//! or independently added to fund NAVs/flows. No extra history or RNG stream.
use crate::{daily_types::PricePoint, finance_opening::FinanceOpening, households};
use chrono::NaiveDate;
use std::collections::HashMap;

pub const MODEL_VERSION: u32 = 1;
const NEUTRAL_REAL_RATE: f64 = 0.015;
const REAL_RATE_RANGE: f64 = 0.03;
const RATE_CHANGE_RANGE: f64 = 0.01;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CountryImpulse {
    /// Positive: bonds are relatively attractive; negative: risk assets.
    pub rate_preference: f64,
    /// W05 voluntary investment potential relative to household income.
    pub strength: f64,
}

impl CountryImpulse {
    pub fn stock(self, history: &[PricePoint]) -> f64 {
        (self.strength * 0.008 * (-self.rate_preference + hype(history))).clamp(-0.012, 0.012)
    }
    pub fn crypto(self, history: &[PricePoint]) -> f64 {
        (self.strength * 0.012 * (-self.rate_preference + hype(history))).clamp(-0.020, 0.020)
    }
    pub fn bond(self) -> f64 {
        self.strength * self.rate_preference
    }
}

/// Two bounded inputs: domestic real interest and the recent policy-rate move.
/// Constants calibrate signal strength, never investment/allocation percentages.
pub fn rate_preference(rate: f64, inflation: f64, previous: f64) -> f64 {
    if ![rate, inflation, previous].iter().all(|v| v.is_finite()) {
        return 0.0;
    }
    let level = ((rate - inflation - NEUTRAL_REAL_RATE) / REAL_RATE_RANGE).clamp(-1.0, 1.0);
    let trend = ((rate - previous) / RATE_CHANGE_RANGE).clamp(-1.0, 1.0);
    (0.60 * level + 0.40 * trend).clamp(-1.0, 1.0)
}

/// A sustained rise attracts trend followers; five flat/down observations remove
/// it again. The extra household channel cannot grow without bound with prices.
pub fn hype(history: &[PricePoint]) -> f64 {
    if history.len() < 21 {
        return 0.0;
    }
    let n = history.len();
    let (last, old, recent) = (
        history[n - 1].close(),
        history[n - 21].close(),
        history[n - 6].close(),
    );
    if ![last, old, recent]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0)
    {
        return 0.0;
    }
    let sustained = ((crate::stable_markets::log_change(last,old,1.) - 0.05) / 0.20).clamp(0.0, 1.0);
    let continuing = ((crate::stable_markets::log_change(last,recent,0.30)) / 0.02).clamp(0.0, 1.0);
    sustained * continuing
}

/// Interest changes alter the desired price premium, not an endlessly added
/// daily return. Fair price, duration, coupon and inverse yield effects remain.
pub fn bond_target(fair: f64, preference: f64) -> f64 {
    fair * (1.0 + 0.015 * preference.clamp(-1.0, 1.0))
}

pub struct DayImpulses {
    countries: HashMap<String, CountryImpulse>,
    pub global: CountryImpulse,
}
impl DayImpulses {
    pub fn capture(finance: &FinanceOpening, today: NaiveDate) -> Self {
        let mut countries = HashMap::with_capacity(finance.opening.countries.len());
        let (mut total, mut risk, mut strength) = (0.0, 0.0, 0.0);
        // Iterate the original country vector; the map is lookup-only.
        for country in &finance.opening.countries {
            let m = &country.values;
            let history = finance
                .opening
                .macro_history
                .get(&format!("{}_ZINS", country.country));
            let mut previous = m.zins;
            if let Some(history) = history {
                for point in history
                    .iter()
                    .rev()
                    .filter(|p| {
                        crate::history::parse_date(&p.1).is_ok_and(|date| date < today)
                            && p.0.is_finite()
                    })
                    .take(3)
                {
                    previous = point.0;
                }
            }
            let preference = rate_preference(m.zins, crate::stable_markets::inflation(m), previous);
            let mut signal = CountryImpulse {
                rate_preference: preference,
                strength: 0.0,
            };
            if let Some(h) = m.activity.as_ref().and_then(|a| a.households.as_ref()) {
                let b = households::budget(m);
                if b.income > 0.0 {
                    signal.strength = (0.30 * b.savings / b.income / 0.12).clamp(0.0, 1.0);
                    // Real purchasing power, not nominal local-currency units.
                    let weight = b.income / h.currency_anchor / h.price_factor;
                    if weight.is_finite() && weight > 0.0 {
                        total += weight;
                        strength += weight * signal.strength;
                        risk += weight * signal.strength * preference;
                    }
                }
            }
            countries.insert(country.country.clone(), signal);
        }
        let global = if total > 0.0 && total.is_finite() && strength > 0.0 {
            CountryImpulse {
                strength: (strength / total).clamp(0.0, 1.0),
                rate_preference: (risk / strength).clamp(-1.0, 1.0),
            }
        } else {
            CountryImpulse::default()
        };
        Self { countries, global }
    }
    pub fn country(&self, name: &str) -> CountryImpulse {
        self.countries.get(name).copied().unwrap_or_default()
    }
}
