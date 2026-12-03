//! V1's market marks in the original draw and asset order.
use crate::{
    daily::{date_label, event_countries, event_number},
    daily_types::{EmaCache, LiveMarket, PricePoint, append_price},
    python_numeric::sum,
    python_random::PythonRandom,
    real_state::Psychology,
    world_start::GenesisWorld,
};
use chrono::{NaiveDate,Timelike};
fn ret(h: &[PricePoint], lookback: usize) -> f64 {
    if h.len() < 2 {
        return 0.0;
    }
    let cur = h.last().unwrap().close();
    let prev = h[h.len() - h.len().min(lookback.max(2))].close();
    if cur > 0.0 && prev > 0.0 {
        cur / prev - 1.0
    } else {
        0.0
    }
}
fn momentum(h: &[PricePoint], n: usize) -> f64 {
    if h.len() <= n {
        return 0.0;
    }
    let old = h[h.len() - 1 - n].close();
    if old != 0.0 {
        h.last().unwrap().close() / old - 1.0
    } else {
        0.0
    }
}
fn bounded_return(h:&[PricePoint],n:usize,exact:bool,limit:f64)->f64 {
    if h.len()<2 || (exact&&h.len()<=n){return 0.;}
    let i=if exact{h.len()-1-n}else{h.len()-h.len().min(n.max(2))};
    crate::stable_markets::log_change(h.last().unwrap().close(),h[i].close(),limit)
}
fn ema(h: &[PricePoint], live: &mut LiveMarket,stable:bool) -> f64 {
    let Some(last) = h.last() else {
        return 0.0;
    };
    let price = last.close();
    if price <= 0.0 {
        return 0.0;
    }
    let alpha = 2.0 / 21.0;
    let value = if let Some(c) = &live.ema20 {
        if c.value > 0.0 && c.date == last.date() && c.price == price {
            c.value
        } else if c.value > 0.0 && (h.len() == c.length || h.len() == c.length + 1) {
            price * alpha + c.value * (1.0 - alpha)
        } else {
            initial_ema(h)
        }
    } else {
        initial_ema(h)
    };
    live.ema20 = Some(EmaCache {
        length: h.len(),
        value,
        date: last.date().into(),
        price,
    });
    if stable {crate::stable_markets::log_change(price,value,0.30)}else if value != 0.0 {
        (price - value) / value
    } else {
        0.0
    }
}
fn initial_ema(h: &[PricePoint]) -> f64 {
    let prices: Vec<_> = h[h.len().saturating_sub(80)..]
        .iter()
        .map(|p| p.close())
        .filter(|p| *p > 0.0)
        .collect();
    if prices.is_empty() {
        return 0.0;
    }
    let alpha = 2.0 / (20usize.min(prices.len()) as f64 + 1.0);
    let mut result = prices[0];
    for p in &prices[1..] {
        result = p * alpha + result * (1.0 - alpha);
    }
    result
}
fn psych(p: &mut Psychology, h: &[PricePoint], news: f64, bias: f64, stable:bool) -> (f64, f64) {
    let momentum = if stable{bounded_return(h,8,true,0.30)}else{momentum(h,8)};
    let old=p.clone();
    let longer = if stable{bounded_return(h,35,true,0.60)}else{crate::market_daily::momentum(h,35)};
    let immediate = if stable{crate::stable_markets::surprise(news)*1.10+crate::stable_markets::surprise(p.surprise)*1.75}else{news*1.10+p.surprise*1.75};
    let fear = p.fear * 0.82 + (-immediate).max(0.0) * 0.90 + (-momentum).max(0.0) * 1.45;
    let euphoria = p.euphoria * 0.82 + immediate.max(0.0) * 0.80 + momentum.max(0.0) * 1.15;
    let sentiment = p.sentiment * 0.86 + immediate * 0.65 + momentum * 0.35 + bias;
    let crowd = p.crowding * 0.90 + (sentiment.abs() - 1.15).max(0.0) * 0.10;
    let (fear,euphoria,sentiment,crowd)=if stable{(fear.clamp(0.,3.5),euphoria.clamp(0.,3.5),sentiment.clamp(-4.,4.),crowd.clamp(0.,4.))}else{(fear,euphoria,sentiment,crowd)};
    let exhaustion = (crowd - 0.90).max(0.0) * 0.06;
    let reversal = (fear - 1.35).max(0.0) * 0.13
        - (euphoria - 1.35).max(0.0) * 0.12
        - if sentiment > 0.0 {
            exhaustion
        } else {
            -exhaustion
        };
    let signal = sentiment * 0.035 + immediate * 0.18 + reversal + bias;
    let volatility = 1.0
        + (immediate.abs() - 0.08).max(0.0) * 2.4
        + (fear - 0.80).max(0.0) * 0.22
        + (euphoria - 0.80).max(0.0) * 0.18
        + (crowd - 0.90).max(0.0) * 0.12
        + (longer.abs() - 0.12).max(0.0) * 1.6;
    p.fear = fear.clamp(0.0, 3.5);
    p.euphoria = euphoria.clamp(0.0, 3.5);
    p.sentiment = sentiment.clamp(-4.0, 4.0);
    p.crowding = crowd.clamp(0.0, 4.0);
    p.surprise *= 0.94;
    if let Some(f)=crate::world_clock::active_fraction(){
        p.fear=old.fear*crate::world_clock::decay(0.82)+(p.fear-old.fear*0.82)*crate::world_clock::approach(0.18)/0.18;
        p.euphoria=old.euphoria*crate::world_clock::decay(0.82)+(p.euphoria-old.euphoria*0.82)*crate::world_clock::approach(0.18)/0.18;
        p.sentiment=old.sentiment*crate::world_clock::decay(0.86)+(p.sentiment-old.sentiment*0.86)*crate::world_clock::approach(0.14)/0.14;
        p.crowding=old.crowding*crate::world_clock::decay(0.90)+(p.crowding-old.crowding*0.90)*crate::world_clock::approach(0.10)/0.10;
        p.surprise=old.surprise*0.94_f64.powf(f);
        if stable{p.fear=p.fear.clamp(0.,3.5);p.euphoria=p.euphoria.clamp(0.,3.5);p.sentiment=p.sentiment.clamp(-4.,4.);p.crowding=p.crowding.clamp(0.,4.);p.surprise=crate::stable_markets::surprise(p.surprise);}
    }
    (signal, volatility)
}
fn positioning(
    h: &[PricePoint],
    cap: f64,
    long: &mut f64,
    short: &mut f64,
    oi: &mut f64,
    history: &mut Vec<(f64, f64)>,
    live: &mut LiveMarket,
    chance: f64,
    news: f64,
    crypto: bool,
    stable: bool,
) -> (f64, f64, f64) {
    let prior=(*long,*short);
    let cap = cap.max(1.0);
    let decay = if crypto { 0.88 } else { 0.92 };
    let crowd = ((chance - 0.50) * 4.0 + if stable{bounded_return(h,20,false,1.)}else{ret(h,20)} * 1.4).clamp(-1.0, 1.0);
    *long = (*long * decay
        + cap
            * ((if crypto { 0.010 } else { 0.006 })
                + crowd.max(0.0) * if crypto { 0.018 } else { 0.010 }))
    .clamp(0.0, cap * if crypto { 0.85 } else { 0.55 });
    *short = (*short * decay
        + cap
            * ((if crypto { 0.009 } else { 0.005 })
                + (-crowd).max(0.0) * if crypto { 0.019 } else { 0.011 }))
    .clamp(0.0, cap * if crypto { 0.85 } else { 0.55 });
    if let Some(f)=crate::world_clock::active_fraction(){let d:f64=decay;let a=1.0-d.powf(f);*long=prior.0*d.powf(f)+(*long-prior.0*d)*a/(1.0-d);*short=prior.1*d.powf(f)+(*short-prior.1*d)*a/(1.0-d);}
    *oi = *long + *short;
    let denominator = oi.max(1.0);
    let ratio = *oi / cap;
    let shock = (chance - 0.50) + if stable{bounded_return(h,5,false,0.30)}else{ret(h,5)} * 0.80 + news * 0.50;
    let threshold = if crypto { 0.018 } else { 0.025 };
    let short_squeeze = (*short / denominator - if crypto { 0.54 } else { 0.58 }).max(0.0)
        * (shock - threshold).max(0.0)
        * (1.0 + ratio * 4.0);
    let long_squeeze = (*long / denominator - if crypto { 0.57 } else { 0.62 }).max(0.0)
        * (-shock - threshold).max(0.0)
        * (1.0 + ratio * 4.0);
    let scale = if crypto { 3.4 } else { 2.8 };
    let max: f64 = if crypto { 0.34 } else { 0.28 };
    let mut squeeze = (short_squeeze * scale).min(max) - (long_squeeze * scale).min(max);
    if squeeze.abs() < 0.002 {
        squeeze = 0.0;
    }
    live.open_interest_ratio = ratio;
    live.positioning_imbalance = (*long - *short) / denominator;
    live.squeeze_pressure = squeeze;
    live.squeeze_type = if squeeze > 0.0 {
        "SHORT"
    } else if squeeze < 0.0 {
        "LONG"
    } else {
        ""
    }
    .into();
    if crate::world_clock::active_fraction().is_none(){crate::history_buffer::push(history,(*long,*short),260);}
    let impulse = squeeze * if crypto { 0.24 } else { 0.18 };
    let volatility =
        1.0 + (squeeze.abs() * if crypto { 3.0 } else { 2.2 }).min(if crypto { 1.6 } else { 1.2 });
    (impulse, volatility, squeeze)
}
fn tail(signals: &[f64]) -> f64 {
    let mut value = 0.0;
    for s in signals {
        if *s > 0.0 {
            value += s;
        }
    }
    value.min(8.0)
}
fn vol(
    rng: &mut PythonRandom,
    base: f64,
    chance: f64,
    momentum: f64,
    weight: f64,
    kind: &str,
    stress: f64,
    euphoria: f64,
    stable: bool,
) -> f64 {
    let raw = (chance - 0.50).abs() + momentum.abs();
    let routine = raw.min(0.22);
    let extreme = (raw - 0.22).max(0.0);
    let confluence = stress.max(0.0) + euphoria.max(0.0);
    let normal = 1.0 + routine * 1.4 + extreme * 2.2 + (confluence * 0.10).min(1.6);
    let base_tail = match kind {
        "Commodity" => 0.0010,
        "Crypto" => 0.0030,
        _ => 0.0018,
    };
    let probability = base_tail
        * (1.0 + (extreme - 0.12).max(0.0) * 9.0 + confluence.powf(1.35) * 0.42)
        + (extreme - 0.18).max(0.0) * 0.018;
    let probability=if stable{probability.min(if kind=="Crypto"{0.01}else{0.005})}else{probability};
    let mut multiplier = 1.0;
    if rng.random() < crate::world_clock::probability(probability) {
        multiplier += rng.log_normal(
            0.0,
            0.32 + ((extreme + confluence * 0.16) * weight).min(1.8),
        );
    }
    base * normal * multiplier
}
fn movement(price: f64, vol: f64, direction: f64, chance:f64, kind: &str, stable:bool, repricing:f64) -> f64 {
    let floor = if kind == "Crypto" { 0.01 } else { 1.0 };
    if !price.is_finite() || price <= 0.0 || !vol.is_finite() || !chance.is_finite() || !repricing.is_finite() {
        return f64::NAN;
    }
    let drift = match kind {
        "Commodity" => -0.00005,
        "Stock" => if stable{repricing}else{0.00002},
        "Crypto" => repricing,
        _ => 0.0,
    };
    let value = price * crate::world_clock::log_return(vol.max(0.0),direction,chance,drift).exp();
    if value.is_finite() {
        value.max(floor)
    } else {
        f64::NAN
    }
}
pub fn update(w: &mut GenesisWorld, date: NaiveDate) {
    let investment=crate::investment_impulse::DayImpulses::capture(&w.finance,date);
    update_with_investment(w,date,&investment);
}
pub fn update_with_investment(w:&mut GenesisWorld,date:NaiveDate,investment:&crate::investment_impulse::DayImpulses){
    let stable=crate::stable_markets::enabled(w);
    let hourly=crate::world_clock::active_fraction().is_some();
    let t=crate::world_clock::now(w);
    if !hourly{crate::macro_daily::global_histories(w, date);}
    let label = date_label(date);
    let count = w.finance.opening.countries.len().max(1) as f64;
    let rate = sum(w.finance.opening.countries.iter().map(|c| c.values.zins)) / count;
    let inflation = sum(w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| crate::stable_markets::inflation(&c.values)))
        / count;
    let liquidity = crate::macro_daily::market_liquidity(&w.finance);
    let g = &w.finance.opening.global_macro;
    let n = |key: &str, default: f64| g.get(key).copied().unwrap_or(default);
    let vix = n("vix", 18.0);
    let risk = ((vix - 18.0) / 100.0).clamp(-0.08, 0.18);
    let curve = n("yield_curve_3y10y", 0.01);
    let expected_growth = if stable{w.finance.opening.countries.iter().map(|c|crate::stable_markets::growth(&c.values)*c.values.bip_abs).sum::<f64>()/w.finance.opening.countries.iter().map(|c|c.values.bip_abs).sum::<f64>()}else{n("expected_global_growth",0.01)};
    let surprise = n("macro_surprise_index", 0.0);
    let growth = if stable{expected_growth}else{n("global_gdp_growth",0.01)};
    let cpi = if stable{inflation}else{n("global_cpi",0.02)};
    let unemployment = n("global_unemployment", 0.06);
    let targets = [
        (
            "risk_appetite",
            growth * 8.0 - (vix - 18.0).max(0.0) / 35.0,
        ),
        (
            "fear",
            ((vix - 18.0) / 24.0).max(0.0) + (-curve).max(0.0) * 12.0,
        ),
        ("liquidity_confidence", liquidity),
        ("inflation_fear", (cpi - 0.03).max(0.0) * 18.0),
        (
            "recession_fear",
            (-growth).max(0.0) * 16.0 + (unemployment - 0.07).max(0.0) * 10.0,
        ),
        (
            "speculation",
            (18.0 - vix).max(0.0) / 24.0,
        ),
    ];
    for (k, target) in targets {
        let old = w.market_psychology[k];
        w.market_psychology
            .insert(k.into(), old + (target.clamp(-2.0, 2.0) - old) * crate::world_clock::approach(0.10));
    }
    let p = &w.market_psychology;
    let stock_bias = p["risk_appetite"] * 0.040 + p["liquidity_confidence"] * 0.030
        - p["fear"] * 0.045
        - p["recession_fear"] * 0.040;
    let crypto_bias =
        p["risk_appetite"] * 0.050 + p["liquidity_confidence"] * 0.060 + p["speculation"] * 0.040
            - p["fear"] * 0.030;
    let commodity_bias =
        p["inflation_fear"] * 0.040 - p["recession_fear"] * 0.025 + p["fear"] * 0.010;
    let event = w.finance.opening.status.aktives_event.as_ref();
    let event_kind = event.and_then(|e| e["typ"].as_str());
    let event_shock = event_number(event, "bip_makel").min(0.0).abs();
    let raw_event = event_shock
        * if matches!(event_kind, Some("ENERGIE" | "BILATERAL")) {
            42.0
        } else {
            18.0
        };
    // W63: current relative expectations only; no extra forecast or FX state.
    let fx_growth_mean = if stable {
        sum(w.finance.opening.countries.iter().map(|c|
            c.values.expected_growth + c.values.macro_surprise_momentum)) / count
    } else { 0. };
    if hourly{crate::world_clock::set_fraction(crate::world_clock::continuous_fraction());}
    for c in &w.finance.opening.countries {
        if hourly&&!crate::world_clock::global_open(t){continue;}
        let m = &c.values;
        let strength = w
            .finance
            .opening
            .waehrungen_staerke
            .get_mut(&c.country)
            .unwrap();
        let stabilizer = (1.0 - *strength) * 0.004;
        let edge = (m.expected_rate - m.expected_inflation) - (rate - inflation);
        // W65: known annual real-yield difference as a priced valuation.
        // No new state, accrual, draw, or change to monetary-policy inputs.
        let rate_impulse = if stable { (edge.exp() - *strength) * 0.014 }
            else { edge * 0.014 };
        let gdp = (m.expected_growth + m.macro_surprise_momentum - fx_growth_mean) * 0.006;
        let crisis = if event_countries(event, &c.country) {
            if stable {
                if event_shock > 0. { 0.0065 * ((-event_shock).exp() - *strength) } else { 0. }
            } else { -0.0065 }
        } else {
            0.0
        };
        let stress = (m.zins - rate).abs() + crate::stable_markets::growth(m).abs() + (crate::stable_markets::inflation(m) - 0.02).abs();
        let noise = w.rng.uniform(-0.0016, 0.0016) * (1.0 + (stress * 18.0).min(4.0));
        let f=if hourly{crate::world_clock::continuous_fraction()}else{1.0};
        *strength=(*strength*(1.0+(rate_impulse+gdp+crisis+stabilizer)*f+noise*f.sqrt())).clamp(0.2,5.0);
    }
    // W01 has 37,442 directed pairs. Only last/previous rates are economic
    // runtime inputs; ApplicationSession retains complete dated facts externally.
    let forex_tail=if crate::worldstart::enabled(&w.finance){2}else{520};
    if !hourly { for history in &mut w.finance.opening.forex_history {
        let (a, b) = history.pair.split_once('/').unwrap();
        let strength = |key: &str| crate::investor_market::currency_strength(&w.finance.opening.waehrungen_staerke,key);
        let denominator = strength(b);
        let value = if denominator > 0.0 {
            strength(a) / denominator
        } else {
            1.0
        };
        crate::history_buffer::push(&mut history.points,(value,label.as_str().into(),Default::default()),forex_tail);
    }
    }
    // W59: one call-local immutable opening basis; no extra price history.
    let coherent_level = matches!(w.config.economic_model_version.as_str(),"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")
        && w.daily.clock.is_some();
    let raw_openings: std::collections::HashMap<&str, f64> = if coherent_level {
        w.daily.prices.as_ref().map(|s| s.goods.iter()
            .map(|g| (g.code.as_str(), g.opening)).collect()).unwrap_or_default()
    } else { Default::default() };
    for row in &mut w.finance.opening.commodities {
        if hourly{let f=crate::world_clock::global_fraction(t);if f==0.0{continue;}crate::world_clock::set_fraction(f);}
        let a = &mut row.asset;
        let live = a.live.get_or_insert_with(Default::default);
        let diff = ema(&a.historie, live,false);
        let q = a.quantities.as_mut().unwrap();
        // The physical balance already includes actual scarcity, demand changes
        // and excess beyond normal planning headroom. Statistical stock cannot
        // deliver goods and must not create another supply/withdrawal signal.
        let cost = a
            .extraction
            .as_ref()
            .map_or(0.0, |e| e.extraction_cost_change);
        let reference = if coherent_level {
            raw_openings.get(row.ticker.as_str()).filter(|p| p.is_finite() && **p > 0.)
                .filter(|_| q.price_index.is_finite() && q.price_index > 0.)
                .map(|p| p * (q.price_index / 100.)).unwrap_or(f64::NAN)
        } else { 100. };
        if !reference.is_finite() || reference <= 0. {
            // Let the existing private-candidate guard reject invalid inputs.
            a.kurs = f64::NAN; a.market_cap = f64::NAN; continue;
        }
        let reversion = ((a.kurs - reference) / reference).clamp(-1.0, 2.5) * 0.16;
        let fundamental = (q.price_pressure + cost - reversion)
            .clamp(-0.08, 0.08);
        let metal = ["XAU", "XAG"].contains(&row.ticker.as_str());
        let hedge = if metal { inflation * 0.5 } else { 0.0 };
        let liquidity_bonus = liquidity * if metal { 0.0045 } else { 0.0015 };
        let (signal, psych_vol) = psych(
            a.psychology.get_or_insert_with(Default::default),
            &a.historie,
            a.news_momentum,
            commodity_bias,
            false,
        );
        let anchor = (-(a.kurs.max(1.0) / reference).ln() * 0.18).clamp(-0.22, 0.28);
        let mut chance =
            0.50 - diff * 0.30 + a.news_momentum + live.fund_flow_pressure + fundamental
                + liquidity_bonus
                + hedge
                + signal
                + anchor;
        let direction = if w.rng.random() < chance.clamp(0.005, 0.995) {
            1.0
        } else {
            -1.0
        };
        a.news_momentum *= crate::world_clock::decay(0.80);
        live.fund_flow_pressure *= crate::world_clock::decay(0.70);
        let shortage = q.shortage.max(0.0);
        let mut euphoria = tail(&[
            fundamental.max(0.0) * 5.0,
            signal.max(0.0) * 9.0,
            anchor.max(0.0) * 4.0,
            hedge.max(0.0) * 10.0,
            shortage * 4.0,
            raw_event,
        ]);
        let mut stress = tail(&[
            (-fundamental).max(0.0) * 5.0,
            (-signal).max(0.0) * 9.0,
            (-anchor).max(0.0) * 4.0,
            raw_event * 0.55,
        ]);
        let (position, position_vol, squeeze) = positioning(
            &a.historie,
            a.market_cap,
            &mut a.long_interest,
            &mut a.short_interest,
            &mut a.open_interest,
            &mut a.open_interest_history,
            live,
            chance,
            a.news_momentum,
            false,
            false,
        );
        chance += position;
        euphoria += squeeze.max(0.0) * 4.0;
        stress += (-squeeze).max(0.0) * 4.0;
        let shock = shortage;
        let base = w.rng.uniform(0.0025, 0.014) * (1.0 + (shock * 6.0).min(2.6));
        let volatility = vol(
            &mut w.rng,
            base,
            chance,
            a.news_momentum,
            0.95,
            "Commodity",
            stress,
            euphoria,
            false,
        ) * psych_vol
            * position_vol;
        let old = a.kurs;
        a.kurs = movement(old, volatility, direction,chance, "Commodity", false, 0.);
        append_price(&mut a.historie, old, a.kurs, &label, volatility, 520);
        a.aenderung = (a.kurs - old) / old * 100.0;
        a.market_cap = a.kurs * 10000000.0;
    }
    let energy = sum(["CL", "TTF"].iter().map(|code| {
        w.finance
            .opening
            .commodities
            .iter()
            .find(|r| r.ticker == *code)
            .unwrap()
            .asset
            .aenderung
            / 100.0
    })) / 2.0;
    let mut caps = std::collections::HashMap::new();
    let merger_prices:std::collections::HashMap<_,_>=w.finance.opening.mergers.as_ref().map_or_else(std::collections::HashMap::new,|s|s.active.iter().map(|o|(o.target.clone(),o.total)).collect());
    for row in &mut w.finance.market.companies {
        let a = &mut row.asset;
        if hourly{let f=crate::world_clock::fraction(t,&a.land);if f==0.0{caps.insert(row.ticker.clone(),(a.kurs*a.aktien_anzahl,a.market_cap));continue;}crate::world_clock::set_fraction(f);}
        if let Some(total)=merger_prices.get(&row.ticker){let old=a.kurs;a.kurs=total/a.aktien_anzahl;a.market_cap=*total;a.aenderung=if old>0.{(a.kurs/old-1.)*100.}else{0.};caps.insert(row.ticker.clone(),(old*a.aktien_anzahl,*total));continue;}
        let m = &w
            .finance
            .opening
            .countries
            .iter()
            .find(|c| c.country == a.land)
            .unwrap()
            .values;
        let live = a.live.get_or_insert_with(Default::default);
        let mut matrix = if [
            "Transport und Logistik",
            "Automobil",
            "Maschinenbau",
            "Landwirtschaft",
        ]
        .contains(&a.branche.as_str())
        {
            -energy.clamp(-0.08, 0.08) * 0.30
        } else if a.branche == "Öl und Gas" {
            energy.clamp(-0.08, 0.08) * 0.18
        } else {
            0.0
        };
        if a.branche == "Finanzen" {
            matrix += (m.expected_rate - 0.035) * 0.12;
        }
        if a.branche == "Immobilien" {
            matrix -= (m.expected_rate - 0.035).max(0.0) * 0.38;
        }
        if ["Einzelhandel", "Konsumgüter", "Automobil"].contains(&a.branche.as_str()) {
            matrix += m.macro_surprise_momentum * 0.55;
        }
        let fundamental = if a.fundamental_repricing_days == 0
            || a.fundamental_repricing_remaining.abs() < 1e-12
        {
            a.fundamental_repricing_remaining = 0.0;
            a.fundamental_repricing_days = 0;
            0.0
        } else {
            let elapsed=if stable&&hourly{let local=t+chrono::Duration::minutes(crate::world_clock::offset(&a.land) as i64);((local.hour()*60+local.minute()) as f64-540.).clamp(0.,480.)/480.}else{0.};
            let value = a.fundamental_repricing_remaining / (a.fundamental_repricing_days as f64-elapsed);
            let f=crate::world_clock::active_fraction().unwrap_or(1.0);
            a.fundamental_repricing_remaining -= value*f;
            if !hourly||!crate::world_clock::national_open(t+chrono::Duration::minutes(crate::world_clock::interval_minutes()),&a.land){a.fundamental_repricing_days-=1;}
            value
        };
        let event_pressure = if event_countries(event, &a.land) {
            event_shock * 34.0
        } else {
            0.0
        };
        let macro_surprise = m.macro_surprise_momentum;
        let curve_pressure = (-curve).max(0.0);
        let mut chance = 0.50
            + m.expected_growth * 2.2
            + matrix
            + if stable{crate::stable_markets::surprise(a.news_momentum)}else{a.news_momentum}
            + if stable{0.}else{fundamental};
        chance += investment.country(&a.land).stock(&a.historie);
        chance += live.fund_flow_pressure;
        chance += macro_surprise * 1.4 - (m.expected_inflation - 0.035).max(0.0) * 0.85;
        chance -= risk * 0.55 + curve_pressure * 0.35;
        chance -= event_pressure * 0.035;
        let diff = ema(&a.historie, live,stable);
        if diff > 0.05 {
            chance -= 0.15;
        } else if diff < -0.05 {
            chance += 0.15;
        }
        let long = if stable{bounded_return(&a.historie,120,false,1.)}else{ret(&a.historie,120)};
        if long > 0.45 {
            chance -= ((long - 0.45) * 0.10).min(0.14);
        } else if long < -0.35 {
            chance += ((long + 0.35).abs() * 0.08).min(0.09);
        }
        let (signal, psych_vol) = psych(
            a.psychology.get_or_insert_with(Default::default),
            &a.historie,
            if stable{crate::stable_markets::surprise(a.news_momentum)}else{a.news_momentum},
            stock_bias,
            stable,
        );
        chance += signal;
        a.news_momentum *= crate::world_clock::decay(0.75);
        live.fund_flow_pressure *= crate::world_clock::decay(0.72);
        let legacy_direction=if !stable{Some(if w.rng.random()<chance.clamp(0.005,0.995){1.}else{-1.})}else{None};
        let mut euphoria = tail(&[
            fundamental.max(0.0) * 7.5,
            macro_surprise.max(0.0) * 16.0,
            signal.max(0.0) * 8.0,
            (m.expected_growth - 0.018).max(0.0) * 18.0,
            (-diff).max(0.0) * 3.0,
        ]);
        let mut stress = tail(&[
            (-fundamental).max(0.0) * 7.5,
            (-macro_surprise).max(0.0) * 16.0,
            risk.max(0.0) * 8.0,
            curve_pressure.max(0.0) * 8.0,
            (m.expected_inflation - 0.035).max(0.0) * 20.0,
            (-signal).max(0.0) * 8.0,
            event_pressure,
            diff.max(0.0) * 2.0,
        ]);
        let (position, position_vol, squeeze) = positioning(
            &a.historie,
            a.market_cap,
            &mut a.long_interest,
            &mut a.short_interest,
            &mut a.open_interest,
            &mut a.open_interest_history,
            live,
            chance,
            if stable{crate::stable_markets::surprise(a.news_momentum)}else{a.news_momentum},
            false,
            stable,
        );
        chance += position;
        euphoria += squeeze.max(0.0) * 4.0;
        stress += (-squeeze).max(0.0) * 4.0;
        if stable{chance=crate::stable_markets::probability(chance,false);}
        let direction=legacy_direction.unwrap_or_else(||if w.rng.random()<chance{1.}else{-1.});
        let base = w.rng.uniform(0.002, 0.012);
        let volatility = vol(
            &mut w.rng,
            base,
            chance,
            if stable{crate::stable_markets::surprise(a.news_momentum)}else{a.news_momentum},
            0.45,
            "Stock",
            stress,
            euphoria,
            stable,
        ) * psych_vol
            * position_vol;
        let volatility=if stable{crate::stable_markets::volatility(volatility,false)}else{volatility};
        let old = a.kurs;
        a.kurs = movement(old, volatility, direction,chance, "Stock", stable, fundamental);
        append_price(&mut a.historie, old, a.kurs, &label, volatility, 520);
        a.aenderung = if old > 0.0 {
            (a.kurs - old) / old * 100.0
        } else {
            0.0
        };
        a.market_cap = a.kurs * a.aktien_anzahl;
        caps.insert(row.ticker.clone(), (old * a.aktien_anzahl, a.market_cap));
    }
    for row in &mut w.finance.market.cryptos {
        if hourly{crate::world_clock::set_fraction(crate::world_clock::continuous_fraction());}
        let a = &mut row.asset;
        let live = a.live.get_or_insert_with(Default::default);
        let diff = ema(&a.historie, live,stable);
        let chain = a.netzwerk_aktivitaet * 0.04 + a.netzwerk_fees * 0.04;
        let fundamental = if stable{crate::stable_markets::log_change(1.+a.transaction_change,1.,0.60)}else{a.transaction_change} * 0.70
            + if stable{crate::stable_markets::log_change(1.+a.fee_change,1.,0.60)}else{a.fee_change} * 0.45
            + if stable{crate::stable_markets::log_change(1.+a.wallet_change,1.,0.60)}else{a.wallet_change} * 0.55
            + if stable{crate::stable_markets::log_change(1.+a.demand_change,1.,0.60)}else{a.demand_change} * 0.80
            + (a.network_utilization - 0.75) * 0.08
            + a.market_share * 0.25
            - a.inflation_rate * 1.2;
        let mut chance = if stable {
            0.50
        } else {
            0.50 + expected_growth * 2.5 + chain + fundamental
        };
        chance += investment.global.crypto(&a.historie);
        chance += live.fund_flow_pressure;
        chance += surprise * 1.2;
        if diff > 0.10 {
            chance -= 0.20;
        } else if diff < -0.10 {
            chance += 0.20;
        }
        let long = if stable { 0.0 } else { ret(&a.historie, 180) };
        if long > 1.50 {
            chance -= ((long - 1.50) * 0.055).min(0.38);
        } else if long < -0.65 {
            chance += ((long + 0.65).abs() * 0.10).min(0.16);
        }
        let heat = if stable { 0.0 } else { (a.kurs.max(1.0) / 900.0).ln().max(0.0) };
        chance -= (heat * 0.075).min(0.24);
        let (signal, psych_vol) = psych(
            a.psychology.get_or_insert_with(Default::default),
            &a.historie,
            if stable{crate::stable_markets::surprise(a.news_momentum.unwrap_or(a.netzwerk_aktivitaet*0.04))}else{a.news_momentum.unwrap_or(a.netzwerk_aktivitaet*0.04)},
            crypto_bias,
            stable,
        );
        chance += signal;
        let (position, position_vol, squeeze) = positioning(
            &a.historie,
            a.market_cap,
            &mut a.long_interest,
            &mut a.short_interest,
            &mut a.open_interest,
            &mut a.open_interest_history,
            live,
            chance,
            if stable{crate::stable_markets::surprise(a.news_momentum.unwrap_or(0.))}else{a.news_momentum.unwrap_or(0.)},
            true,
            stable,
        );
        chance += position;
        let old = a.kurs;
        let (direction_chance, volatility_chance, drift) = if stable {
            let target = *a.prognose_target.get_or_insert(old);
            let drift = crate::crypto_daily::valuation_drift(old, target, chance - 0.5);
            (0.5, crate::stable_markets::probability(chance, true), drift)
        } else {
            (chance, chance, 0.0)
        };
        let direction = if w.rng.random() < direction_chance.clamp(0.005, 0.995) {
            1.0
        } else {
            -1.0
        };
        live.fund_flow_pressure *= crate::world_clock::decay(0.74);
        let euphoria = tail(&[
            fundamental.max(0.0) * 6.5,
            chain.max(0.0) * 11.0,
            surprise.max(0.0) * 14.0,
            signal.max(0.0) * 8.5,
            squeeze.max(0.0) * 4.8,
            (-diff).max(0.0) * 2.5,
        ]);
        let stress = tail(&[
            (-fundamental).max(0.0) * 6.5,
            risk.max(0.0) * 7.0,
            (-surprise).max(0.0) * 14.0,
            (-signal).max(0.0) * 8.5,
            (-squeeze).max(0.0) * 4.8,
            (long - 1.50).max(0.0) * 0.75,
            heat * 0.35,
            diff.max(0.0) * 1.8,
        ]);
        let base = w.rng.uniform(0.004, 0.018);
        let volatility = vol(
            &mut w.rng,
            base,
            volatility_chance,
            if stable{crate::stable_markets::saturate(a.netzwerk_aktivitaet,1.)}else{a.netzwerk_aktivitaet},
            0.65,
            "Crypto",
            stress,
            euphoria,
            stable,
        ) * psych_vol
            * position_vol;
        let volatility=if stable{crate::stable_markets::volatility(volatility,true)}else{volatility};
        a.kurs = movement(old, volatility, direction, direction_chance, "Crypto", stable, drift);
        append_price(&mut a.historie, old, a.kurs, &label, volatility, 520);
        a.aenderung = if old > 0.0 {
            (a.kurs - old) / old * 100.0
        } else {
            0.0
        };
        let previous = a.market_cap.max(1.0);
        a.market_cap = a.kurs * a.circulating_supply;
        a.market_cap_change = Some(a.market_cap / previous - 1.0);
    }
    // Rebuild membership from this step; retain the original company order.
    let mut regions = std::collections::HashMap::<&str, Vec<usize>>::new();
    let mut sectors = std::collections::HashMap::<(&str, &str), Vec<usize>>::new();
    for (position, company) in w.finance.market.companies.iter().enumerate() {
        regions.entry(&company.asset.land).or_default().push(position);
        sectors.entry((&company.asset.land, &company.asset.branche)).or_default().push(position);
    }
    for index in &mut w.finance.market.indices {
        let a = &mut index.asset;
        let mut previous = 0.0;
        let mut current = 0.0;
        let mut constituents = vec![];
        let members = if a.branche == "All Sectors" { regions.get(a.land.as_str()) }
            else { sectors.get(&(a.land.as_str(), a.branche.as_str())) };
        for &position in members.into_iter().flatten() {
                let row = &w.finance.market.companies[position];
                let (p, c) = caps[&row.ticker];
                previous += p;
                current += c;
                constituents.push((row.ticker.clone(), c));
        }
        let old = a.kurs;
        if previous > 0.0 {
            a.kurs = (old * (current / previous)).max(1.0);
        }
        a.market_cap = current;
        a.constituent_count = constituents.len();
        a.constituents.0 = constituents
            .into_iter()
            .map(|(t, c)| (t, if current != 0.0 { c / current } else { 0.0 }))
            .collect();
        append_price(&mut a.historie, old, a.kurs, &label, 0.0, 520);
        a.aenderung = if old > 0.0 {
            (a.kurs - old) / old * 100.0
        } else {
            0.0
        };
    }
    if !hourly{crate::fund_daily::update(w, date);}
}

#[cfg(test)]
mod membership_tests {
    #[test]
    fn p38_index_members_keep_original_order_last_ticker_caps_and_empty_groups() {
        let mut w=crate::world_start::initialize_genesis(crate::world_config::WorldGenerationConfig::default()).unwrap();
        w.finance.market.companies.reverse();
        w.finance.market.companies[1].ticker=w.finance.market.companies[0].ticker.clone();
        w.finance.market.indices[0].asset.land="missing".into();
        let old_indices:Vec<_>=w.finance.market.indices.iter().map(|r|r.asset.kurs).collect();
        let mut previous=std::collections::HashMap::new();
        for row in &w.finance.market.companies { previous.insert(row.ticker.clone(),row.asset.kurs*row.asset.aktien_anzahl); }
        super::update(&mut w,chrono::NaiveDate::from_ymd_opt(1990,1,16).unwrap());
        let mut current=std::collections::HashMap::new();
        for row in &w.finance.market.companies { current.insert(row.ticker.as_str(),row.asset.market_cap); }
        for (index,old) in w.finance.market.indices.iter().zip(old_indices) {
            let a=&index.asset; let mut p=0.;let mut c=0.;let mut members=vec![];
            for row in &w.finance.market.companies {
                if row.asset.land==a.land && (a.branche=="All Sectors" || row.asset.branche==a.branche) {
                    p+=previous[&row.ticker];c+=current[row.ticker.as_str()];members.push((row.ticker.clone(),current[row.ticker.as_str()]));
                }
            }
            let expected=if p>0. {(old*(c/p)).max(1.)}else{old};
            assert_eq!(a.kurs.to_bits(),expected.to_bits());assert_eq!(a.market_cap.to_bits(),c.to_bits());
            let members:Vec<_>=members.into_iter().map(|(t,v)|(t,if c!=0.{v/c}else{0.})).collect();
            assert_eq!(serde_json::to_vec(&a.constituents.0).unwrap(),serde_json::to_vec(&members).unwrap());
        }
    }
}
