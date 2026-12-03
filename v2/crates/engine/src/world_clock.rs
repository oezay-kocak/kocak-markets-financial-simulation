//! Bounded intraday market state; one UTC clock, no individual schedules.
use crate::{daily_types::PricePoint, world_start::GenesisWorld};
use chrono::{Datelike, Duration, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    collections::{BTreeMap, VecDeque},
    sync::OnceLock,
};

#[derive(Deserialize)]
pub struct Exchange {
    pub country: String,
    pub iso: String,
    pub zone: String,
    pub offset_minutes: i32,
}
#[derive(Deserialize)]
struct Exchanges {
    countries: Vec<Exchange>,
}
pub fn exchanges() -> &'static [Exchange] {
    static DATA: OnceLock<Exchanges> = OnceLock::new();
    &DATA
        .get_or_init(|| {
            serde_json::from_str(include_str!("../data/w08-exchanges.json"))
                .expect("Pinned exchanges")
        })
        .countries
}
pub fn offset(country: &str) -> i32 {
    exchanges()
        .iter()
        .find(|e| e.country == country)
        .map_or(0, |e| e.offset_minutes)
}
fn weekday(t: NaiveDateTime) -> bool {
    t.weekday().number_from_monday() <= 5
}
pub fn national_open(t: NaiveDateTime, country: &str) -> bool {
    let t = t + Duration::minutes(offset(country) as i64);
    weekday(t) && (9..17).contains(&t.hour())
}
pub fn global_open(t: NaiveDateTime) -> bool {
    weekday(t)
}
pub fn fraction(t: NaiveDateTime, country: &str) -> f64 {
    // At most four 15-minute pieces: all pinned standard offsets are quarters.
    (0..(interval_minutes()/15))
        .filter(|i| national_open(t + Duration::minutes(i * 15), country))
        .count() as f64
        / 32.0
}
pub fn global_fraction(t: NaiveDateTime) -> f64 {
    if global_open(t) { continuous_fraction() } else { 0.0 }
}
pub fn now(w: &GenesisWorld) -> NaiveDateTime {
    if let Some(t)=SEGMENT.with(|v|v.get().map(|p|p.0)){return t;}
    crate::daily::today(w)
        .and_hms_opt(w.daily.clock.as_ref().map_or(0, |c| c.hour) as u32, 0, 0)
        .unwrap()
}
pub fn step_id(w: &GenesisWorld) -> u64 {
    w.daily
        .clock
        .as_ref()
        .map_or(w.daily.trading_days, |c| c.step)
}
thread_local!{static SEGMENT:Cell<Option<(NaiveDateTime,i64)>>=const{Cell::new(None)};}
pub fn interval_minutes()->i64{SEGMENT.with(|v|v.get().map_or(60,|p|p.1))}
pub fn continuous_fraction()->f64{interval_minutes() as f64/1440.0}
struct SegmentScope(Option<(NaiveDateTime,i64)>);
impl SegmentScope{fn new(at:NaiveDateTime,minutes:i64)->Self{Self(SEGMENT.with(|v|v.replace(Some((at,minutes)))))} }
impl Drop for SegmentScope{fn drop(&mut self){SEGMENT.with(|v|v.set(self.0));}}
thread_local! {static FRACTION:Cell<Option<f64>>=const{Cell::new(None)};}
pub fn active_fraction() -> Option<f64> {
    FRACTION.with(Cell::get)
}
pub fn set_fraction(f: f64) {
    FRACTION.with(|v| v.set(Some(f)));
}
pub struct MarketScope(Option<f64>);
impl MarketScope {
    pub fn new(f: f64) -> Self {
        Self(FRACTION.with(|v| v.replace(Some(f))))
    }
}
impl Drop for MarketScope {
    fn drop(&mut self) {
        FRACTION.with(|v| v.set(self.0));
    }
}
pub fn decay(d: f64) -> f64 {
    active_fraction().map_or(d, |f| d.powf(f))
}
pub fn approach(a: f64) -> f64 {
    active_fraction().map_or(a, |f| 1.0 - (1.0 - a).powf(f))
}
pub fn probability(p: f64) -> f64 {
    active_fraction().map_or(p, |f| 1.0 - (1.0 - p.clamp(0.0, 1.0)).powf(f))
}
/// Preserve daily log-return mean and variance for the signed innovation.
pub fn log_return(vol: f64, direction: f64, chance: f64, drift: f64) -> f64 {
    let Some(f) = active_fraction() else {
        return vol * direction + drift;
    };
    let mean = (2.0 * chance.clamp(0.005, 0.995) - 1.0) * vol;
    (mean + drift) * f + (vol * direction - mean) * f.sqrt()
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bar {
    pub key: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
}
impl Bar {
    fn new(key: String, open: f64, close: f64) -> Self {
        Self {
            key,
            open,
            close,
            high: open.max(close),
            low: open.min(close),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hour {
    pub at: String,
    pub bars: Vec<Bar>,
    pub fx: BTreeMap<String, f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundBase {
    pub nav: f64,
    pub holdings: Vec<(String, f64, f64)>,
    pub cash: f64,
    pub leverage: f64,
    pub fx: f64,
    pub income: f64,
    pub date: i32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Clock {
    pub version: u32,
    pub hour: u8,
    pub step: u64,
    pub begun: bool,
    pub hours: VecDeque<crate::shared_state::Shared<Hour>>,
    pub day: BTreeMap<String, Bar>,
    pub fund_base: BTreeMap<String, FundBase>,
    pub nav: BTreeMap<String, f64>,
    pub receivables: BTreeMap<String, f64>,
    #[serde(default)]
    pub fund_dividends: BTreeMap<String, f64>,
}
impl Default for Clock {
    fn default() -> Self {
        Self {
            version: 1,
            hour: 0,
            step: 0,
            begun: false,
            hours: VecDeque::new(),
            day: BTreeMap::new(),
            fund_base: BTreeMap::new(),
            nav: BTreeMap::new(),
            receivables: BTreeMap::new(),
            fund_dividends: BTreeMap::new(),
        }
    }
}
pub fn key(kind: &str, ticker: &str) -> String {
    format!("{kind}:{ticker}")
}
pub fn prices(w: &GenesisWorld) -> BTreeMap<String, f64> {
    let mut p = BTreeMap::new();
    for r in &w.finance.market.companies {
        p.insert(key("Stock", &r.ticker), r.asset.kurs);
    }
    for r in &w.finance.market.cryptos {
        p.insert(key("Crypto", &r.ticker), r.asset.kurs);
    }
    for r in &w.finance.opening.commodities {
        p.insert(key("Commodity", &r.ticker), r.asset.kurs);
    }
    for r in &w.finance.market.indices {
        p.insert(key("Index", &r.ticker), r.asset.kurs);
    }
    for r in &w.finance.funds {
        p.insert(key("Fund", &r.ticker), r.asset.kurs);
    }
    for r in &w.finance.bonds.bonds {
        p.insert(key("Bond", &r.symbol), r.price);
    }
    for r in &w.derivatives {
        p.insert(key("Derivative", &r.ticker), r.asset.kurs);
    }
    p
}
pub fn instrument_country<'a>(w: &'a GenesisWorld, kind: &str, ticker: &str) -> Option<&'a str> {
    match kind {
        "Stock" => w
            .finance
            .market
            .companies
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| r.asset.land.as_str()),
        "Index" => w
            .finance
            .market
            .indices
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| r.asset.land.as_str()),
        "Fund" => w
            .finance
            .funds
            .iter()
            .find(|r| r.ticker == ticker)
            .map(|r| {
                w.finance
                    .market
                    .companies
                    .iter()
                    .find(|c| c.ticker == r.asset.issuer)
                    .map_or(r.asset.ziel.as_str(), |c| c.asset.land.as_str())
            }),
        "Bond" => w
            .finance
            .bonds
            .bonds
            .iter()
            .find(|r| r.symbol == ticker)
            .map(|r| r.region.as_str()),
        "Derivative" => w.derivatives.iter().find(|r| r.ticker == ticker).map(|r| {
            r.asset
                .terms
                .underlying
                .as_deref()
                .and_then(|k| {
                    if crate::countries::reference(k).is_some() {
                        Some(k)
                    } else {
                        w.finance
                            .market
                            .indices
                            .iter()
                            .find(|i| i.ticker == k)
                            .map(|i| i.asset.land.as_str())
                    }
                })
                .unwrap_or(&r.asset.land)
        }),
        _ => None,
    }
}
pub fn open(w: &GenesisWorld, kind: &str, ticker: &str) -> bool {
    if kind=="Stock" && (crate::mergers::is_merged(w,ticker)||crate::mergers::stopped(w,ticker)){return false;}
    if w.daily.clock.is_none() {
        return true;
    }
    let t = now(w);
    if kind == "Crypto" {
        return true;
    }
    if kind == "Derivative" {
        if let Some(r) = w.derivatives.iter().find(|r| r.ticker == ticker) {
            let terms = &r.asset.terms;
            if let Some(code) = &terms.underlying {
                if let Some(i) = w.finance.market.indices.iter().find(|i| i.ticker == *code) {
                    return national_open(t, &i.asset.land);
                }
            }
        }
    }
    instrument_country(w, kind, ticker)
        .filter(|c| crate::countries::reference(c).is_some())
        .map_or_else(|| global_open(t), |c| national_open(t, c))
}
pub fn market_status(w: &GenesisWorld, kind: &str, ticker: &str) -> serde_json::Value {
    if w.daily.clock.is_none() {
        return serde_json::Value::Null;
    }
    let t = now(w);
    let country = instrument_country(w, kind, ticker).unwrap_or("GD");
    let ex = exchanges().iter().find(|e| e.country == country);
    let local = t + Duration::minutes(ex.map_or(0, |e| e.offset_minutes) as i64);
    let opened = open(w, kind, ticker);
    let mut next = t;
    if !opened {
        for _ in 0..8 * 24 * 4 {
            next += Duration::minutes(15);
            let ok = if kind == "Crypto" {
                true
            } else if ex.is_some() {
                national_open(next, country)
            } else {
                global_open(next)
            };
            if ok {
                break;
            }
        }
    }
    let k = key(kind, ticker);
    let last = w
        .daily
        .clock
        .as_ref()
        .unwrap()
        .hours
        .iter()
        .rev()
        .find(|h| h.bars.iter().any(|b| b.key == k))
        .map(|h| h.at.clone());
    serde_json::json!({"open":opened,"local_time":local.format("%Y-%m-%d %H:%M").to_string(),"zone":ex.map_or("UTC",|e|e.zone.as_str()),"offset_minutes":ex.map_or(0,|e|e.offset_minutes),"next_open":if opened||(kind=="Stock"&&(crate::mergers::is_merged(w,ticker)||crate::mergers::stopped(w,ticker))){None}else{Some(next.format("%Y-%m-%dT%H:%M:%S").to_string())},"last_price_at":last,"nav":w.daily.clock.as_ref().unwrap().nav.get(ticker)})
}
pub fn require_open(w: &GenesisWorld, kind: &str, ticker: &str) -> Result<(), String> {
    if open(w, kind, ticker) {
        Ok(())
    } else {
        Err("Der Markt ist geschlossen. Bitte bis zur nächsten Sitzung warten.".into())
    }
}
pub fn begin_funds(w: &mut GenesisWorld) {
    let date=now(w).date().num_days_from_ce();
    if crate::fund_returns::enabled(w) && w.daily.clock.as_ref().is_some_and(|c|c.fund_base.values().next().is_some_and(|b|b.date==date)){return;}
    crate::fund_daily::clear_sovereign_returns(&mut w.daily.fund_cache);
    let total_return = crate::fund_returns::enabled(w);
    let mut p = if total_return { crate::fund_returns::marks(w) } else { prices(w) };
    if !total_return { crate::fund_daily::archived_bond_prices(&w.daily.fund_cache,&mut p); }
    let c = w.daily.clock.as_mut().unwrap();
    c.fund_base.clear();
    let existing: std::collections::HashSet<_> =
        w.finance.funds.iter().map(|f| f.ticker.as_str()).collect();
    c.nav.retain(|k, _| existing.contains(k.as_str()));
    for r in &w.finance.funds {
        let f = &r.asset;
        let nav = c.nav.get(&r.ticker).copied().unwrap_or(f.kurs);
        c.fund_base.insert(
            r.ticker.clone(),
            FundBase {
                nav,
                date,
                fx: if total_return { crate::investor_market::currency_strength(&w.finance.opening.waehrungen_staerke, &f.land) } else { 1. },
                income: if total_return { f.holdings.entries.iter().map(|h| {
                    let k=key(&h.asset_type,&h.ticker);
                    let dividend = c.fund_dividends.get(&k).copied().unwrap_or(0.0);
                    p.get(&k).filter(|v| **v>0.).map_or(0.,|price|h.weight * dividend / (price + dividend))
                }).sum() } else { 0. },
                cash: f.cash_allocation,
                leverage: if matches!(
                    f.fund_type.as_str(),
                    "Short ETF" | "Leveraged ETF" | "Short Leveraged ETF"
                ) {
                    f.leverage
                } else {
                    1.0
                },
                holdings: f
                    .holdings
                    .entries
                    .iter()
                    .filter_map(|h| {
                        let k = key(&h.asset_type, &h.ticker);
                        let dividend = if total_return { c.fund_dividends.get(&k).copied().unwrap_or(0.0) } else { 0.0 };
                        p.get(&k).filter(|v| **v > 0.0).map(|v| (k, *v + dividend, h.weight))
                    })
                    .collect(),
            },
        );
    }
}
pub fn mark_funds(w: &mut GenesisWorld) {
    if crate::fund_returns::enabled(w) && w.daily.fund_cache.last_return_close==Some(now(w).date().num_days_from_ce()){return;}
    let nav_floor=if crate::bank_resolution::enabled(w){0.}else{1.};
    let total_return = crate::fund_returns::enabled(w);
    let mut p = if total_return { crate::fund_returns::marks(w) } else { prices(w) };
    if !total_return { crate::fund_daily::archived_bond_prices(&w.daily.fund_cache,&mut p); }
    let t = now(w);
    let domiciles: std::collections::HashMap<_, _> = w
        .finance
        .market
        .companies
        .iter()
        .map(|c| (c.ticker.as_str(), c.asset.land.as_str()))
        .collect();
    let c = w.daily.clock.as_mut().unwrap();
    for r in &mut w.finance.funds {
        if let Some(b) = c.fund_base.get(&r.ticker) {
            let fx = if total_return { b.fx / crate::investor_market::currency_strength(&w.finance.opening.waehrungen_staerke,&r.asset.land) } else { 1. };
            let ret = (b
                .holdings
                .iter()
                .map(|(k, old, weight)| weight * (p.get(k).copied().unwrap_or(*old) / old * fx - 1.0))
                .sum::<f64>() + b.income * fx)
                * (1.0 - b.cash)
                * b.leverage;
            let nav = (b.nav * (1.0 + ret)).max(nav_floor);
            c.nav.insert(r.ticker.clone(), nav);
            let domicile = domiciles
                .get(r.asset.issuer.as_str())
                .copied()
                .unwrap_or(&r.asset.ziel);
            let f = if crate::countries::reference(domicile).is_some() {
                fraction(t, domicile)
            } else {
                global_fraction(t)
            };
            if f > 0.0 {
                r.asset.kurs = nav;
            }
        }
    }
    crate::fund_daily::retire_empty_funds(w);
}
fn capture(w: &mut GenesisWorld, before: BTreeMap<String, f64>, at: NaiveDateTime, extrema:BTreeMap<String,(f64,f64)>) {
    let after = prices(w);
    let mut bars = Vec::new();
    let country_f: std::collections::HashMap<_, _> = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| (c.country.as_str(), fraction(at, &c.country)))
        .collect();
    let mut active = std::collections::HashSet::new();
    for r in &w.finance.market.companies {
        if country_f.get(r.asset.land.as_str()).copied().unwrap_or(0.0) > 0.0 {
            active.insert(key("Stock", &r.ticker));
        }
    }
    for r in &w.finance.bonds.bonds {
        if country_f.get(r.region.as_str()).copied().unwrap_or(0.0) > 0.0 {
            active.insert(key("Bond", &r.symbol));
        }
    }
    for (k, p) in after {
        let (kind, _ticker) = k.split_once(':').unwrap();
        let traded = match kind {
            "Crypto" => true,
            "Stock" => active.contains(&k) || p != before.get(&k).copied().unwrap_or(p),
            "Bond" => active.contains(&k),
            "Fund" | "Derivative" | "Index" => p != before.get(&k).copied().unwrap_or(p),
            _ => global_open(at),
        };
        if traded {
            let mut bar=Bar::new(k.clone(),before.get(&k).copied().unwrap_or(p),p);if let Some((low,high))=extrema.get(&k){bar.low=bar.low.min(*low);bar.high=bar.high.max(*high);}bars.push(bar);
        }
    }
    let mut fx = BTreeMap::new();
    if global_open(at) {
        for c in &w.finance.opening.countries {
            fx.insert(
                c.country.clone(),
                crate::investor_market::strength(w, &c.country),
            );
        }
        fx.insert("GD".into(), crate::investor_market::strength(w, "GD"));
    }
    let c = w.daily.clock.as_mut().unwrap();
    for b in &bars {
        c.day
            .entry(b.key.clone())
            .and_modify(|d| {
                d.high = d.high.max(b.high);
                d.low = d.low.min(b.low);
                d.close = b.close;
            })
            .or_insert_with(|| b.clone());
    }
    c.hours.push_back(Hour {
        at: (at + Duration::hours(1))
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string(),
        bars,
        fx,
    }.into());
    while c.hours.len() > 168 {
        c.hours.pop_front();
    }
}
pub fn close_prices(w: &mut GenesisWorld) {
    let label = crate::daily::date_label(crate::daily::today(w));
    let day = &w.daily.clock.as_ref().unwrap().day;
    fn append(
        h: &mut Vec<PricePoint>,
        day: &BTreeMap<String, Bar>,
        k: String,
        label: &str,
        limit: usize,
    ) -> Option<f64> {
        let b = day.get(&k)?;
        crate::history_buffer::push(
            h,
            PricePoint::Ohlc((
                b.close,
                label.into(),
                Default::default(),
                b.open,
                b.high,
                b.low,
            )),
            limit,
        );
        Some((b.close / b.open - 1.0) * 100.0)
    }
    for r in &mut w.finance.market.companies {
        if let Some(v) = append(
            &mut r.asset.historie,
            day,
            key("Stock", &r.ticker),
            &label,
            520,
        ) {
            r.asset.aenderung = v;
        }
    }
    for r in &mut w.finance.market.cryptos {
        if let Some(v) = append(
            &mut r.asset.historie,
            day,
            key("Crypto", &r.ticker),
            &label,
            520,
        ) {
            r.asset.aenderung = v;
        }
    }
    for r in &mut w.finance.opening.commodities {
        if let Some(v) = append(
            &mut r.asset.historie,
            day,
            key("Commodity", &r.ticker),
            &label,
            520,
        ) {
            r.asset.aenderung = v;
        }
    }
    for r in &mut w.finance.market.indices {
        if let Some(v) = append(
            &mut r.asset.historie,
            day,
            key("Index", &r.ticker),
            &label,
            520,
        ) {
            r.asset.aenderung = v;
        }
    }
    for r in &mut w.derivatives {
        if let Some(v) = append(
            &mut r.asset.historie,
            day,
            key("Derivative", &r.ticker),
            &label,
            520,
        ) {
            r.asset.aenderung = v;
        }
    }
    for r in &mut w.finance.funds {
        if let Some(v) = append(
            &mut r.asset.historie,
            day,
            key("Fund", &r.ticker),
            &label,
            1040,
        ) {
            r.asset.aenderung = v;
        }
    }
    for r in &mut w.finance.bonds.bonds {
        if let Some(b) = day.get(&key("Bond", &r.symbol)) {
            crate::history_buffer::push(
                &mut r.historie,
                (b.close, label.clone(), String::new()),
                520,
            );
            r.aenderung = (b.close / b.open - 1.0) * 100.0;
        }
    }
    // Cross rates are one daily publication, not 37,442 new rows each hour.
    let strength = &w.finance.opening.waehrungen_staerke;
    for h in &mut w.finance.opening.forex_history {
        if let Some((a, b)) = h.pair.split_once('/') {
            let val = |s: &str| crate::investor_market::currency_strength(strength,s);
            crate::history_buffer::push(
                &mut h.points,
                (val(a) / val(b), label.as_str().into(), Default::default()),
                2,
            );
        }
    }
}
pub fn hour(w: &mut GenesisWorld) -> Result<(), String> {
    crate::daily::observer_guard(w)?;
    crate::stable_markets::validate(w)?;
    if !w.finance.opening.status.active {
        return Ok(());
    }
    let t = now(w);
    // Coarse generation changes the opening date before any real hour exists.
    if w.daily.clock.as_ref().unwrap().step==0&&w.daily.releases.as_ref().is_some_and(|s|s.start.get(..10)!=Some(&w.finance.opening.datum[..10])){crate::prices::initialize(w);crate::releases::initialize(w);crate::aggregate_activity::initialize(w)?;}
    let mut before_dividends = BTreeMap::new();
    if !w.daily.clock.as_ref().unwrap().begun {
        crate::daily::open_day(w)?;
        let investment = crate::investment_impulse::DayImpulses::capture(&w.finance, t.date());
        crate::bond_daily::update_with_investment(w, t.date(), &investment);
        before_dividends = freeze_events(w);
        begin_funds(w);
        w.daily.clock.as_mut().unwrap().begun = true;
    }
    let mut before=prices(w);
    before.extend(before_dividends);
    let end=t+Duration::hours(1);let mut cuts=if crate::releases::enabled(w){crate::releases::cuts(w,t,end)}else{vec![t,end]};cuts.extend(crate::mergers::cuts(w,t,end));cuts.sort();cuts.dedup();
    let mut extrema=BTreeMap::<String,(f64,f64)>::new();
    for pair in cuts.windows(2){
        crate::releases::process(w,pair[0]);
        crate::mergers::process(w,pair[0],&before);
        let _segment=SegmentScope::new(pair[0],(pair[1]-pair[0]).num_minutes());
        let investment=crate::investment_impulse::DayImpulses::capture(&w.finance,pair[0].date());
        let _scope=MarketScope::new(continuous_fraction());
        crate::market_daily::update_with_investment(w,pair[0].date(),&investment);
        crate::stable_markets::validate(w)?;
        crate::bond_daily::hourly(w,pair[0].date(),&investment);
        crate::derivative_daily::hourly(w,pair[0].date());
        mark_funds(w);
        crate::prices::observe(w,(pair[1]-pair[0]).num_minutes() as u32)?;
        crate::company_sales::accrue(w,(pair[1]-pair[0]).num_minutes() as u32);
        if cuts.len()>2{for(k,p)in prices(w){extrema.entry(k).and_modify(|(low,high)|{*low=low.min(p);*high=high.max(p);}).or_insert((p,p));}}
    }
    crate::mergers::process(w,end,&before);
    capture(w, before, t,extrema);
    update_day_changes(w);
    crate::investor_accounting::liquidations(w);
    let c = w.daily.clock.as_mut().unwrap();
    c.step += 1;
    c.hour += 1;
    if c.hour == 24 {
        for r in &mut w.finance.market.companies {
            crate::history_buffer::push(
                &mut r.asset.open_interest_history,
                (r.asset.long_interest, r.asset.short_interest),
                260,
            );
        }
        for r in &mut w.finance.market.cryptos {
            crate::history_buffer::push(
                &mut r.asset.open_interest_history,
                (r.asset.long_interest, r.asset.short_interest),
                260,
            );
        }
        close_prices(w);
        crate::fund_daily::update(w, t.date());
        let claims = std::mem::take(&mut w.daily.clock.as_mut().unwrap().receivables);
        for (currency, amount) in claims {
            crate::investor_trading::credit(w, &currency, amount);
        }
        crate::energy::close_day(w,t.date());
        crate::prices::close_day(w,t.date())?;
        crate::energy::after_prices(w,t.date());
        crate::company_sales::close_day(w,t.date());
        crate::daily::close_day(w)?;
        // Finish the old day's household cash before new monthly jobs/income.
        crate::aggregate_activity::close_day(w,t.date())?;
        // Set next month's property terms only after today's actual household
        // and issuer flows are closed. New rents cannot rewrite the last day.
        crate::property::close_day(w,t.date())?;
        let c = w.daily.clock.as_mut().unwrap();
        c.hour = 0;
        c.begun = false;
        c.day.clear();
        c.fund_base.clear();
        c.fund_dividends.clear();
        crate::mergers::close_due(w,end)?;
        crate::fiscal_policy::begin_day(&mut w.finance,end.date());
    }
    crate::releases::process(w,end);
    crate::stable_markets::validate(w)?;
    Ok(())
}
pub fn validate(w: &GenesisWorld) -> Result<(), String> {
    if crate::stable_markets::enabled(w) && w.finance.opening.waehrungen_staerke.get("GD")!=Some(&1.) {
        return Err("Ungültige feste GD-Recheneinheit.".into());
    }
    let required = w.config.country_catalog_version == 1
        && matches!(w.config.economic_model_version.as_str(),"hourly-world-v1"|"public-releases-v1"|"organic-prices-v1"|"regional-trade-v1"|"funded-companies-v1"|"aggregate-sales-v1"|"demand-led-v1" | "balanced-production-v1" | "matched-trade-v1" | "aggregate-property-v1" | "cash-mergers-v1" | "resource-reserves-v1" | "aggregate-energy-v1" | "financial-distress-v1" | "sovereign-restructuring-v1" | "bank-resolution-v1" | "aggregate-fiscal-policy-v1" | "coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1");
    let Some(c) = &w.daily.clock else {
        return if required {
            Err("Fehlende Weltuhr.".into())
        } else {
            Ok(())
        };
    };
    if c.version != 1
        || c.hour >= 24
        || c.step % 24 != c.hour as u64
        || c.step / 24 != w.daily.trading_days
        || c.hours.len() > 168
        || c.begun != (c.hour > 0)
        || c.day.len() > 200_000
    {
        return Err("Ungültige Weltuhr.".into());
    }
    let current = now(w);
    if c.fund_dividends.len() > 200_000 || c.fund_dividends.values().any(|v| !v.is_finite() || *v < 0.)
        || (!c.begun && !c.fund_dividends.is_empty()) {
        return Err("Ungültige thesaurierte Tageserträge.".into());
    }
    if crate::fund_returns::enabled(w) && (w.daily.fund_cache.last_return_close.is_some_and(|d|d>current.date().num_days_from_ce())
        || (c.step>=24 && w.daily.fund_cache.last_return_close!=current.date().pred_opt().map(|d|d.num_days_from_ce()))
        || c.fund_base.values().any(|b|{
            let income:f64=b.holdings.iter().map(|(key,p,weight)|weight*c.fund_dividends.get(key).copied().unwrap_or(0.)/p).sum();
            b.date!=current.date().num_days_from_ce() || (b.income-income).abs()>1e-12*income.abs().max(1.)
        })) {
        return Err("Ungültige Fonds-Abrechnungsgrenze.".into());
    }
    let mut prev = None;
    if c.hours.len() != c.step.min(168) as usize
        || c.hours
            .back()
            .is_some_and(|h| h.at != current.format("%Y-%m-%dT%H:%M:%S").to_string())
        || c.day.values().any(|b| !valid_bar(b))
        || c.day.iter().any(|(k, b)| *k != b.key)
        || c.fund_base.values().any(|b| {
            !b.nav.is_finite()
                || b.nav <= 0.0
                || !b.cash.is_finite()
                || !(0.0..=1.0).contains(&b.cash)
                || !b.leverage.is_finite()
                || !b.fx.is_finite() || b.fx <= 0. || !b.income.is_finite() || b.income < 0.
                || b.holdings
                    .iter()
                    .any(|(_, p, weight)| !p.is_finite() || *p <= 0.0 || !weight.is_finite())
        })
    {
        return Err("Unstimmige Stundenbestände.".into());
    }
    for h in &c.hours {
        let at = NaiveDateTime::parse_from_str(&h.at, "%Y-%m-%dT%H:%M:%S")
            .map_err(|_| "Ungültiger Stundenzeitpunkt.")?;
        if at > current
            || at < current - Duration::days(7)
            || prev.is_some_and(|p| p + Duration::hours(1) != at)
            || h.bars.len() > 200_000
        {
            return Err("Ungültige Stundenhistorie.".into());
        }
        prev = Some(at);
        if h.bars.iter().any(|b| !valid_bar(b))
            || h.fx.values().any(|v| !v.is_finite() || *v <= 0.0)
        {
            return Err("Ungültige Stundenpreise.".into());
        }
    }
    if c.receivables.iter().any(|(currency, v)| {
        !crate::investor_trading::exchange_currency_known(w, currency) || !v.is_finite() || *v < 0.0
    }) {
        return Err("Ungültige offene Tagesansprüche.".into());
    }
    if c.nav.values().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err("Ungültiger Fonds-NAV.".into());
    }
    Ok(())
}
pub fn chart(w: &GenesisWorld, kind: &str, ticker: &str) -> Vec<crate::finance_chart::ChartPoint> {
    let Some(c) = &w.daily.clock else {
        return vec![];
    };
    let k = key(kind, ticker);
    if kind == "Forex" {
        if let Some((a, b)) = ticker.split_once('/') {
            return c
                .hours
                .iter()
                .filter_map(|h| {
                    let v = h.fx.get(a)? / h.fx.get(b)?;
                    Some(crate::finance_chart::ChartPoint {
                        date: h.at.clone(),
                        value: v,
                        open: v,
                        high: v,
                        low: v,
                        close: v,
                        ohlc: false,
                    })
                })
                .collect();
        }
    }
    c.hours
        .iter()
        .filter_map(|h| {
            let b = h.bars.iter().find(|b| b.key == k)?;
            Some(crate::finance_chart::ChartPoint {
                date: h.at.clone(),
                value: b.close,
                open: b.open,
                high: b.high,
                low: b.low,
                close: b.close,
                ohlc: true,
            })
        })
        .collect()
}

fn freeze_events(w: &mut GenesisWorld) -> BTreeMap<String, f64> {
    use crate::investor_types::PlayerEvent;
    let events = std::mem::take(&mut w.daily.player_events);
    let before = crate::fund_returns::record_dividends(w, &events);
    for event in events {
        let (currency, amount) = match event {
            PlayerEvent::Dividend {
                ticker,
                price,
                rate,
                currency,
            } => {
                let amount = price * rate;
                for position in w.finance.opening.player.perpetuals.0.iter_mut().map(|(_, position)| position)
                    .filter(|position| position.ticker == ticker && position.position_type.is_none()) {
                    // The synthetic position tracks total return across the
                    // stock's ex-dividend cut, for both longs and shorts.
                    position.einstiegskurs -= amount;
                }
                (currency, w.finance
                    .opening
                    .player
                    .depot
                    .get(&ticker)
                    .map_or(0.0, |p| p.stueck)
                    * amount)
            }
            PlayerEvent::CryptoFee {
                ticker,
                amount,
                currency,
            } => {
                let q = w
                    .finance
                    .opening
                    .player
                    .depot
                    .get(&ticker)
                    .map(|p| p.stueck);
                let claim = q.map_or(0.0, |q| {
                    q * amount * crate::investor_accounting::player_uniform(w, 0.01, 0.03)
                });
                (currency, claim)
            }
            e @ PlayerEvent::Delist { .. } => {
                w.daily.player_events.push(e);
                crate::investor_accounting::apply_events(w);
                continue;
            }
        };
        if amount != 0.0 {
            *w.daily
                .clock
                .as_mut()
                .unwrap()
                .receivables
                .entry(currency)
                .or_default() += amount;
        }
    }
    before
}
fn update_day_changes(w: &mut GenesisWorld) {
    let day = &w.daily.clock.as_ref().unwrap().day;
    let change = |kind: &str, ticker: &str, default: f64| {
        day.get(&key(kind, ticker))
            .map_or(default, |b| (b.close / b.open - 1.0) * 100.0)
    };
    for r in &mut w.finance.market.companies {
        r.asset.aenderung = change("Stock", &r.ticker, r.asset.aenderung);
    }
    for r in &mut w.finance.market.cryptos {
        r.asset.aenderung = change("Crypto", &r.ticker, r.asset.aenderung);
    }
    for r in &mut w.finance.market.indices {
        r.asset.aenderung = change("Index", &r.ticker, r.asset.aenderung);
    }
    for r in &mut w.finance.opening.commodities {
        r.asset.aenderung = change("Commodity", &r.ticker, r.asset.aenderung);
    }
    for r in &mut w.finance.funds {
        r.asset.aenderung = change("Fund", &r.ticker, r.asset.aenderung);
    }
    for r in &mut w.finance.bonds.bonds {
        r.aenderung = change("Bond", &r.symbol, r.aenderung);
    }
    for r in &mut w.derivatives {
        r.asset.aenderung = change("Derivative", &r.ticker, r.asset.aenderung);
    }
}

fn valid_bar(b: &Bar) -> bool {
    !b.key.is_empty()
        && [b.open, b.high, b.low, b.close]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
        && b.low <= b.open.min(b.close)
        && b.high >= b.open.max(b.close)
}
