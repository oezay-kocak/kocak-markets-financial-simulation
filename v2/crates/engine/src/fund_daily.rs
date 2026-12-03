//! V1 basket returns and flows. Handles retain the source's cached object identity.
use crate::{
    bond_opening::Bond,
    daily::date_label,
    daily_types::{BondFlow, FundLive, PricePoint, append_price},
    fund_opening::{self, FundSelection},
    python_numeric::sum,
    world_start::GenesisWorld,
};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
type Key = (String, String);
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Mark {
    #[serde(default)]
    currency: String,
    #[serde(default)]
    nominal: f64,
    #[serde(default)]
    maturity: String,
    #[serde(default)]
    issue: String,
    #[serde(default)]
    defaulted: bool,
    #[serde(default)]
    sovereign:Option<SovereignMark>,
    cap: f64,
    change: f64,
    coupon: f64,
    yield_rate: f64,
    ordinal: i32,
    dividend: f64,
    pressure: f64,
    news: f64,
    members: Vec<(String, f64)>,
}
#[derive(Debug,Clone,Serialize,Deserialize)]
struct SovereignMark {country:String,maturity:String,episode:u32,nominal:f64}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Resolved {
    key: Key,
    id: u64,
    weight: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Target {
    reference: Resolved,
    members: Vec<String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FundCache {
    #[serde(default)]
    pub(crate) last_return_close: Option<i32>,
    #[serde(default)]
    sovereign_returns:HashMap<String,f64>,
    next: u64,
    #[serde(with = "crate::checkpoint::key_map")]
    current: HashMap<Key, u64>,
    detached: HashMap<u64, Mark>,
    #[serde(with = "crate::checkpoint::key_map")]
    assets: HashMap<Key, u64>,
    signature: Vec<(String, Vec<(Key, f64)>)>,
    resolved: HashMap<String, Vec<Resolved>>,
    targets: HashMap<String, Vec<Target>>,
}
impl FundCache {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.sovereign_returns.iter().any(|(k,v)|k.is_empty()||!v.is_finite()||*v>0.) || self.detached.values().any(|m|m.sovereign.as_ref().is_some_and(|s|!s.nominal.is_finite()||s.nominal<=0.||s.country.is_empty()||NaiveDate::parse_from_str(s.maturity.get(..10).unwrap_or(""),"%Y-%m-%d").is_err())){return Err("Ungültige Fonds-Umschuldungsreferenz.".into());}
        let valid_id = |id: &u64| *id > 0 && *id <= self.next;
        if !self
            .current
            .values()
            .chain(self.assets.values())
            .chain(self.detached.keys())
            .all(valid_id)
            || self
                .resolved
                .values()
                .flatten()
                .any(|r| !valid_id(&r.id) || !r.weight.is_finite())
            || self
                .targets
                .values()
                .flatten()
                .any(|t| !valid_id(&t.reference.id) || !t.reference.weight.is_finite())
        {
            return Err("Ungültige Fondsreferenzen im Spielstand.".into());
        }
        Ok(())
    }
}
fn bond_mark(b: &Bond) -> Mark {
    Mark {
        currency: b.region.clone(), nominal: b.nominal, maturity: b.maturity_date.clone(), issue: b.issue_date.clone(), defaulted: b.defaulted == Some(true),
        sovereign:if b.issuer_type=="Government"{Some(SovereignMark{country:b.region.clone(),maturity:b.maturity_date.clone(),episode:b.sovereign_episode,nominal:b.nominal})}else{None},
        cap: b.price * 1000000.0,
        change: b.aenderung,
        coupon: b.coupon,
        yield_rate: b.yield_to_maturity,
        ordinal: b.last_price_update_ordinal,
        pressure: b.flow.as_ref().map_or(0.0, |v| v.fund_flow_pressure),
        news: b.flow.as_ref().map_or(0.0, |v| v.news_momentum),
        ..Default::default()
    }
}
/// Price lookup for held detached sources, without new global/intraday rows.
pub fn archived_bond_prices(cache:&FundCache,p:&mut std::collections::BTreeMap<String,f64>){
    for ((kind,id),handle) in &cache.assets {if kind=="Bond"{if let Some(m)=cache.detached.get(handle){p.entry(crate::world_clock::key(kind,id)).or_insert(m.cap/1_000_000.);}}}
}
pub(crate) fn archived_gd_marks(cache:&FundCache,fx:&std::collections::BTreeMap<String,f64>,p:&mut std::collections::BTreeMap<String,f64>){
    for ((kind,id),handle) in &cache.assets {if kind=="Bond" {if let Some(m)=cache.detached.get(handle){
        p.entry(crate::world_clock::key(kind,id)).or_insert(m.cap/1_000_000.*crate::investor_market::currency_strength(fx,&m.currency));
    }}}
}
fn coupon_marks(w:&GenesisWorld,date:NaiveDate)->std::collections::BTreeMap<String,f64>{
    let mut marks=std::collections::BTreeMap::new();
    let fx=&w.finance.opening.waehrungen_staerke;
    let amount=|m:&Mark| if m.defaulted || m.issue.get(..10).is_some_and(|d|d>date.to_string().as_str()) || m.maturity.get(..10).is_none_or(|d|d<=date.to_string().as_str()){0.}
        else {m.nominal*m.coupon/365.*crate::investor_market::currency_strength(fx,&m.currency)};
    for b in &w.finance.bonds.bonds { marks.insert(crate::world_clock::key("Bond",&b.symbol),amount(&bond_mark(b))); }
    for ((kind,id),handle) in &w.daily.fund_cache.assets {if kind=="Bond" {if let Some(m)=w.daily.fund_cache.detached.get(handle){
        marks.entry(crate::world_clock::key(kind,id)).or_insert_with(||amount(m));
    }}}
    marks
}
pub fn sovereign_exchange(cache:&mut FundCache,land:&str,episode:u32,date:NaiveDate){
    for m in cache.detached.values_mut(){if let Some(s)=&mut m.sovereign{
        if s.country==land&&s.episode<episode&&s.maturity[..10]>=date.to_string()[..]{
            m.cap*=crate::sovereign::RECOVERY;
            m.change=100.*((if m.ordinal==date.num_days_from_ce(){1.+m.change/100.}else{1.})*crate::sovereign::RECOVERY-1.);
            m.ordinal=date.num_days_from_ce();s.nominal*=crate::sovereign::RECOVERY;s.maturity=crate::sovereign::extend(&s.maturity);s.episode=episode;
            m.nominal=s.nominal;m.maturity=s.maturity.clone();
        }
    }}
}
pub fn clear_sovereign_returns(cache:&mut FundCache){cache.sovereign_returns.clear();}
pub fn record_sovereign_returns(w:&mut GenesisWorld,before:&std::collections::BTreeMap<String,f64>){
    if crate::fund_returns::enabled(w){return;}
    let mut after=crate::world_clock::prices(w);archived_bond_prices(&w.daily.fund_cache,&mut after);
    if let Some(c)=&w.daily.clock {for (ticker,b) in &c.fund_base {
        let delta=b.holdings.iter().filter(|(k,_,_)|k.starts_with("Bond:")).map(|(k,opening,weight)|weight*(after.get(k).copied().unwrap_or(0.)-before.get(k).copied().unwrap_or(0.))/opening).sum::<f64>();
        if delta!=0.{*w.daily.fund_cache.sovereign_returns.entry(ticker.clone()).or_default()+=delta*b.leverage;}
    }}
}
pub fn detach_bond(cache: &mut FundCache, b: &Bond) {
    let key = ("Bond".into(), b.symbol.clone());
    if let Some(id) = cache.current.remove(&key) {
        cache.detached.insert(id, bond_mark(b));
    }
}
pub fn retire_matured_bonds(w: &mut GenesisWorld, today: NaiveDate) {
    for b in &w.finance.bonds.bonds {
        if b.maturity_date[..10] <= today.to_string()[..] {
            detach_bond(&mut w.daily.fund_cache, b);
        }
    }
}
pub fn retire_crypto(w: &mut GenesisWorld, ticker: &str) {
    let key = ("Crypto".into(), ticker.to_owned());
    if let Some(id) = w.daily.fund_cache.current.remove(&key) {
        if let Some(r) = w.finance.market.cryptos.iter().find(|r| r.ticker == ticker) {
            let a = &r.asset;
            w.daily.fund_cache.detached.insert(
                id,
                Mark {
                    cap: a.market_cap,
                    change: a.aenderung,
                    news: a.news_momentum.unwrap_or(0.0),
                    pressure: a.live.as_ref().map_or(0.0, |v| v.fund_flow_pressure),
                    ..Default::default()
                },
            );
        }
    }
}
pub fn invalidate(w: &mut GenesisWorld) {
    w.daily.fund_cache.resolved.clear();
    w.daily.fund_cache.targets.clear();
}
/// Terminal corporate losses occur at the monthly day opening, before that
/// day's fund base is captured. Charge the remaining exposure once, then let
/// the existing holding removal/reweighting build the new base normally.
pub(crate) fn retire_stocks(w:&mut GenesisWorld,failed:&HashSet<String>){
    debug_assert!(w.daily.clock.as_ref().is_none_or(|c|c.fund_base.is_empty()));
    let open:HashSet<_>=w.finance.funds.iter().filter(|f|crate::world_clock::open(w,"Fund",&f.ticker)).map(|f|f.ticker.clone()).collect();
    let mut dead=HashSet::new();
    for row in &mut w.finance.funds {
        let f=&mut row.asset;let lost:f64=f.holdings.entries.iter().filter(|h|h.asset_type=="Stock"&&failed.contains(&h.ticker)).map(|h|h.weight).sum();
        if lost<=0.{continue;}
        let leverage=if matches!(f.fund_type.as_str(),"Short ETF"|"Leveraged ETF"|"Short Leveraged ETF"){f.leverage}else{1.};
        let old=w.daily.clock.as_ref().and_then(|c|c.nav.get(&row.ticker)).copied().unwrap_or(f.kurs);
        let factor=1.-lost*(1.-f.cash_allocation)*leverage;
        let nav=if factor<=1e-12{0.}else{old*factor};
        f.aum=if old>0.{f.aum*nav/old}else{0.};f.market_cap=f.aum;
        if let Some(c)=&mut w.daily.clock{c.nav.insert(row.ticker.clone(),nav);}
        if open.contains(&row.ticker){f.kurs=nav;}
        if nav==0.{dead.insert(row.ticker.clone());}
    }
    if !dead.is_empty(){
        let retired:Vec<_>=w.finance.funds.iter().filter(|f|dead.contains(&f.ticker)).map(|f|f.ticker.clone()).collect();
        w.finance.funds.retain(|f|!dead.contains(&f.ticker));
        for ticker in retired {if let Some(c)=&mut w.daily.clock{c.nav.remove(&ticker);}w.daily.player_events.push(crate::investor_types::PlayerEvent::Delist{ticker,corporate:false});}
    }
    w.finance.fund_runtime_cache_dirty=true;invalidate(w);
}
pub(crate) fn retire_empty_funds(w:&mut GenesisWorld){
    if !crate::bank_resolution::enabled(w){return;}
    let retired:Vec<_>=w.finance.funds.iter().filter(|f|w.daily.clock.as_ref().and_then(|c|c.nav.get(&f.ticker)).is_some_and(|v|*v<=0.)).map(|f|f.ticker.clone()).collect();
    if retired.is_empty(){return;}
    let dead:HashSet<_>=retired.iter().cloned().collect();w.finance.funds.retain(|f|!dead.contains(&f.ticker));
    for ticker in retired {if let Some(c)=&mut w.daily.clock{c.nav.remove(&ticker);c.fund_base.remove(&ticker);}w.daily.player_events.push(crate::investor_types::PlayerEvent::Delist{ticker,corporate:false});}
    w.finance.fund_runtime_cache_dirty=true;invalidate(w);
}
fn lookup(w: &GenesisWorld) -> HashMap<Key, Mark> {
    let mut marks = HashMap::new();
    for r in &w.finance.market.companies {
        marks.insert(
            ("Stock".into(), r.ticker.clone()),
            Mark {
                cap: r.asset.market_cap,
                change: r.asset.aenderung,
                dividend: r.asset.dividend_yield,
                currency: r.asset.land.clone(),
                ..Default::default()
            },
        );
    }
    for r in &w.finance.opening.commodities {
        marks.insert(
            ("Commodity".into(), r.ticker.clone()),
            Mark {
                cap: r.asset.market_cap,
                change: r.asset.aenderung,
                ..Default::default()
            },
        );
    }
    for r in &w.finance.market.cryptos {
        marks.insert(
            ("Crypto".into(), r.ticker.clone()),
            Mark {
                cap: r.asset.market_cap,
                change: r.asset.aenderung,
                ..Default::default()
            },
        );
    }
    for r in &w.finance.market.indices {
        let dividend=r.asset.constituents.0.iter().map(|(id,weight)|weight*marks.get(&("Stock".into(),id.clone())).map_or(0.,|m|m.dividend)).sum();
        marks.insert(
            ("Index".into(), r.ticker.clone()),
            Mark {
                cap: r.asset.market_cap,
                change: r.asset.aenderung,
                members: r.asset.constituents.0.clone(),
                currency: r.asset.land.clone(),
                dividend,
                ..Default::default()
            },
        );
    }
    for b in &w.finance.bonds.bonds {
        marks.insert(("Bond".into(), b.symbol.clone()), bond_mark(b));
    }
    marks
}
fn resolve<'a>(
    cache: &'a FundCache,
    marks: &'a HashMap<Key, Mark>,
    r: &Resolved,
) -> Option<&'a Mark> {
    if cache.current.get(&r.key) == Some(&r.id) {
        marks.get(&r.key)
    } else {
        cache.detached.get(&r.id)
    }
}
fn pressure(amount: f64, m: &Mark) -> f64 {
    if amount <= 0.0 {
        0.0
    } else {
        (amount / (m.cap.max(1.0) * 0.035).max(1.0) * 0.35).min(0.006)
    }
}
fn performance(h: &[PricePoint], points: usize) -> f64 {
    if h.len() < 2 {
        return 0.0;
    }
    let base = if points == 0 || h.len() <= points {
        h[0].close()
    } else {
        h[h.len() - points - 1].close()
    };
    if base != 0.0 {
        (h.last().unwrap().close() / base - 1.0) * 100.0
    } else {
        0.0
    }
}
fn performance_calendar(h:&[PricePoint],date:NaiveDate,months:u32)->f64 {
    if h.len()<2{return 0.;}
    let target=date.checked_sub_months(chrono::Months::new(months)).unwrap_or(date);
    let end=h.partition_point(|p|NaiveDate::parse_from_str(p.date(),"%d.%m.%Y").or_else(|_|NaiveDate::parse_from_str(p.date(),"%Y-%m-%d")).is_ok_and(|d|d<=target));
    let base=h[end.saturating_sub(1)].close();
    if base>0.{(h.last().unwrap().close()/base-1.)*100.}else{0.}
}
fn etf(kind: &str) -> bool {
    matches!(
        kind,
        "ETF" | "Short ETF" | "Leveraged ETF" | "Short Leveraged ETF"
    )
}
/// Ephemeral positions for this fund step only. Preserve the first match used
/// by the original linear searches, including duplicate keys in old inputs.
fn first_positions<'a>(keys: impl Iterator<Item = &'a str>) -> HashMap<String, usize> {
    let mut positions = HashMap::with_capacity(keys.size_hint().0);
    for (position, key) in keys.enumerate() {
        positions.entry(key.to_owned()).or_insert(position);
    }
    positions
}
fn rebalance(row: &mut fund_opening::ListedFund, month:i32, rng:&mut crate::python_random::PythonRandom,
    market:&crate::market_opening::MarketOpening, bonds:&crate::bond_opening::BondOpening,
    commodities:&[crate::goods_opening::ListedCommodity], fx:Option<&std::collections::BTreeMap<String,f64>>,cache:&mut FundCache)->bool {
    let f=&mut row.asset;
    if !f.rebalance_quarterly || month-f.last_rebalance_month<3 {return false;}

            let selection = FundSelection {
                fund_type: f.fund_type.clone(),
                strategy: f.strategy.clone(),
                ziel: f.ziel.clone(),
                branche: f.branche.clone(),
                tracked_index: f.tracked_index.clone(),
            };
            let previous: HashMap<_, _> = f
                .holdings
                .entries
                .iter()
                .map(|h| ((h.asset_type.clone(), h.ticker.clone()), h.weight))
                .collect();
            let next = fund_opening::select_underlyings_in_currency(
                market,
                bonds,
                commodities,
                &selection, fx,
            );
            let following: HashMap<_, _> = next
                .iter()
                .map(|h| ((h.asset_type.clone(), h.ticker.clone()), h.weight))
                .collect();
            if etf(&f.fund_type) || previous.is_empty() {
                f.cash_allocation = 0.0;
            } else {
                let mut keys: Vec<_> = previous.keys().chain(following.keys()).cloned().collect();
                keys.sort();
                keys.dedup();
                let turnover = sum(keys.iter().map(|key| {
                    (following.get(key).copied().unwrap_or(0.0)
                        - previous.get(key).copied().unwrap_or(0.0))
                    .abs()
                })) / 2.0;
                f.cash_allocation = f
                    .cash_allocation
                    .max(turnover * rng.uniform(0.10, 0.28))
                    .min(0.16);
            }
            f.holdings.entries = next;
            f.last_rebalance_month = month;
            f.allocations_dirty = true;
            f.distribution_yield_dirty = true;
            
            cache.resolved.remove(&row.ticker);
            cache.targets.remove(&row.ticker);
            for h in &f.holdings.entries {
                let key = (h.asset_type.clone(), h.ticker.clone());
                if let Some(id) = cache.current.get(&key) {
                    cache.assets.insert(key, *id);
                }
            }
    true
}
fn reinvest_cash(f:&mut fund_opening::Fund,rng:&mut crate::python_random::PythonRandom){
    if etf(&f.fund_type) || f.cash_allocation<=0.0001 {f.cash_allocation=0.;}
    else {f.cash_allocation=(f.cash_allocation-rng.uniform(0.0010,0.0040)).max(0.);}
}

pub fn update(w: &mut GenesisWorld, date: NaiveDate) {
    let total_return=crate::fund_returns::enabled(w);
    if total_return && w.daily.fund_cache.last_return_close.is_some_and(|d|d>=date.num_days_from_ce()){return;}
    let coupons=if total_return{coupon_marks(w,date)}else{Default::default()};

    let nav_floor=if crate::bank_resolution::enabled(w){0.}else{1.};
    let profile = std::env::var_os("KM_LOOKUP_PROFILE").is_some();
    let timer = profile.then(std::time::Instant::now);
    let month = date.year() * 12 + date.month() as i32;
    let label = date_label(date);
    let mut cache = std::mem::take(&mut w.daily.fund_cache);
    let stocks = first_positions(w.finance.market.companies.iter().map(|r| r.ticker.as_str()));
    let marks = lookup(w);
    for key in marks.keys() {
        if !cache.current.contains_key(key) {
            cache.next += 1;
            cache.current.insert(key.clone(), cache.next);
        }
    }
    if cache.signature.is_empty() || w.finance.fund_runtime_cache_dirty {
        let signature: Vec<_> = w
            .finance
            .funds
            .iter()
            .map(|f| {
                (
                    f.ticker.clone(),
                    f.asset
                        .holdings
                        .entries
                        .iter()
                        .map(|h| ((h.asset_type.clone(), h.ticker.clone()), h.weight))
                        .collect(),
                )
            })
            .collect();
        if cache.signature.is_empty() || cache.signature != signature {
            cache.assets.clear();
            for (_, holdings) in &signature {
                for (key, _) in holdings {
                    if let Some(id) = cache.current.get(key) {
                        cache.assets.insert(key.clone(), *id);
                    }
                }
            }
            cache.signature = signature;
        }
    }
    w.finance.fund_runtime_cache_dirty = false;
    if let Some(timer)=timer {w.daily.phase_timings.push(("fund_inputs".into(),timer.elapsed().as_secs_f64()*1000.));}
    let timer = profile.then(std::time::Instant::now);
    let mut flows: Vec<(Key, f64)> = vec![];
    // Keep first-seen order and the exact += sequence in the authoritative Vec.
    // The map is only a position lookup; never iterate it to apply flows.
    let mut flow_positions: HashMap<Key, usize> = HashMap::new();
    let mut dead = HashSet::new();
    for row in &mut w.finance.funds {
        if !total_return {w.finance.fund_runtime_cache_dirty |= rebalance(row,month,&mut w.rng,&w.finance.market,&w.finance.bonds,&w.finance.opening.commodities,None,&mut cache);reinvest_cash(&mut row.asset,&mut w.rng);}
        let f = &mut row.asset;
        if !cache.resolved.contains_key(&row.ticker) {
            let refs = f
                .holdings
                .entries
                .iter()
                .filter_map(|h| {
                    let key = (h.asset_type.clone(), h.ticker.clone());
                    cache.assets.get(&key).map(|id| Resolved {
                        key,
                        id: *id,
                        weight: h.weight,
                    })
                })
                .collect();
            cache.resolved.insert(row.ticker.clone(), refs);
        }
        let mut weighted = 0.0;
        let mut accrual=0.0;
        for r in &cache.resolved[&row.ticker] {
            if let Some(m) = resolve(&cache, &marks, r) {
                if r.key.0=="Bond"{accrual+=r.weight*m.yield_rate/264.0;}
                let change = if r.key.0 == "Bond" {
                    (if m.ordinal == date.num_days_from_ce() {
                        m.change / 100.0
                    } else {
                        0.0
                    }) + m.yield_rate / 264.0
                } else {
                    m.change / 100.0
                };
                weighted += r.weight * change;
            }
        }
        if matches!(
            f.fund_type.as_str(),
            "Short ETF" | "Leveraged ETF" | "Short Leveraged ETF"
        ) {
            weighted *= f.leverage;
        }
        let mut daily = weighted * (1.0 - f.cash_allocation);
        let mut management=0.;
        if !etf(&f.fund_type) {
            let skill = 1.0 + (f.aum / f.target_aum.max(1.0) - 0.4).max(0.0).min(0.8);
            management=w.rng.uniform(-0.0008, 0.0010) * skill;
            daily += management;
        }
        // A contractual principal loss is not refunded by the ordinary daily
        // market-return clamp. Hourly NAV already receives it through prices.
        let credit=cache.sovereign_returns.get(&row.ticker).copied().unwrap_or(0.)*(1.-f.cash_allocation);
        daily = (daily-credit).clamp(-0.08, 0.08)+credit;
        let active_bonus=if total_return {
            management
        }else{daily-weighted*(1.0-f.cash_allocation)};
        let old = f.kurs;
        let old_aum = f.aum;
        if let Some(c)=&mut w.daily.clock{
            if let Some(base)=c.fund_base.get(&row.ticker){
                let nav=if total_return {
                    let fx=base.fx/crate::investor_market::currency_strength(&w.finance.opening.waehrungen_staerke,&f.land);
                    let coupon:f64=base.holdings.iter().map(|(key,old,weight)|weight*coupons.get(key).copied().unwrap_or(0.)/old*fx).sum();
                    c.nav.get(&row.ticker).copied().unwrap_or(base.nav)+base.nav*(active_bonus+coupon*(1.-base.cash)*base.leverage)
                }else{c.nav.get(&row.ticker).copied().unwrap_or(base.nav)*(1.0+active_bonus+accrual*(1.0-f.cash_allocation))};
                c.nav.insert(row.ticker.clone(),nav.max(nav_floor));
                daily=if total_return{nav.max(nav_floor)/base.nav-1.}else{(nav/base.nav-1.0).clamp(-0.99,100.0)};
            }
        }else{f.kurs = (old * (1.0 + daily)).max(1.0);}
        if w.daily.clock.is_none(){f.aenderung = if old > 0.0 {
            (f.kurs - old) / old * 100.0
        } else {
            0.0
        };
        }
        let target = f.target_aum.max(fund_opening::MINIMUM_AUM);
        let issuer = stocks.get(&f.issuer).map_or(0.0, |&position| w.finance.market.companies[position].asset.aenderung);
        let issuer_strength = 1.0 + (issuer / 100.0).clamp(-0.25, 0.35);
        let performance_pull = (daily * 0.45).clamp(-0.012, 0.016);
        let opportunity = ((target - old_aum) / target * 0.006).clamp(-0.010, 0.018);
        let creation = if old_aum < target {
            target * 0.00022
        } else {
            0.0
        };
        let flow = old_aum * (performance_pull + opportunity) * issuer_strength + creation;
        f.aum = (old_aum * (1.0 + daily) + flow).max(0.0);
        f.aum_change = if old_aum > 0.0 {
            (f.aum - old_aum) / old_aum * 100.0
        } else {
            0.0
        };
        f.market_cap = f.aum;
        if total_return {w.finance.fund_runtime_cache_dirty |= rebalance(row,month,&mut w.rng,&w.finance.market,&w.finance.bonds,&w.finance.opening.commodities,if total_return{Some(&w.finance.opening.waehrungen_staerke)}else{None},&mut cache);}
        let f = &mut row.asset;
        if total_return {reinvest_cash(f,&mut w.rng);}
        if flow > 0.0 {
            if !cache.targets.contains_key(&row.ticker) {
                let targets = f
                    .holdings
                    .entries
                    .iter()
                    .filter_map(|h| {
                        let key = (h.asset_type.clone(), h.ticker.clone());
                        let id = *cache.current.get(&key)?;
                        let m = marks.get(&key)?;
                        Some(Target {
                            reference: Resolved {
                                key,
                                id,
                                weight: h.weight,
                            },
                            members: m
                                .members
                                .iter()
                                .filter(|(t, _)| marks.contains_key(&("Stock".into(), t.clone())))
                                .map(|(t, _)| t.clone())
                                .collect(),
                        })
                    })
                    .collect();
                cache.targets.insert(row.ticker.clone(), targets);
            }
            for t in &cache.targets[&row.ticker] {
                let r = &t.reference;
                let Some(m) = resolve(&cache, &marks, r) else {
                    continue;
                };
                let mut add = |key: Key, value: f64| {
                    if let Some(&position) = flow_positions.get(&key) {
                        flows[position].1 += value;
                    } else {
                        flow_positions.insert(key.clone(), flows.len());
                        flows.push((key, value));
                    }
                };
                if r.key.0 == "Index" {
                    for ticker in &t.members {
                        if let Some(stock) = marks.get(&("Stock".into(), ticker.clone())) {
                            let weight = m
                                .members
                                .iter()
                                .find(|p| p.0 == *ticker)
                                .map_or(0.0, |p| p.1);
                            add(
                                ("Stock".into(), ticker.clone()),
                                pressure(flow * r.weight * weight * if total_return{crate::investor_market::currency_strength(&w.finance.opening.waehrungen_staerke,&f.land)/crate::investor_market::currency_strength(&w.finance.opening.waehrungen_staerke,&stock.currency)}else{1.}, stock),
                            );
                        }
                    }
                } else {
                    add(r.key.clone(), pressure(flow * r.weight * if total_return{crate::investor_market::currency_strength(&w.finance.opening.waehrungen_staerke,&f.land)/crate::investor_market::currency_strength(&w.finance.opening.waehrungen_staerke,&m.currency)}else{1.}, m));
                }
            }
        }
        let inception = NaiveDate::parse_from_str(&f.inception_date[..10], "%Y-%m-%d").unwrap();
        f.fund_age_months = ((date.year() - inception.year()) * 12 + date.month() as i32
            - inception.month() as i32)
            .max(0);
        let cash = if f.fund_type == "ETF" {
            0.0
        } else {
            f.cash_allocation.clamp(0.0, 0.30)
        };
        let refresh = f.allocations_dirty
            || f.live
                .as_ref()
                .is_none_or(|l| (l.allocation_cash - cash).abs() >= 0.00001);
        if refresh {
            let totals = f.holdings.totals();
            let invested = sum(totals.values().copied());
            let invested = if invested == 0.0 { 1.0 } else { invested };
            f.equity_allocation = totals["equity"] / invested * (1.0 - cash);
            f.bond_allocation = totals["bond"] / invested * (1.0 - cash);
            f.commodity_allocation = totals["commodity"] / invested * (1.0 - cash);
            f.crypto_allocation = totals["crypto"] / invested * (1.0 - cash);
            f.allocations_dirty = false;
        }
        f.cash_allocation = cash;
        f.performance_1m = if total_return{performance_calendar(&f.historie,date,1)}else{performance(&f.historie,22)};
        f.performance_6m = if total_return{performance_calendar(&f.historie,date,6)}else{performance(&f.historie,132)};
        f.performance_1y = if total_return{performance_calendar(&f.historie,date,12)}else{performance(&f.historie,264)};
        f.performance_all = performance(&f.historie, f.historie.len().saturating_sub(1));
        let mut gross = f
            .live
            .as_ref()
            .map_or(f.distribution_yield, |l| l.gross_distribution_yield);
        if f.distribution_yield_dirty
            || f.live
                .as_ref()
                .is_none_or(|l| l.distribution_yield_month != month)
        {
            let mut payout = 0.0;
            for h in &f.holdings.entries {
                if !matches!(h.asset_type.as_str(), "Stock" | "Bond") && !(total_return && h.asset_type=="Index") {
                    continue;
                }
                let key = (h.asset_type.clone(), h.ticker.clone());
                if let Some(id) = cache.assets.get(&key) {
                    let r = Resolved {
                        key,
                        id: *id,
                        weight: h.weight,
                    };
                    if let Some(m) = resolve(&cache, &marks, &r) {
                        payout += h.weight
                            * if h.asset_type != "Bond" {
                                m.dividend
                            } else if total_return {
                                m.nominal*m.coupon/(m.cap/1_000_000.).max(1e-12)
                            } else {
                                m.coupon
                            };
                    }
                }
            }
            gross = payout.max(0.0);
            f.distribution_yield = if total_return{payout*(1.-cash)*f.leverage}else{(payout*(1.-cash)).max(0.)};
            f.distribution_yield_dirty = false;
        } else {
            f.distribution_yield = if total_return{gross*(1.-cash)*f.leverage}else{(gross*(1.-cash)).max(0.)};
        }
        f.live = Some(FundLive {
            allocation_cash: cash,
            distribution_yield_month: month,
            gross_distribution_yield: gross,
        });
        if w.daily.clock.is_none(){append_price(&mut f.historie, old, f.kurs, &label, daily.abs(), 1040);}
        crate::history_buffer::push(&mut f.aum_history,(f.aum,label.clone(),String::new()),1040);
        if f.aum < fund_opening::MINIMUM_AUM && f.fund_age_months >= 18 && f.performance_1y < -18.0
        {
            dead.insert(row.ticker.clone());
        }
    }
    if let Some(timer)=timer {w.daily.phase_timings.push(("fund_calculation".into(),timer.elapsed().as_secs_f64()*1000.));}
    let timer = profile.then(std::time::Instant::now);
    let commodities = first_positions(w.finance.opening.commodities.iter().map(|r| r.ticker.as_str()));
    let cryptos = first_positions(w.finance.market.cryptos.iter().map(|r| r.ticker.as_str()));
    let bonds = first_positions(w.finance.bonds.bonds.iter().map(|r| r.symbol.as_str()));
    for (key, pressure) in flows {
        let id = if key.0 == "Stock" {
            cache.current.get(&key)
        } else {
            cache.assets.get(&key)
        }
        .copied();
        let Some(id) = id else {
            continue;
        };
        if cache.current.get(&key) != Some(&id) {
            if let Some(mark) = cache.detached.get_mut(&id) {
                mark.pressure += pressure;
                mark.news = (mark.news + pressure).min(0.035);
            }
            continue;
        }
        match key.0.as_str() {
            "Stock" => {
                if let Some(r) = stocks.get(&key.1).and_then(|&i| w.finance.market.companies.get_mut(i))
                {
                    r.asset
                        .live
                        .get_or_insert_with(Default::default)
                        .fund_flow_pressure += pressure;
                    r.asset.news_momentum = (r.asset.news_momentum + pressure).min(0.035);
                }
            }
            "Commodity" => {
                if let Some(r) = commodities.get(&key.1).and_then(|&i| w.finance.opening.commodities.get_mut(i))
                {
                    r.asset
                        .live
                        .get_or_insert_with(Default::default)
                        .fund_flow_pressure += pressure;
                    r.asset.news_momentum = (r.asset.news_momentum + pressure).min(0.035);
                }
            }
            "Crypto" => {
                if let Some(r) = cryptos.get(&key.1).and_then(|&i| w.finance.market.cryptos.get_mut(i))
                {
                    r.asset
                        .live
                        .get_or_insert_with(Default::default)
                        .fund_flow_pressure += pressure;
                    r.asset.news_momentum =
                        Some((r.asset.news_momentum.unwrap_or(0.0) + pressure).min(0.035));
                }
            }
            "Bond" => {
                if let Some(b) = bonds.get(&key.1).and_then(|&i| w.finance.bonds.bonds.get_mut(i)) {
                    let f = b.flow.get_or_insert(BondFlow {
                        fund_flow_pressure: 0.0,
                        news_momentum: 0.0,
                    });
                    f.fund_flow_pressure += pressure;
                    f.news_momentum = (f.news_momentum + pressure).min(0.035);
                }
            }
            _ => {}
        }
    }
    if let Some(timer)=timer {w.daily.phase_timings.push(("fund_apply_flows".into(),timer.elapsed().as_secs_f64()*1000.));}
    if !dead.is_empty() {
        w.finance.funds.retain(|r| !dead.contains(&r.ticker));
        for t in &dead {
            cache.resolved.remove(t);
            cache.targets.remove(t);
        }
        w.finance.fund_runtime_cache_dirty = true;
        let new = fund_opening::initialize_missing_funds(
            &mut w.rng,
            &w.finance.market,
            &w.finance.bonds,
            &w.finance.opening.commodities,
            &w.finance.funds,
            date, if total_return{Some(&w.finance.opening.waehrungen_staerke)}else{None},
        );
        w.finance.funds.extend(new);
    }
    let mut used: HashSet<_> = cache.assets.values().copied().collect();
    used.extend(cache.resolved.values().flatten().map(|r| r.id));
    used.extend(cache.targets.values().flatten().map(|r| r.reference.id));
    cache.detached.retain(|id, _| used.contains(id));
    cache.current.retain(|key, _| marks.contains_key(key));
    if total_return{cache.last_return_close=Some(date.num_days_from_ce());}
    w.daily.fund_cache = cache;
    retire_empty_funds(w);
}
