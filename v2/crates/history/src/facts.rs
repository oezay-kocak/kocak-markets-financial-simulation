//! Direct projection of original EconomicDataStore row helpers; no world clone.
use kocak_engine::{history::parse_date, world_start::GenesisWorld};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
mod report;
pub(crate) use report::DailyFacts;
pub type Rows = Vec<Vec<Value>>;
pub type Tables = BTreeMap<String, Rows>;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Facts {
    pub date: String,
    pub report: bool,
    pub tables: Tables,
}
#[derive(Deserialize)]
pub struct Schema {
    pub tables: BTreeMap<String, Vec<(String, String)>>,
    pub specs: Vec<(String, String, String, String)>,
    pub yearly_only_specs: Vec<(String, String, String, String)>,
}
pub fn schema() -> &'static Schema {
    static DATA: std::sync::OnceLock<Schema> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/v1-history-schema.json"))
            .expect("Original V1 schema")
    })
}
macro_rules! row {($($v:expr),*$(,)?)=>{vec![$(json!($v)),*]};}
fn add(t: &mut Tables, name: &str, row: Vec<Value>) {
    t.get_mut(name).expect("schema table").push(row);
}
fn mapped(m: &BTreeMap<String, f64>, key: &str) -> f64 {
    m.get(key).copied().unwrap_or(0.0)
}

pub(crate) fn household_row(region:&str,m:&kocak_engine::households::Month)->Vec<Value>{
    row![m.date,region,m.population,m.working_age,m.employed,m.not_employed,m.net_income,m.price_index,m.liquid,m.income,m.consumption,m.savings,m.investment_potential,m.planned_consumption]
}
pub(crate) fn bank_row(date:&str,region:&str,b:&kocak_engine::banking::Bank)->Vec<Value>{
    row![date,region,b.ticker,b.corporate_loans,b.household_loans,b.deposits,b.equity,b.profit,b.interest_income,b.interest_expense,b.operating_costs,b.losses,b.deposit_rate,b.corporate_rate,b.household_rate,b.capital_ratio(),b.health()]
}
pub fn project(w: &GenesisWorld, full: bool) -> Result<Facts, String> {
    project_mode(w, full, true)
}
fn fund_rows(funds: &[kocak_engine::fund_opening::ListedFund], date: &str) -> Rows {
    let mut rows = Vec::with_capacity(funds.iter().map(|r| r.asset.holdings.entries.len()).sum());
    for r in funds {
        for h in &r.asset.holdings.entries {
            rows.push(row![date, r.ticker, h.ticker, h.asset_type, h.weight]);
        }
    }
    rows
}
fn company_rows(companies: &[kocak_engine::companies::ListedCompany], date: &str) -> Tables {
    let timer=crate::day_profile::begin();
    let mut company_daily=Vec::with_capacity(companies.len());
    // Existing collection lengths give a cheap upper bound. Do not visit every
    // input history once for reservation and again to emit its current value.
    let capacity=companies.iter().map(|r| {
        r.asset.production.output_mix.0.len()
            +r.asset.activity.as_ref().map_or(0,|a|a.company_input_history.len())
    }).sum();
    let mut company_output_daily=Vec::with_capacity(capacity);
    for r in companies {
        let a = &r.asset;
        let act = a.activity.as_ref();
        company_daily.push(
            row![
                date,
                r.ticker,
                a.name,
                a.land,
                a.branche,
                a.rating,
                a.kurs,
                a.market_cap,
                a.revenue,
                a.free_cash_flow,
                a.production.production_capacity,
                a.production.capacity_utilization,
                act.map_or(0.0, |v| v.production_score),
                act.map_or(0.0, |v| v.input_availability),
                act.map_or(0.0, |v| v.supply_chain_shortage)
            ],
        );
        let mix = &a.production.output_mix.0;
        let total = kocak_engine::python_numeric::sum(
            mix.iter()
                .filter(|(k, v)| !k.is_empty() && *v > 0.0)
                .map(|(_, v)| *v),
        );
        if let Some(real)=act.and_then(|a|a.realised.as_ref()) {
            let total:f64=real.outputs.values().sum();
            for (code,amount) in &real.outputs {company_output_daily.push(row![date,r.ticker,"Produces",code,if total>0.{amount/total}else{0.},amount]);}
        } else if total > 0.0 {
            for (code, share) in mix {
                if !code.is_empty() && *share > 0.0 {
                    company_output_daily.push(
                        row![
                            date,
                            r.ticker,
                            "Produces",
                            code,
                            share / total,
                            a.production.production_capacity.max(0.0) * share / total
                        ],
                    );
                }
            }
        }
        if let Some(act) = act {
            for (code, h) in &act.company_input_history {
                if let Some(p) = h.history.back() {
                    company_output_daily.push(
                        row![date, r.ticker, "Needs", code, 0.0, p.0],
                    );
                }
            }
        }
    }

    crate::day_profile::end("report_company_rows",timer);
    [("company_daily".into(),company_daily),("company_output_daily".into(),company_output_daily)].into_iter().collect()
}
fn project_mode(w: &GenesisWorld, full: bool, parallel_report: bool) -> Result<Facts, String> {
    project_internal(w, full, parallel_report, false)
}
fn project_internal(w: &GenesisWorld, full: bool, parallel_report: bool, deferred_report: bool) -> Result<Facts, String> {
    use chrono::{Datelike, NaiveDate};
    let f = &w.finance;
    let o = &f.opening;
    let date = if full {
        &o.datum
    } else {
        w.daily.last_completed.as_ref().unwrap_or(&o.datum)
    };
    let day = parse_date(date)?;
    let date = day.to_string();
    let report = full || day.day() == 15;
    let mut t: Tables = schema()
        .tables
        .keys()
        .map(|k| (k.clone(), vec![]))
        .collect();
    macro_rules! asset {
        ($kind:expr,$ticker:expr,$a:expr,$region:expr,$sector:expr,$rev:expr,$fcf:expr,$rating:expr) => {{
            let a = $a;
            add(
                &mut t,
                "asset_daily",
                row![
                    date,
                    $ticker,
                    $kind,
                    a.name,
                    $region,
                    $sector,
                    a.kurs,
                    a.aenderung,
                    a.market_cap,
                    $rev,
                    $fcf,
                    $rating
                ],
            );
        }};
    }
    std::thread::scope(|scope| {
        // One optional scoped worker, only for a large report. It borrows existing
        // companies, never the RNG, and rejoins before returning/confirming the day.
        let worker = if report && !deferred_report && parallel_report && f.market.companies.len() >= 256 {
            let companies = f.market.companies.as_slice();
            let report_date = date.as_str();
            std::thread::Builder::new()
                .name("report-company-rows".into())
                .spawn_scoped(scope, move || company_rows(companies, report_date))
                .ok()
        } else {
            None
        };
        if report && crate::day_profile::begin().is_some() {
            eprintln!(
                "{}",
                json!({"report_company_count":f.market.companies.len(),"parallel_report":worker.is_some()})
            );
        }
        let past:Vec<_>=o.mergers.as_ref().into_iter().flat_map(|s|s.past_rows.iter()).filter(|(d,_)|*d==date).map(|(_,r)|r).collect();
        for r in f.market.companies.iter().filter(|r|!past.iter().any(|p|p.ticker==r.ticker)).chain(past.iter().copied()) {
            let a = &r.asset;
            asset!(
                "Stock",
                r.ticker,
                a,
                a.land,
                a.branche,
                a.revenue,
                a.free_cash_flow,
                a.rating
            );
        }
        for r in &o.commodities {
            let a = &r.asset;
            asset!("Commodity", r.ticker, a, "GD", a.kategorie, 0.0, 0.0, "");
        }
        for r in &f.market.cryptos {
            let a = &r.asset;
            asset!("Crypto", r.ticker, a, "GD", a.branche, 0.0, 0.0, "");
        }
        for r in &f.funds {
            let a = &r.asset;
            asset!("Fund", r.ticker, a, a.land, a.branche, 0.0, 0.0, "");
        }
        for r in &f.market.indices {
            let a = &r.asset;
            asset!("Index", r.ticker, a, a.land, a.branche, 0.0, 0.0, "");
        }
        for r in &w.derivatives {
            let a = &r.asset;
            asset!("Derivative", r.ticker, a, a.land, a.branche, 0.0, 0.0, "");
        }
        for r in &o.commodities {
            let a = &r.asset;
            let q = a.quantities.as_ref();
            add(
                &mut t,
                "product_daily",
                row![
                    date,
                    r.ticker,
                    "Commodity",
                    a.name,
                    a.kategorie,
                    q.map_or(a.foerder_menge, |q| q.supply),
                    q.map_or(0.0, |q| q.demand),
                    q.map_or(0.0, |q| q.inventories),
                    q.map_or(0.0, |q| q.shortage),
                    q.map_or(0.0, |q| q.price_pressure),
                    a.kurs
                ],
            );
        }
        for r in &o.products {
            let a = &r.asset;
            add(
                &mut t,
                "product_daily",
                row![
                    date,
                    r.code,
                    "Processed Product",
                    a.name,
                    a.kategorie,
                    a.supply,
                    a.demand,
                    a.inventories,
                    a.shortage,
                    a.price_pressure,
                    a.price_index
                ],
            );
        }
        if report {
            if !deferred_report {
                let allocations = fund_rows(&f.funds, &date);
                t.insert("fund_allocation_daily".into(), allocations);
            }
            for r in &o.countries {
                let a = &r.values;
                let act = a.activity.as_ref().ok_or("Länderaktivität fehlt.")?;
                add(
                    &mut t,
                    "country_daily",
                    row![
                        date,
                        r.country,
                        a.bevoelkerung,
                        a.bip_abs,
                        a.bip_prozent,
                        a.zins,
                        a.inflation,
                        a.arbeitslosigkeit,
                        a.rating,
                        act.trade_balance,
                        act.import_dependency,
                        act.export_strength,
                        act.main_sector,
                        act.main_bottleneck,
                        a.debt_to_gdp,
                        a.credit_growth,
                        a.expected_growth,
                        a.expected_inflation,
                        a.expected_rate,
                        a.macro_surprise_momentum,
                        a.balance_sheet
                    ],
                );
                let codes: BTreeSet<_> = act
                    .regional_supply
                    .keys()
                    .chain(act.regional_demand.keys())
                    .chain(act.exports.keys())
                    .chain(act.imports.keys())
                    .collect();
                for code in codes {
                    let ex = mapped(&act.exports, code);
                    let im = mapped(&act.imports, code);
                    add(
                        &mut t,
                        "country_trade_daily",
                        row![
                            date,
                            r.country,
                            code,
                            mapped(&act.regional_supply, code),
                            mapped(&act.regional_demand, code),
                            ex,
                            im,
                            ex - im,
                            mapped(&act.regional_shortage, code),
                            mapped(&act.regional_pressure, code)
                        ],
                    );
                }
                if let Some(wf) = &act.workforce {
                    if wf.last_aggregation_date == date && wf.population_interval_years > 0.0 {
                        let mut v = row![
                            wf.last_aggregation_date,
                            r.country,
                            wf.model_version,
                            wf.activated_on,
                            a.bevoelkerung,
                            act.birth_rate,
                            act.death_rate,
                            a.population_growth,
                            wf.population_interval_years,
                            wf.population_interval_end,
                            wf.population_growth_annualized
                        ];
                        for pool in ["aggregate"] {
                            for m in [&wf.supply, &wf.demand, &wf.coverage, &wf.shortage] {
                                v.push(json!(mapped(m, pool)));
                            }
                        }
                        add(&mut t, "country_workforce_monthly", v);
                    }
                }
            }
        }
        // Monthly flows close independently of the existing 15th-day reports.
        // Full projections also cover saving between month-end and the next step.
        if full || day.day()==1 {
            for c in &o.countries {
                if let Some(month)=kocak_engine::households::completed(&c.values,day){
                    add(&mut t,"country_household_monthly",household_row(&c.country,&month));
                }
            }
        }
        if report && w.daily.releases.is_none() {for c in &o.countries{if let Some(s)=c.values.activity.as_ref().and_then(|a|a.banking.as_ref()){
            if s.month_fraction>=1.-1e-12 {if let Some(date)=&s.last_report{for b in &s.banks{add(&mut t,"bank_monthly",bank_row(date,&c.country,b));}}}
        }}}
        for (metric, v) in &o.global_macro {
            if metric=="global_gdp_growth" && kocak_engine::stable_markets::enabled(w) && kocak_engine::stable_markets::global_growth(w).is_none(){continue;}
            add(&mut t, "global_macro_daily", row![date, metric, v]);
        }
        if let Some(code) = kocak_engine::global_view::market_regime_code(&w.market_regime) {
            add(&mut t, "global_macro_daily", row![date, kocak_engine::global_view::MARKET_REGIME_KEY, code]);
        }
        for r in &o.forex_history {
            if let Some(p) = r.points.last() {
                let (base, quote) = r
                    .pair
                    .split_once('/')
                    .or_else(|| r.pair.split_once('_'))
                    .unwrap_or_else(|| r.pair.split_at(3.min(r.pair.len())));
                add(&mut t, "forex_daily", row![date, r.pair, base, quote, p.0]);
            }
        }
        for b in &f.bonds.bonds {
            if b.last_price_update_ordinal != day.num_days_from_ce() {
                continue;
            }
            add(
                &mut t,
                "bond_daily",
                row![
                    date,
                    b.symbol,
                    b.issuer,
                    b.region,
                    b.issuer_type,
                    b.price,
                    b.yield_to_maturity,
                    b.coupon,
                    b.maturity_years,
                    b.rating,
                    b.issuer_type,
                    b.category,
                    b.default_risk,
                    b.liquidity,
                    parse_date(&b.maturity_date)?.to_string(),
                    b.aenderung,
                    b.duration
                ],
            );
        }
        let p = &o.player;
        let cash = p.bargeld + mapped(&p.forex_depot, "GD");
        add(
            &mut t,
            "portfolio_daily",
            row![
                date,
                cash,
                p.wealth_history.last().map_or(cash, |p| p.0),
                p.depot.0.len(),
                p.perpetuals.0.len()
            ],
        );
        let mut news: Vec<&Value> = if w.daily.player_news.is_empty() {
            o.status.news.iter().collect()
        } else {
            let mut rows: Vec<_> = w.daily.player_news.iter().chain(&o.status.news).collect();
            rows.sort_by_key(|v| {
                std::cmp::Reverse(
                    v.get(0)
                        .and_then(Value::as_str)
                        .and_then(|s| parse_date(s).ok())
                        .unwrap_or(NaiveDate::MIN),
                )
            });
            rows.truncate(50);
            rows
        };
        for n in news.drain(..) {
            let Some(a) = n.as_array() else { continue };
            if a.len() < 3 {
                continue;
            }
            if a[0].as_str().and_then(|s| parse_date(s).ok()) != Some(day) {
                continue;
            }
            let body = a[1].as_str().unwrap_or("");
            let category = a[2].as_str().unwrap_or("");
            add(&mut t, "news_events", row![date, body, category]);
            let kind = event_type(body);
            let scope = match kind {
                "country_trade" | "central_bank" => "country",
                "new_company" | "default" | "capacity_trend" | "sector_momentum"
                | "rating_migration" | "distress" | "recovery" => "company",
                "crypto_shutdown" => "crypto",
                "portfolio_risk" => "portfolio",
                _ => "market",
            };
            let text = body.trim();
            let tail = text.split_once(':').map_or(text, |(_, v)| v);
            let entity = tail
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches([',', '.', ';']);
            let severity = match category.to_uppercase().as_str() {
                "ROT" | "CRITICAL" | "HIGH" => "negative",
                "GRUEN" | "GREEN" | "POSITIVE" => "positive",
                "ZENTRALBANK" | "CENTRAL BANK" => "policy",
                _ => "neutral",
            };
            add(
                &mut t,
                "event_log",
                row![date, kind, scope, entity, body, severity],
            );
            if matches!(
                kind,
                "default"
                    | "new_company"
                    | "crypto_shutdown"
                    | "central_bank"
                    | "rating_migration"
                    | "distress"
                    | "recovery"
            ) {
                let identity = format!("{date}|{kind}|{scope}|{entity}|{body}");
                let id = format!("{:x}", Sha256::digest(identity.as_bytes()));
                add(
                    &mut t,
                    "structural_event",
                    row![&id[..24], date, kind, scope, entity, body, severity, "{}"],
                );
            }
        }
        for r in &o.countries {
            if let Some(p) = r.values.activity.as_ref().and_then(|v| v.politics.as_ref()) {
                add(
                    &mut t,
                    "country_politics_snapshot",
                    row![
                        date,
                        r.country,
                        p["revision"],
                        serde_json::to_string(p).map_err(|e| e.to_string())?
                    ],
                );
            }
        }
        for r in &w.daily.politics_months {
            if let Some(row) = r.as_array() {
                add(&mut t, "country_politics_monthly", row.clone());
            }
        }
        for (date, id, region, kind, metadata) in &w.politics_events {
            add(
                &mut t,
                "politics_events",
                row![date, id, region, kind, metadata],
            );
        }
        for (phase, ms) in &w.daily.phase_timings {
            add(&mut t, "phase_metric_daily", row![date, phase, ms]);
        }
        if report && !deferred_report {
            let companies = if let Some(worker) = worker {
                worker
                    .join()
                    .map_err(|_| "Berichtserfassung wurde unerwartet beendet.")?
            } else {
                company_rows(&f.market.companies, &date)
            };
            let mut companies=companies;
            if !past.is_empty(){let old:Vec<_>=past.iter().map(|r|(*r).clone()).collect();for (table,rows) in company_rows(&old,&date){let dest=companies.entry(table).or_default();dest.retain(|row|!past.iter().any(|r|row[1].as_str()==Some(&r.ticker)));dest.extend(rows);}}
            t.extend(companies);
        }
        if let Some(s)=&w.daily.releases{
            if let Some(rows)=t.get_mut("company_daily"){for row in rows{if let Some(p)=row.get(1).and_then(Value::as_str).and_then(|id|s.companies.get(id)){for (i,key) in [(8,"revenue"),(9,"free_cash_flow")]{if let Some(v)=p.fields.get(key){row[i]=v.clone();}}}}}
            for n in &s.events{let unavailable=n.indicator=="BIP-Wachstum"&&w.finance.opening.countries.iter().find(|c|c.country==n.country).and_then(|c|kocak_engine::aggregate_activity::period_serial(&c.values,&n.period)).is_some_and(|n|n<2);let actual=(!unavailable).then_some(n.actual);let expected=(!unavailable).then_some(n.expected);let surprise=(!unavailable).then_some(n.actual-n.expected);add(&mut t,"publication_event",row![n.at.get(..10),n.id,n.at,n.kind,n.country,n.ticker,n.period,n.indicator,n.previous,expected,actual,surprise,n.unit,format!("{}:{}:{}",n.kind,n.country,n.indicator)]);}
            for (ticker,region,q) in &s.quarters{if let Some(bank)=s.companies.get(ticker).and_then(|p|p.fields.get("__bank")).and_then(|v|serde_json::from_value::<kocak_engine::banking::Bank>(v.clone()).ok()){add(&mut t,"bank_monthly",bank_row(&q.at[..10],region,&bank));}add(&mut t,"company_quarterly",row![q.at.get(..10),ticker,region,q.period,q.at,q.revenue,q.profit,q.cash_flow,q.eps,q.cash,q.debt,q.equity,q.expected,q.profit-q.expected,q.funded.as_ref().map(|d|d.investment),q.funded.as_ref().map(|d|d.research),q.funded.as_ref().map(|d|d.capacity),q.funded.as_ref().map(|d|d.innovation),q.acquisition_cash_flow,u32::from(q.final_report)]);}
        }
        if let Some(s)=&w.daily.prices{for p in &s.publications{let m=&p.measurement;add(&mut t,"country_prices_monthly",row![p.at.get(..10),p.country,m.period,p.at,m.index,m.monthly,m.annual,m.basis,m.days]);}}
        if let Some(s)=&w.finance.opening.property {for (land,p) in &s.publications {
            let mut v=row![p.at.get(..10),land,p.period,p.at];
            for m in &p.markets {v.extend(row![m.stock,m.demand,m.occupied,m.rent,m.price,m.vacancy(),m.completions,m.construction,m.yield_rate()]);}
            v.extend(row![p.mortgages,p.mortgage_lgd]);add(&mut t,"country_property_monthly",v);
        }}
        if let Some(s)=&w.finance.opening.energy{for p in &s.publications{let f=&p.flow;let mut v=row![p.date,p.country,p.period];v.extend(p.mix.iter().map(|v|json!(v)));v.extend(row![f.production,f.demand,f.imports,f.exports,if f.demand>0.{f.served/f.demand}else{1.},100.*f.price/f.days.max(1)as f64,f.days]);add(&mut t,"country_energy_monthly",v);}}
        if let Some(s)=&w.finance.opening.resources{for p in &s.publications{let v=&p.values;add(&mut t,"country_resource_monthly",row![p.at.get(..10),p.country,p.code,p.period,p.at,v.known,v.production,v.finds,v.annual_production,p.days,format!("{}:{}",p.country,p.code)]);}}
        if let Some(s)=&w.finance.opening.mergers{for o in &s.events{add(&mut t,"structural_event",row![format!("{}:{}",o.id,o.status),&o.at[..10],format!("merger_{}",o.status),o.country,o.buyer,format!("{} / {}",o.buyer_name,o.target_name),"Neutral",serde_json::to_string(o).unwrap()]);}}
        Ok(Facts {
            date: date.clone(),
            report,
            tables: t,
        })
    })
}
fn event_type(s: &str) -> &'static str {
    let s = s.to_uppercase();
    for (ok, kind) in [
        (s.contains("INSOLVENCY") || s.contains("DEFAULT"), "default"),
        (s.contains("IPO"), "new_company"),
        (s.contains("CRYPTO SHUTDOWN"), "crypto_shutdown"),
        (
            s.contains("RATING")
                && ["UPGRADE", "DOWNGRADE", "MIGRATION"]
                    .iter()
                    .any(|t| s.contains(t)),
            "rating_migration",
        ),
        (s.contains("DISTRESS"), "distress"),
        (s.contains("RECOVER"), "recovery"),
        (s.contains("CAPACITY TREND"), "capacity_trend"),
        (s.contains("SECTOR MOMENTUM"), "sector_momentum"),
        (
            s.contains("COUNTRY") || s.contains("TRADE FLOW"),
            "country_trade",
        ),
        (
            s.contains("CENTRAL") || s.contains("POLICY") || s.contains("ZENTRALBANK"),
            "central_bank",
        ),
        (s.contains("MARGIN CALL"), "portfolio_risk"),
    ] {
        if ok {
            return kind;
        }
    }
    "market_news"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p35_parallel_report_preserves_all_facts_order_and_rng() {
        let mut w = kocak_engine::world_start::initialize_genesis(Default::default()).unwrap();
        let rng = serde_json::to_vec(&w.rng).unwrap();
        for (i, r) in w.finance.funds.iter_mut().enumerate() {
            r.asset.holdings.entries = (0..20)
                .map(|j| kocak_engine::fund_opening::FundHolding {
                    ticker: format!("A Ω {}", j % 3),
                    asset_type: "Stock".into(),
                    weight: 0.010000000000000002 + (i + j) as f64 / 1000.0,
                })
                .collect();
        }
        assert!(w.finance.market.companies.len() >= 256);
        for reversed in [false, true] {
            if reversed {
                w.finance.funds.reverse();
                w.finance.market.companies.reverse();
                for r in &mut w.finance.funds {
                    r.asset.holdings.entries.reverse();
                }
            }
            for (date, full) in [
                ("1990-01-14", false),
                ("1990-01-15", false),
                ("1990-01-14", true),
            ] {
                w.finance.opening.datum = format!("{date}T00:00:00");
                let serial = project_mode(&w, full, false).unwrap();
                let parallel = project_mode(&w, full, true).unwrap();
                assert_eq!(
                    serde_json::to_vec(&serial).unwrap(),
                    serde_json::to_vec(&parallel).unwrap(),
                    "all tables, scalars and row order: {date}, full={full}"
                );
                if parallel.report {
                    let expected: Rows = w
                        .finance
                        .funds
                        .iter()
                        .flat_map(|r| {
                            r.asset.holdings.entries.iter().map(move |h| {
                                row![date, r.ticker, h.ticker, h.asset_type, h.weight]
                            })
                        })
                        .collect();
                    assert_eq!(parallel.tables["fund_allocation_daily"], expected);
                }
                assert_eq!(serde_json::to_vec(&w.rng).unwrap(), rng);
            }
        }
    }
}
