//! Rolling, constant-term bond exposures for aggregate fund prehistory.
use crate::{bond_opening::{Bond, bond_price, coupon_for}, investor_market::currency_strength,
    world_start::GenesisWorld};
use std::collections::{BTreeMap, HashMap};

pub(super) struct HeldBonds {
    bonds: HashMap<String, HeldBond>,
    previous_fx: BTreeMap<String, f64>,
    fx_change: BTreeMap<String, f64>,
}

struct HeldBond {
    region: String,
    issuer: Option<String>,
    term: u32,
    reason: String,
    yield_rate: f64,
    local_return: f64,
}

impl HeldBonds {
    pub(super) fn new(w: &GenesisWorld) -> Self {
        let bonds = w.finance.funds.iter().flat_map(|r| &r.asset.holdings.entries)
            .filter(|h| h.asset_type == "Bond")
            .filter_map(|h| {
                let b = w.finance.bonds.get(&h.ticker)?;
                Some((b.symbol.clone(), HeldBond {
                    region: b.region.clone(), issuer: b.ticker.clone(), term: b.term_years,
                    reason: b.issue_reason.clone(), yield_rate: b.yield_to_maturity.max(0.001),
                    local_return: 0.0,
                }))
            }).collect();
        Self { bonds, previous_fx: w.finance.opening.waehrungen_staerke.clone(), fx_change: BTreeMap::new() }
    }

    pub(super) fn advance(&mut self, w: &GenesisWorld, days: i64) {
        let countries: HashMap<_, _> = w.finance.opening.countries.iter()
            .map(|c| (c.country.as_str(), &c.values)).collect();
        let companies: HashMap<_, _> = w.finance.market.companies.iter()
            .map(|c| (c.ticker.as_str(), c.asset.rating.as_str())).collect();
        for bond in self.bonds.values_mut() {
            let country = countries[bond.region.as_str()];
            let rating = bond.issuer.as_deref().and_then(|id| companies.get(id).copied())
                .unwrap_or(&country.rating);
            let next_yield = coupon_for(country.zins, rating, bond.issuer.is_none(), bond.term);
            // A rolled bond starts at par. Reprice its fixed coupon, then add
            // earned income once using the same calendar basis as live NAV.
            let clean_return = bond_price(1.0, bond.yield_rate, next_yield, f64::from(bond.term)) - 1.0;
            bond.local_return = clean_return + bond.yield_rate * days as f64 / 365.0;
            bond.yield_rate = next_yield;
        }
        let fx = &w.finance.opening.waehrungen_staerke;
        self.fx_change = fx.keys().map(|key| (key.clone(),
            (currency_strength(fx, key) / currency_strength(&self.previous_fx, key)).ln())).collect();
        self.previous_fx.clone_from(fx);
    }

    pub(super) fn gain(&self, symbol: &str, fund_currency: &str, fraction: f64) -> Option<f64> {
        let bond = self.bonds.get(symbol)?;
        let fx = self.fx_change[&bond.region] - self.fx_change.get(fund_currency).copied().unwrap_or(0.0);
        Some((1.0 + bond.local_return * fraction) * (fx * fraction).exp() - 1.0)
    }

    pub(super) fn bind_live(self, w: &mut GenesisWorld) -> Result<(), String> {
        let mut choices: HashMap<_, Vec<&Bond>> = HashMap::new();
        for bond in &w.finance.bonds.bonds {
            choices.entry((bond.region.as_str(), bond.ticker.as_deref())).or_default().push(bond);
        }
        for row in &mut w.finance.funds {
            let entries = &mut row.asset.holdings.entries;
            for holding in entries.iter_mut().filter(|h| h.asset_type == "Bond") {
                let old = self.bonds.get(&holding.ticker).ok_or("Missing historical fund bond.")?;
                let next = choices.get(&(old.region.as_str(), old.issuer.as_deref()))
                    .and_then(|list| list.iter().min_by_key(|bond| (old.term.abs_diff(bond.term_years),
                        old.reason != bond.issue_reason)))
                    .ok_or("Missing replacement for a fund bond at world start.")?;
                holding.ticker.clone_from(&next.symbol);
            }
            // A funding issue can roll into the same live issue as another
            // holding. Combine those weights before the normal NAV reader.
            let mut seen = HashMap::<String, usize>::new();
            let mut i = 0;
            while i < entries.len() {
                let holding = &entries[i];
                if holding.asset_type == "Bond" {
                    if let Some(index) = seen.get(&holding.ticker) {
                        let weight = entries.remove(i).weight;
                        entries[*index].weight += weight;
                        continue;
                    }
                    seen.insert(holding.ticker.clone(), i);
                }
                i += 1;
            }
        }
        w.finance.fund_runtime_cache_dirty = true;
        crate::fund_daily::invalidate(w);
        Ok(())
    }
}
