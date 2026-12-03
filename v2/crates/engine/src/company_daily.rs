//! V1 company reports, credit migration, insolvency and production news.
use crate::{
    companies::{self, Company},
    daily::{add_news, date_label, event_countries},
    daily_types::CompanyReport,
    python_numeric::sum,
    ratings,
    real_state::Psychology,
    world_start::GenesisWorld,
};
use chrono::NaiveDate;
use std::collections::{BTreeSet, HashSet};
pub fn expectations(p: &mut Psychology, actual: f64) {
    let surprise = actual - p.expectation;
    p.surprise = surprise;
    p.expectation += (actual - p.expectation) * 0.25;
    if surprise < 0.0 {
        p.fear = (p.fear * 0.90 + surprise.abs() * 2.2).clamp(0.0, 3.0);
    } else if surprise > 0.0 {
        p.euphoria = (p.euphoria * 0.90 + surprise * 2.2).clamp(0.0, 3.0);
    }
}
pub fn credit_score(a: &Company) -> f64 {
    let revenue = a.revenue.max(1.0);
    let coverage = a
        .report
        .as_ref()
        .map_or(if a.free_cash_flow > 0.0 { 4.0 } else { -1.0 }, |r| {
            r.interest_coverage
        });
    if let Some(b)=a.report.as_ref().and_then(|r|r.bank_report.as_ref()) {
        return ((b.net_income/revenue-0.06)*8.).clamp(-1.6,1.3)
            +((b.capital_ratio-0.10)*10.).clamp(-2.2,0.7)
            +if coverage>=6.{0.7}else if coverage>=3.{0.3}else if coverage>=1.5{0.}else if coverage>=1.{-0.6}else{-1.5}
            +(a.revenue_growth*5.).clamp(-0.6,0.6);
    }
    ((crate::funded_companies::earnings(a) / revenue - 0.06) * 8.0).clamp(-1.6, 1.3)
        + ((a.cash_reserves / revenue - 0.08) * 3.0).clamp(-0.8, 0.8)
        + ((0.35 - a.debt_to_market_cap) * 2.0).clamp(-2.2, 0.7)
        + if coverage >= 6.0 {
            0.7
        } else if coverage >= 3.0 {
            0.3
        } else if coverage >= 1.5 {
            0.0
        } else if coverage >= 1.0 {
            -0.6
        } else {
            -1.5
        }
        + (a.revenue_growth * 5.0).clamp(-0.6, 0.6)
}
fn rating(a: &mut Company) {
    let current = ratings::rating_index(Some(&a.rating));
    let score = credit_score(a);
    let target = if score >= 3.2 {
        "AAA"
    } else if score >= 1.8 {
        "AA"
    } else if score >= 1.2 {
        "A"
    } else if score >= 0.5 {
        "BBB+"
    } else if score >= -0.25 {
        "BBB"
    } else if score >= -1.0 {
        "BBB-"
    } else if score >= -1.8 {
        "BB"
    } else if score >= -2.6 {
        "B"
    } else if score >= -3.4 {
        "CCC"
    } else {
        "C"
    };
    let target_index = ratings::rating_index(Some(target));
    let gap = target_index as i32 - current as i32;
    let mut pressure = a.credit_rating_pressure;
    if gap < 0 {
        pressure -= (0.55 + gap.abs() as f64 * 0.12).min(1.5);
    } else if gap > 0 {
        pressure += (0.70 + gap as f64 * 0.16).min(2.0);
    } else {
        pressure *= 0.5;
    }
    let mut next = current;
    if pressure <= -5.0 {
        next = current.saturating_sub(1);
        pressure = 0.0;
    } else if pressure >= 3.0 {
        next = (current + 1).min(crate::opening_catalog::catalog().ratings.len() - 1);
        pressure = 0.0;
    }
    let credit_earnings=crate::funded_companies::earnings(a);
    let r = a.report.as_mut().unwrap();
    let before = a.distress_months;
    let signals = if let Some(b)=&r.bank_report{(b.net_income<=0.)as u32+(b.capital_ratio<0.05)as u32+(b.capital_ratio<=0.)as u32+(r.interest_coverage<1.)as u32}else{(credit_earnings <= r.interest_expense) as u32
        + (a.cash_reserves / a.revenue.max(1.0) < 0.02) as u32
        + (a.debt_to_market_cap > 0.75) as u32
        + (r.interest_coverage < 1.0) as u32};
    a.distress_months = if signals >= 3 {
        (before + 1).min(120)
    } else if signals >= 2 {
        before
    } else {
        before.saturating_sub(2)
    };
    if before == 0 && a.distress_months > 0 {
        r.distress_episodes = Some(r.distress_episodes.unwrap_or(0) + 1);
    }
    a.rating = crate::opening_catalog::catalog().ratings[next].name.clone();
    r.default_probability = ratings::default_probability(Some(&a.rating));
    r.credit_score = score;
    r.credit_rating_target = target.into();
    a.credit_rating_pressure = pressure;
    if next != current {
        a.rating_migrations += 1;
        let counter = if next < current {
            &mut r.rating_upgrades
        } else {
            &mut r.rating_downgrades
        };
        *counter = Some(counter.unwrap_or(0) + 1);
    }
}
pub fn monthly(w: &mut GenesisWorld, date: NaiveDate) {
    let mut current = 0.0;
    let mut previous = 0.0;
    for code in ["CL", "TTF"] {
        let a = &mut w
            .finance
            .opening
            .commodities
            .iter_mut()
            .find(|r| r.ticker == code)
            .unwrap()
            .asset;
        current += a.kurs;
        previous += a.company_sector_reference_price.unwrap_or(a.kurs);
        a.company_sector_reference_price = Some(a.kurs);
    }
    let energy = (current / 2.0) / (previous / 2.0).max(0.01);
    let price = |code: &str| {
        w.finance
            .opening
            .commodities
            .iter()
            .find(|r| r.ticker == code)
            .unwrap()
            .asset
            .kurs
    };
    let metals = (price("HG") + price("LIT")) / 200.0;
    crate::world_start::initialize_hedges(&mut w.finance);
    for row in &mut w.finance.market.companies {
        let a = &mut row.asset;
        if a.branche=="Finanzen"{continue;}
        if a.sales.is_some() {
            let m=&w.finance.opening.countries.iter().find(|c|c.country==a.land).unwrap().values;
            let already=a.sales.as_ref().unwrap().last.as_ref().is_some_and(|s|s.date.get(..7)==date.to_string().get(..7));
            crate::company_sales::settle_month(a,m,date);
            if !already && a.kurs>10. && a.dividend_yield>0. {
                pay_dividend(&row.ticker, a, f64::INFINITY, &mut w.daily.player_events);
            }
            continue;
        }
        if a.funded.as_ref().and_then(|s|s.last.as_ref()).is_some_and(|r|r.date[..7]==date.to_string()[..7]){continue;}
        let efficiency=crate::funded_companies::efficiency(a);
        let hedge = &a.hedge.as_ref().unwrap().hedge_profile;
        let activity = a.activity.as_ref();
        let m = &w
            .finance
            .opening
            .countries
            .iter()
            .find(|c| c.country == a.land)
            .unwrap()
            .values;
        let country = m.activity.as_ref().unwrap();
        let mut result = w.rng.uniform(-0.18, 0.18);
        result += (a.production.capacity_utilization - 0.85) * 0.18;
        result += activity.map_or(0.0, |v| v.production_score) * 0.32;
        result -=
            activity.map_or(0.0, |v| v.supply_chain_shortage) * 0.10 * (1.0 - hedge.input_cost);
        result += a.refinancing_momentum.unwrap_or(0.0) * 0.40;
        a.refinancing_momentum = Some(a.refinancing_momentum.unwrap_or(0.0) * 0.65);
        let (mut gap, mut pressure, mut total) = (0.0, 0.0, 0.0);
        for (code, share) in &a.production.output_mix.0 {
            let demand = country.regional_demand.get(code).copied().unwrap_or(0.0);
            let supply = country
                .regional_supply
                .get(code)
                .copied()
                .unwrap_or(0.0)
                .max(1.0);
            gap += (demand / supply - 1.0).clamp(-0.35, 0.45) * share;
            pressure += country.regional_pressure.get(code).copied().unwrap_or(0.0) * share;
            total += share;
        }
        if total > 0.0 {
            gap /= total;
            pressure /= total;
        }
        let regional = (1.0
            + gap * 0.12
            + pressure * 0.08
            + (country.export_strength * 0.04).min(0.06)
            + ((0.035 - m.credit.as_ref().map_or(0.02, |r| r.default_probability)) * 0.8)
                .clamp(-0.08, 0.05)
            - country.import_dependency * 0.10)
            .clamp(0.78, 1.18);
        result += (regional - 1.0) * 0.18;
        if event_countries(w.finance.opening.status.aktives_event.as_ref(), &a.land) {
            result -= 0.35 * (1.0 - hedge.event);
        }
        a.news_momentum = result;
        let mut factor = 1.0;
        if [
            "Transport und Logistik",
            "Automobil",
            "Chemie",
            "Maschinenbau",
            "Landwirtschaft",
        ]
        .contains(&a.branche.as_str())
        {
            factor *= (1.0 - (energy - 1.0) * 0.25).max(0.70);
        } else if a.branche == "Öl und Gas" {
            factor *= (1.0 + (energy - 1.0) * 0.30).min(1.40);
        }
        if a.branche == "Technologie" {
            factor *= (1.0 - (metals - 1.0) * 0.20).max(0.75);
        }
        factor *= regional;
        factor = 1.0 + (factor - 1.0) * (1.0 - hedge.sector);
        result += country
            .workforce
            .as_ref()
            .and_then(|wf| a.sector_code.as_ref().and_then(|s| wf.contributions.get(s)))
            .copied()
            .unwrap_or(0.0);
        let profile = companies::catalog()
            .profiles
            .get(&a.branche)
            .copied()
            .unwrap_or(companies::catalog().default_profile);
        a.previous_revenue = a.revenue.max(1.0);
        a.previous_revenue_growth = a.revenue_growth;
        a.previous_free_cash_flow = a.free_cash_flow;
        a.previous_fcf_margin = a.fcf_margin;
        a.previous_dividend_yield = a.dividend_yield;
        a.previous_eps = a.eps;
        a.operating_health = (a.operating_health * 0.78 + result * 0.22).clamp(-0.50, 0.50);
        let effective = result * 0.35 + a.operating_health * 0.65;
        a.revenue_growth =
            (crate::stable_markets::growth(&m) / 12.0 + effective * 0.18 + (factor - 1.0) * 0.10).clamp(-0.12, 0.12);
        a.revenue = (a.previous_revenue * (1.0 + a.revenue_growth)).max(1.0);
        a.fcf_margin = (profile.fcf_margin
            + result * 0.06
            + a.operating_health * 0.16
            + (factor - 1.0) * 0.05 + efficiency)
            .clamp(-0.08, 0.35);
        a.free_cash_flow = a.revenue * a.fcf_margin;
        a.dividend_yield = (profile.dividend_yield + a.fcf_margin * 0.08
            - a.revenue_growth.max(0.0) * 0.08)
            .clamp(0.0, 0.08);
        a.eps = (a.free_cash_flow / a.aktien_anzahl.max(1.0)).max(0.1);
        let funding = crate::banking::funding_rate(m,&a.rating);
        let interest = a.debt * funding;
        let mut coverage = a.free_cash_flow / interest.max(1.0);
        let base_cash_flow=(a.free_cash_flow / 12.0) * factor.max(0.35) - interest / 12.0;
        a.cash_reserves += (a.free_cash_flow / 12.0) * factor.max(0.35) - interest / 12.0;
        let mut capital = a.report.as_ref().and_then(|r| r.capital_return);
        if a.cash_reserves < 0.0 {
            a.debt += a.cash_reserves.abs() * 1.15;
            a.cash_reserves = 0.0;
        } else {
            let target = (a.revenue.max(1.0) * 0.08).max(a.market_cap.max(1.0) * 0.05);
            let returned = (a.cash_reserves - target).max(0.0) * 0.08;
            a.debt -= (a.debt * 0.015).min(returned * 0.50);
            a.cash_reserves -= returned;
            capital = Some(returned);
        }
        a.debt = a.debt.max(0.0);
        a.debt_to_market_cap = a.debt / a.market_cap.max(1.0);
        let benefit = hedge.overall;
        a.free_cash_flow *= 1.0 + benefit * 0.018;
        a.fcf_margin = a.free_cash_flow / a.revenue.max(1.0);
        if a.funded.is_some() {
            crate::funded_companies::settle(a,date,crate::funded_companies::price_factor(m),funding,a.revenue,a.free_cash_flow/12.,base_cash_flow);
            let outcome=a.funded.as_ref().unwrap().last.as_ref().unwrap();
            a.free_cash_flow=outcome.cash_flow*12.;
            a.eps=outcome.profit*12./a.aktien_anzahl.max(1.);
            a.fcf_margin=a.free_cash_flow/a.revenue.max(1.);
            coverage=outcome.profit*12./interest.max(1.);
            a.dividend_yield=if outcome.profit>0.{(profile.dividend_yield+(outcome.profit*12./a.revenue.max(1.))*0.08-a.revenue_growth.max(0.)*0.08).clamp(0.,0.08)}else{0.};
        }
        let old = a.report.take();
        a.report = Some(CompanyReport {
            bank_report:None,
            capital_return: capital,
            funding_rate: funding,
            interest_expense: interest,
            interest_coverage: coverage,
            hedge_benefit: benefit,
            credit_score: 0.0,
            credit_rating_target: String::new(),
            default_probability: 0.0,
            distress_episodes: old.as_ref().and_then(|r| r.distress_episodes),
            rating_upgrades: old.as_ref().and_then(|r| r.rating_upgrades),
            rating_downgrades: old.and_then(|r| r.rating_downgrades),
        });
        let earnings=crate::funded_companies::earnings(a);
        finish_result(a,earnings,true);
        if a.kurs > 10.0
            && a.dividend_yield > 0.0
            && (crate::stable_markets::growth(&m) > 0.0 || a.free_cash_flow > 0.0)
        {
            pay_dividend(&row.ticker, a, f64::INFINITY, &mut w.daily.player_events);
        }
    }
}

pub(crate) fn pay_dividend(ticker: &str, a: &mut Company, capital_available: f64,
    events: &mut Vec<crate::investor_types::PlayerEvent>) -> f64 {
    let reserved = a.funded.as_ref().map_or(0.0, |s| s.reserved_acquisition);
    let before = a.kurs;
    let shares = a.aktien_anzahl;
    let cash_available = (a.cash_reserves - reserved).max(0.0).min(capital_available.max(0.0));
    let total = (before * shares * (a.dividend_yield / 12.0).clamp(0.0, 0.09))
        .min(cash_available);
    if total <= 0.0 || shares <= 0.0 || before <= 0.0 {
        return 0.0;
    }
    let per_share = total / shares;
    a.cash_reserves -= total;
    a.kurs = before - per_share;
    a.market_cap = a.kurs * shares;
    a.aenderung = (a.kurs / before - 1.0) * 100.0;
    events.push(crate::investor_types::PlayerEvent::Dividend {
        ticker: ticker.into(), price: before, rate: per_share / before, currency: a.land.clone(),
    });
    total
}
/// The existing earnings-to-valuation and rating path, shared by bank reports.
pub(crate) fn finish_result(a:&mut Company,valuation_earnings:f64,migrate:bool){
    let profile=companies::catalog().profiles.get(&a.branche).copied().unwrap_or(companies::catalog().default_profile);
        let expected = profile.fcf_margin / profile.ps;
        let residual = ((valuation_earnings / a.market_cap.max(1.0) - expected) / expected.max(0.02))
            .clamp(-0.8, 0.8);
        a.fundamental_repricing_remaining = (residual * 0.050
            + (a.revenue_growth - a.previous_revenue_growth) * 0.80
            + (crate::funded_companies::profit_margin(a) - crate::funded_companies::previous_profit_margin(a)) * 0.70
            + (a.dividend_yield - a.previous_dividend_yield) * 0.15)
            .clamp(-0.12, 0.12);
        a.fundamental_repricing_days = 22;
        let actual = a.revenue_growth
            + (crate::funded_companies::profit_margin(a) - crate::funded_companies::previous_profit_margin(a)) * 0.8
            + (a.eps - a.previous_eps) / a.previous_eps.abs().max(0.1) * 0.35;
        expectations(a.psychology.get_or_insert_with(Default::default), actual);
        if migrate {rating(a);}
}
pub fn opportunity_sector(w: &GenesisWorld) -> Option<String> {
    let mut best = None;
    let mut score = 0.35;
    for sector in &companies::catalog().sectors {
        if let Some(outputs) = companies::catalog().sector_outputs.get(sector) {
            let mut value = 0.0;
            for code in outputs {
                value += crate::real_economy::opportunity(&w.finance, code);
            }
            if value > score {
                best = Some(sector.clone());
                score = value;
            }
        }
    }
    best
}
fn least(w: &mut GenesisWorld, candidates: Vec<String>, country: bool) -> String {
    let mut best = (usize::MAX, f64::INFINITY, String::new());
    for candidate in candidates {
        let count = w
            .finance
            .market
            .companies
            .iter()
            .filter(|r| {
                if country {
                    r.asset.land == candidate
                } else {
                    r.asset.branche == candidate
                }
            })
            .count();
        let noise = w.rng.random();
        if (count, noise) < (best.0, best.1) {
            best = (count, noise, candidate);
        }
    }
    best.2
}
pub fn spawn(w: &mut GenesisWorld, sector: Option<String>, date: NaiveDate) -> String {
    let real=crate::worldstart::enabled(&w.finance);
    let sector = if real {sector.or_else(||opportunity_sector(w)).or_else(||{
        let weights:Vec<f64>=companies::catalog().sectors.iter().map(|s|w.finance.opening.worldstart.as_ref().unwrap().roots.iter().map(|r|r.economy*r.sectors.iter().find(|(n,_)|n==s).map_or(0.0,|(_,v)|*v)).sum()).collect();
        Some(companies::catalog().sectors[crate::worldstart::weighted(&mut w.rng,&weights)].clone())
    })} else {sector};
    let country = if real {
        let sector=sector.as_ref().unwrap();
        let roots=&w.finance.opening.worldstart.as_ref().unwrap().roots;
        let weights:Vec<_>=w.finance.opening.countries.iter().map(|c|c.values.bip_abs.max(0.0)*roots.iter().find(|r|r.country==c.country).unwrap().sectors.iter().find(|(s,_)|s==sector).unwrap().1).collect();
        w.finance.opening.countries[crate::worldstart::weighted(&mut w.rng,&weights)].country.clone()
    }else{least(
        w,
        w.finance
            .opening
            .countries
            .iter()
            .map(|c| c.country.clone())
            .collect(),
        true,
    )};
    let sector = sector
        .or_else(|| opportunity_sector(w))
        .unwrap_or_else(|| least(w, companies::catalog().sectors.clone(), false));
    let names = w
        .finance
        .market
        .companies
        .iter()
        .map(|r| r.asset.name.clone())
        .collect();
    let mut tickers: HashSet<_> = w
        .finance
        .market
        .companies
        .iter()
        .map(|r| r.ticker.clone())
        .collect();
    tickers.extend(w.daily.retired_companies.iter().cloned());
    if let Some(s)=&w.finance.opening.mergers{tickers.extend(s.merged.iter().cloned());}
    let start_cap=if real{
        let root=w.finance.opening.worldstart.as_ref().unwrap().roots.iter().find(|r|r.country==country).unwrap();
        let weight=root.sectors.iter().find(|(s,_)|*s==sector).unwrap().1;
        Some(root.listed_capital*weight/(w.finance.market.companies.iter().filter(|c|c.asset.land==country&&c.asset.branche==sector).count()+1)as f64)
    }else{None};
    let mut row = companies::spawn(
        &mut w.rng,
        &country,
        &sector,
        &names,
        &tickers,
        w.finance.market.companies.len(),
        &date_label(date),
        start_cap,
    );
    if real {
        let root=w.finance.opening.worldstart.as_ref().unwrap().roots.iter().find(|r|r.country==country).unwrap();
        let weight=root.sectors.iter().find(|(s,_)|*s==sector).unwrap().1;
        let reference=4.0*((1_000_000_000.0/companies::catalog().profiles[&sector].ps).sqrt()/95.0*(1.0+row.asset.fcf_margin.clamp(-0.35,0.45))).max(12.0);
        let revenue_budget=root.listed_capital*weight/companies::catalog().profiles[&sector].ps;
        let coefficient=reference*root.economy*weight*16.0/revenue_budget.max(1e-9);
        row.asset.production.capacity_per_revenue=Some(coefficient);
        row.asset.production.production_capacity=row.asset.revenue*coefficient;
        crate::worldstart::restrict_coastal_output(&row.asset.land,&row.asset.branche,&mut row.asset.production);
    }
    if w.finance.opening.funded_companies.is_some() {
        let m=&w.finance.opening.countries.iter().find(|c|c.country==country).unwrap().values;
        crate::funded_companies::initialize_company(&mut row.asset,crate::funded_companies::price_factor(m));
    }
    let ticker = row.ticker.clone();
    if w.finance.opening.regional_trade.is_some() {
        // An IPO created after today's production starts producing tomorrow.
        // Installed capacity is not already delivered output or input demand.
        let a=row.asset.activity.get_or_insert_with(Default::default).make_mut();
        a.input_availability=1.;
        a.realised=Some(crate::regional_supply::RealisedProduction {coverage:1.,..Default::default()});
    }
    let sales=w.finance.market.companies.iter().any(|c|c.asset.sales.is_some());
    w.finance.market.companies.push(row);
    {let i=w.finance.market.companies.len()-1;crate::demand_planning::new_company(&mut w.finance,i);}
    if sales {let i=w.finance.market.companies.len()-1;crate::company_sales::initialize_one(&mut w.finance,i);}
    if w.finance.opening.financial_distress==Some(1){crate::financial_distress::initialize_one(&mut w.finance.market.companies.last_mut().unwrap().asset,date);}
    if real {crate::market_opening::ensure_real_sector_index(&mut w.finance.market,&country,&sector,&date_label(date));}
    ticker
}
pub fn lifecycle(w: &mut GenesisWorld, date: NaiveDate) {
    let mut failed: Vec<_> = w
        .finance
        .market
        .companies
        .iter()
        .filter(|r| {
            let a = &r.asset;
            if let Some(s)=crate::financial_distress::state(a){return a.branche!="Finanzen" && s.status==crate::financial_distress::Status::Failed;}
            a.distress_months >= 9
                && a.cash_reserves <= a.revenue.max(1.0) * 0.005
                && a.debt_to_market_cap >= 0.85
                && a.free_cash_flow <= a.report.as_ref().map_or(0.0, |r| r.interest_expense)
                && (ratings::rating_index(Some(&a.rating)) >= ratings::rating_index(Some("B-"))
                    || credit_score(a) <= -2.6)
        })
        .map(|r| {
            (
                r.ticker.clone(),
                r.asset.name.clone(),
                r.asset.branche.clone(),
            )
        })
        .collect();
    failed.extend(crate::bank_resolution::process(w,date));
    retire(w,failed,date);
}
pub(crate) fn retire(w:&mut GenesisWorld,mut failed:Vec<(String,String,String)>,date:NaiveDate){
    failed.retain(|(t,_,_)|!w.daily.retired_companies.contains(t));
    if failed.is_empty() {
        return;
    }
    let names = failed
        .iter()
        .take(3)
        .map(|r| r.1.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let sectors = failed
        .iter()
        .map(|r| r.2.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(", ");
    if crate::bank_resolution::enabled(w){crate::fund_daily::retire_stocks(w,&failed.iter().map(|r|r.0.clone()).collect());}
    for (ticker, _, _) in &failed {
        w.daily
            .player_events
            .push(crate::investor_types::PlayerEvent::Delist {
                ticker: ticker.clone(),
                corporate: true,
            });
        w.finance.market.companies.retain(|r| r.ticker != *ticker);
        w.daily.retired_companies.insert(ticker.clone());
        for b in &mut w.finance.bonds.bonds {
            if b.ticker.as_deref() == Some(ticker) {
                b.rating = "D".into();
                b.default_risk = 1.0;
                b.defaulted = Some(true);
                b.price = b.price.min(40.0);
            }
        }
        for d in &mut w.derivatives {
            if d.asset.instrument_type == "Corporate Credit Default Swap"
                && d.asset.terms.underlying.as_deref() == Some(ticker.as_str())
            {
                let l = d.asset.live.get_or_insert_with(Default::default);
                l.credit_event = Some(true);
                l.default_probability = Some(1.0);
            }
        }
        for f in &mut w.finance.funds {
            f.asset
                .holdings
                .entries
                .retain(|h| !(h.asset_type == "Stock" && h.ticker == *ticker));
            let total = sum(f.asset.holdings.entries.iter().map(|h| h.weight));
            if total > 0.0 {
                for h in &mut f.asset.holdings.entries {
                    h.weight /= total;
                }
            }
            f.asset.allocations_dirty = true;
            f.asset.distribution_yield_dirty = true;
        }
        w.finance.fund_runtime_cache_dirty = true;
        crate::fund_daily::invalidate(w);
    }
    let mut count = 0;
    while !crate::worldstart::enabled(&w.finance) && !crate::bank_resolution::enabled(w) && w.finance.market.companies.len() < 1280 {
        spawn(w, None, date);
        count += 1;
    }
    add_news(
        w,
        format!(
            " INSOLVENCY: {names} defaulted in {sectors}. {count} new IPOs entered the market."
        ),
        "ROT",
    );
}
pub fn commodities(w: &mut GenesisWorld, _growth: f64) {
    for row in &mut w.finance.opening.commodities {
        let a = &mut row.asset;
        // Report only new monthly information. Ongoing events already affect
        // physical balances and market stress; do not repeat a blanket sell signal.
        let result = w.rng.uniform(-0.12, 0.15);
        a.news_momentum = result;
        let q = a.quantities.as_mut().unwrap();
        let cost = a.extraction.as_mut().unwrap();
        let extraction = cost.extraction_cost.max(1.0);
        let momentum = a.aenderung / 100.0;
        let mut noise = w.rng.uniform(-0.006, 0.006);
        if ["Energietraeger", "Energieträger"].contains(&a.kategorie.as_str()) {
            noise += 0.0015;
        }
        let cost_change = ((noise + result * 0.006).clamp(-0.018, 0.018) + momentum.abs() * 0.015)
            .clamp(-0.025, 0.025);
        cost.previous_extraction_cost = extraction;
        cost.extraction_cost = (extraction * (1.0 + cost_change)).max(1.0);
        cost.extraction_cost_change = cost_change;
        // Reporting reads the last measured physical balance. The next real
        // production pass retains that basis instead of comparing against a
        // second, randomly invented production/demand/inventory update.
        expectations(
            a.psychology.get_or_insert_with(Default::default),
            q.demand_change - q.production_change.unwrap_or(0.0) * 0.6 + cost_change * 0.4,
        );
        a.foerder_menge = q.extraction_balance.unwrap_or(-q.imbalance).clamp(-3.0, 3.0);
    }
}
pub fn production_news(w: &mut GenesisWorld, date: NaiveDate) {
    let mut stats: Vec<(String, [f64; 4])> = vec![];
    for row in &w.finance.market.companies {
        let a = &row.asset;
        if a.branche.is_empty() {
            continue;
        }
        let i = stats
            .iter()
            .position(|p| p.0 == a.branche)
            .unwrap_or_else(|| {
                stats.push((a.branche.clone(), [0.0; 4]));
                stats.len() - 1
            });
        let s = &mut stats[i].1;
        s[0] += 1.0;
        s[1] += a.activity.as_ref().map_or(0.0, |v| v.capacity_growth);
        s[2] += a.production.capacity_utilization;
        s[3] += a.activity.as_ref().map_or(0.0, |v| v.production_score);
    }
    for (_, s) in &mut stats {
        for i in 1..4 {
            s[i] /= s[0].max(1.0);
        }
    }
    if let Some((sector, s)) = stats
        .iter()
        .max_by(|a, b| a.1[1].total_cmp(&b.1[1]).then(std::cmp::Ordering::Greater))
    {
        if s[1] >= 0.018 {
            add_news(
                w,
                format!(
                    " CAPACITY TREND: {sector} companies are expanding capacity by {:.1}% as demand stays firm.",
                    s[1] * 100.0
                ),
                "GRUEN",
            );
        }
    }
    if let Some((sector, s)) = stats
        .iter()
        .filter(|(_, s)| s[2] >= 0.94 && s[3] >= 0.045)
        .max_by(|a, b| a.1[3].total_cmp(&b.1[3]).then(std::cmp::Ordering::Greater))
    {
        add_news(
            w,
            format!(
                " SECTOR MOMENTUM: {sector} is running hot with {:.0}% utilization and positive production scores.",
                s[2] * 100.0
            ),
            "GRUEN",
        );
    }
    if crate::worldstart::enabled(&w.finance) || w.finance.market.companies.len() < 1300 {
        if let Some(sector) = opportunity_sector(w) {
            let rows: Vec<_> = w
                .finance
                .market
                .companies
                .iter()
                .filter(|r| r.asset.branche == sector)
                .collect();
            let shortage = sum(rows.iter().map(|r| {
                r.asset
                    .activity
                    .as_ref()
                    .map_or(0.0, |a| a.supply_chain_shortage)
            })) / rows.len().max(1) as f64;
            if shortage >= 0.12 {
                let ticker = spawn(w, Some(sector.clone()), date);
                let name = w
                    .finance
                    .market
                    .companies
                    .last()
                    .unwrap()
                    .asset
                    .name
                    .clone();
                add_news(
                    w,
                    format!(
                        " IPO: {ticker} {name} listed in {sector} to answer persistent supply-chain demand."
                    ),
                    "GRUEN",
                );
            }
        }
    }
    let mut pressure = vec![];
    let mut strength = vec![];
    let mut trade = vec![];
    let mut shifts = vec![];
    for c in &mut w.finance.opening.countries {
        let a = c.values.activity.as_mut().map(|a|a.make_mut()).unwrap();
        if let Some(change) = a.profile_change_news.take() {
            let gaining = change["gaining_sector"].as_str().unwrap_or("");
            let losing = change["losing_sector"].as_str().unwrap_or("");
            let suffix = if losing.is_empty() {
                String::new()
            } else {
                format!(" while {losing} loses relative focus")
            };
            shifts.push(format!(
                " STRUCTURAL SHIFT: {} shifts long-term specialization toward {gaining}{suffix}.",
                c.country
            ));
        }
        if a.import_dependency >= 0.34 && !a.main_bottleneck.is_empty() {
            pressure.push((
                c.country.clone(),
                a.main_bottleneck.clone(),
                a.import_dependency,
            ));
        }
        if a.export_strength >= 0.30 && !a.main_sector.is_empty() {
            strength.push((c.country.clone(), a.main_sector.clone(), a.export_strength));
        }
        if let Some((partner, value)) = a.trade_partners.0.first() {
            trade.push((c.country.clone(), partner.clone(), *value));
        }
    }
    for text in shifts {
        add_news(w, text, "WEISS");
    }
    pressure.sort_by(|a, b| b.2.total_cmp(&a.2));
    strength.sort_by(|a, b| b.2.total_cmp(&a.2));
    trade.sort_by(|a, b| b.2.total_cmp(&a.2));
    if !pressure.is_empty() {
        let details = pressure
            .iter()
            .take(5)
            .map(|(c, b, v)| format!("{c}: {b} ({:.1}% import dependency)", v * 100.0))
            .collect::<Vec<_>>()
            .join("; ");
        add_news(
            w,
            format!(
                " COUNTRY PRESSURE SUMMARY: Import pressure is elevated in {} countries. {details}.",
                pressure.len()
            ),
            "ROT",
        );
    }
    if !strength.is_empty() {
        let details = strength
            .iter()
            .take(6)
            .map(|(c, s, v)| format!("{c}: {s} ({:.1}% export strength)", v * 100.0))
            .collect::<Vec<_>>()
            .join("; ");
        add_news(
            w,
            format!(
                " COUNTRY STRENGTH SUMMARY: Export strength improved across {} countries. {details}.",
                strength.len()
            ),
            "GRUEN",
        );
    }
    if !trade.is_empty() {
        let details = trade
            .iter()
            .take(8)
            .map(|(c, p, _)| format!("{c}-{p}"))
            .collect::<Vec<_>>()
            .join("; ");
        add_news(
            w,
            format!(
                " TRADE FLOW SUMMARY: Cross-border supply-chain trade expanded across {} country routes. Key routes: {details}.",
                trade.len()
            ),
            "WEISS",
        );
    }
}
