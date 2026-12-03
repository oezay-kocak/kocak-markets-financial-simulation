//! W09: bounded public disclosures, independent of monthly private accounting.
use crate::{calendar::EconomicCalendarItem, real_state::Psychology, world_start::GenesisWorld};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
pub type Fields = BTreeMap<String, Value>;
const COMPANY_FIELDS: &[&str] = &[
    "revenue",
    "previous_revenue",
    "revenue_growth",
    "previous_revenue_growth",
    "free_cash_flow",
    "fcf_margin",
    "previous_fcf_margin",
    "eps",
    "previous_eps",
    "cash_reserves",
    "debt",
    "debt_to_market_cap",
    "dividend_yield",
    "previous_dividend_yield",
    "operating_health",
    "funding_rate",
    "interest_expense",
    "interest_coverage",
    "hedge_benefit",
    "capital_return",
    "bank_report",
];
const RAW_FIELDS: &[&str] = &[
    "production",
    "demand",
    "supply",
    "inventories",
    "production_change",
    "demand_change",
    "supply_change",
    "inventories_change",
    "extraction_cost",
    "previous_extraction_cost",
    "extraction_cost_change",
    "input_availability",
    "shortage",
    "surplus",
    "price_pressure",
    "previous_production",
    "previous_supply",
    "previous_demand",
    "previous_inventories",
    "previous_price_pressure",
    "imbalance",
];
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notice {
    pub id: String,
    pub kind: String,
    pub country: String,
    pub ticker: String,
    pub period: String,
    pub nominal: String,
    pub at: String,
    pub indicator: String,
    pub previous: Option<f64>,
    pub expected: f64,
    pub actual: f64,
    pub unit: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FundedDisclosure {pub investment:f64,pub research:f64,pub capacity:f64,pub innovation:f64}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Quarter {
    #[serde(default)]
    pub final_report:bool,
    #[serde(default)]
    pub acquisition_cash_flow:f64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub funded:Option<FundedDisclosure>,
    pub period: String,
    pub at: String,
    pub revenue: f64,
    pub profit: f64,
    pub cash_flow: f64,
    pub eps: f64,
    pub cash: f64,
    pub debt: f64,
    pub equity: Option<f64>,
    pub expected: f64,
    pub repricing: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Flow {
    #[serde(default)]
    pub acquisition_cash_flow:f64,
    #[serde(default)]
    pub sales_minutes:u32,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub funded:Option<FundedDisclosure>,
    pub period: String,
    pub months: u32,
    pub revenue: f64,
    pub profit: f64,
    pub cash_flow: f64,
    pub expected: f64,
    pub repricing: f64,
    pub bank_flows: [f64; 5],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CompanyPublic {
    pub country: String,
    pub fields: Fields,
    pub flow: Flow,
    pub sealed: Option<(Quarter, Fields)>,
    pub latest: Option<Quarter>,
    pub previous: Option<Quarter>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RawPublic {
    pub fields: Fields,
    pub at: String,
    pub signal: Option<(f64, f64)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub start: String,
    pub companies: BTreeMap<String, CompanyPublic>,
    pub raw: BTreeMap<String, RawPublic>,
    pub records: BTreeMap<String, VecDeque<Notice>>,
    pub events: Vec<Notice>,
    pub quarters: Vec<(String, String, Quarter)>,
}
pub fn enabled(w: &GenesisWorld) -> bool {
    w.daily.releases.is_some()
}
fn iso(t: NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M:%S").to_string()
}
pub fn parse(t: &str) -> Result<NaiveDateTime, String> {
    NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S")
        .map_err(|_| "Ungültiger Veröffentlichungstermin.".into())
}
fn month(d: NaiveDate) -> String {
    d.format("%Y-%m").to_string()
}
fn qperiod(d: NaiveDate) -> String {
    format!("{:04}-Q{}", d.year(), (d.month() - 1) / 3 + 1)
}
fn qstart(d: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(d.year(), (d.month() - 1) / 3 * 3 + 1, 1).unwrap()
}
fn next_q(d: NaiveDate) -> NaiveDate {
    let m = (d.month() - 1) / 3 * 3 + 4;
    NaiveDate::from_ymd_opt(d.year() + i32::from(m > 12), if m > 12 { 1 } else { m }, 1).unwrap()
}
pub fn shifted(mut d: NaiveDate) -> NaiveDate {
    while d.weekday().number_from_monday() > 5 {
        d += Duration::days(1);
    }
    d
}
pub fn due(d: NaiveDate, country: &str) -> NaiveDateTime {
    shifted(d).and_hms_opt(13, 0, 0).unwrap()
        - Duration::minutes(crate::world_clock::offset(country) as i64)
}
fn fields(v: Value, keys: &[&str]) -> Fields {
    keys.iter()
        .filter_map(|k| v.get(*k).map(|v| (k.to_string(), v.clone())))
        .collect()
}
fn number(f: &Fields, key: &str) -> f64 {
    f.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}
fn snapshot(w: &GenesisWorld, index: usize) -> Fields {
    let a = &w.finance.market.companies[index];
    let v = &a.asset;
    let mut f: Fields = [
        ("revenue", v.revenue),
        ("previous_revenue", v.previous_revenue),
        ("revenue_growth", v.revenue_growth),
        ("previous_revenue_growth", v.previous_revenue_growth),
        ("free_cash_flow", v.free_cash_flow),
        ("fcf_margin", v.fcf_margin),
        ("previous_fcf_margin", v.previous_fcf_margin),
        ("eps", v.eps),
        ("previous_eps", v.previous_eps),
        ("cash_reserves", v.cash_reserves),
        ("debt", v.debt),
        ("debt_to_market_cap", v.debt_to_market_cap),
        ("dividend_yield", v.dividend_yield),
        ("previous_dividend_yield", v.previous_dividend_yield),
        ("operating_health", v.operating_health),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), json!(v)))
    .collect();
    if let Some(report) = &v.report {
        let report = serde_json::to_value(report).unwrap();
        for k in COMPANY_FIELDS {
            if let Some(v) = report.get(*k) {
                f.insert(k.to_string(), v.clone());
            }
        }
    }

    if let Some(b) = w
        .finance
        .opening
        .countries
        .iter()
        .find(|c| c.country == a.asset.land)
        .and_then(|c| c.values.activity.as_ref())
        .and_then(|a| a.banking.as_ref())
        .and_then(|s| s.banks.iter().find(|b| b.ticker == a.ticker))
    {
        for (k, n) in [
            ("bank_loans", b.loans()),
            ("bank_deposits", b.deposits),
            ("bank_equity", b.equity),
            ("bank_profit", b.profit),
            ("bank_losses", b.losses),
        ] {
            f.insert(k.into(), json!(n));
        }
        f.insert("__bank".into(), serde_json::to_value(b).unwrap());
    }
    f
}
pub fn initialize(w: &mut GenesisWorld) {
    if w.daily.clock.is_none() {
        return;
    }
    let at = crate::world_clock::now(w);
    let mut companies = BTreeMap::new();
    for (i, r) in w.finance.market.companies.iter().enumerate() {
        let f = snapshot(w, i);
        let local = at + Duration::minutes(crate::world_clock::offset(&r.asset.land) as i64);
        companies.insert(
            r.ticker.clone(),
            CompanyPublic {
                country: r.asset.land.clone(),
                flow: Flow {
                    acquisition_cash_flow:0.,
                    sales_minutes:0,
                    funded:None,
                    period: qperiod(local.date()),
                    months: 0,
                    revenue: 0.,
                    profit: 0.,
                    cash_flow: 0.,
                    expected: r.asset.eps * r.asset.aktien_anzahl / 4.,
                    repricing: 0.,
                    bank_flows: [0.; 5],
                },
                fields: f,
                sealed: None,
                latest: None,
                previous: None,
            },
        );
    }
    let raw = w
        .finance
        .opening
        .commodities
        .iter()
        .map(|r| {
            (
                r.ticker.clone(),
                RawPublic {
                    fields: fields(serde_json::to_value(&r.asset).unwrap(), RAW_FIELDS),
                    at: iso(at),
                    signal: None,
                },
            )
        })
        .collect();
    w.daily.releases = Some(State {
        version: 1,
        start: iso(at),
        companies,
        raw,
        records: BTreeMap::new(),
        events: vec![],
        quarters: vec![],
    });
}
#[derive(Default)]
pub struct Reactions {
    companies: BTreeMap<String, (Option<Psychology>, f64, u32, f64)>,
    raw: BTreeMap<String, (Option<Psychology>, f64)>,
}
pub fn private_begin(w: &GenesisWorld) -> Option<Reactions> {
    if !enabled(w) {
        return None;
    }
    Some(Reactions {
        companies: w
            .finance
            .market
            .companies
            .iter()
            .map(|r| {
                (
                    r.ticker.clone(),
                    (
                        r.asset.psychology.clone(),
                        r.asset.fundamental_repricing_remaining,
                        r.asset.fundamental_repricing_days,
                        r.asset.news_momentum,
                    ),
                )
            })
            .collect(),
        raw: w
            .finance
            .opening
            .commodities
            .iter()
            .map(|r| {
                (
                    r.ticker.clone(),
                    (r.asset.psychology.clone(), r.asset.news_momentum),
                )
            })
            .collect(),
    })
}
pub fn private_end(w: &mut GenesisWorld, old: Option<Reactions>) {
    let Some(old) = old else {
        return;
    };
    let indices: Vec<_> = w
        .finance
        .market
        .companies
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            !w.daily
                .releases
                .as_ref()
                .unwrap()
                .companies
                .contains_key(&r.ticker)
        })
        .map(|(i, _)| i)
        .collect();
    for i in indices {
        let r = &w.finance.market.companies[i];
        let at = crate::world_clock::now(w);
        let local = at + Duration::minutes(crate::world_clock::offset(&r.asset.land) as i64);
        let f = snapshot(w, i);
        w.daily.releases.as_mut().unwrap().companies.insert(
            r.ticker.clone(),
            CompanyPublic {
                country: r.asset.land.clone(),
                fields: f,
                flow: Flow {
                    acquisition_cash_flow:0.,
                    sales_minutes:0,
                    funded:None,
                    period: qperiod(local.date()),
                    months: 0,
                    revenue: 0.,
                    profit: 0.,
                    cash_flow: 0.,
                    expected: r.asset.eps * r.asset.aktien_anzahl / 4.,
                    repricing: 0.,
                    bank_flows: [0.; 5],
                },
                sealed: None,
                latest: None,
                previous: None,
            },
        );
    }
    let banks: std::collections::HashMap<_, _> = w
        .finance
        .opening
        .countries
        .iter()
        .filter_map(|c| c.values.activity.as_ref()?.banking.as_ref())
        .flat_map(|s| {
            s.banks.iter().map(|b| {
                (
                    b.ticker.clone(),
                    [
                        b.profit,
                        b.interest_income,
                        b.interest_expense,
                        b.operating_costs,
                        b.losses,
                    ],
                )
            })
        })
        .collect();
    let s = w.daily.releases.as_mut().unwrap();
    for r in &mut w.finance.market.companies {
        let a = &mut r.asset;
        let p = s.companies.get_mut(&r.ticker).unwrap();
        if !old.companies.contains_key(&r.ticker) {
            continue;
        }
        p.flow.months += 1;
        if let Some(r)=a.funded.as_ref().and_then(|s|s.last.as_ref()) {
            let d=p.flow.funded.get_or_insert_with(Default::default);
            d.investment+=r.investment();d.research+=r.research;
        }
        if let Some(v) = banks.get(&r.ticker) {
            p.flow.revenue += v[1];
            p.flow.profit += v[0];
            p.flow.cash_flow += v[1] - v[2] - v[3] - a.funded.as_ref().and_then(|s|s.last.as_ref()).map_or(0.,|r|r.investment());
        } else if a.sales.is_some() {
            // Earned daily flows were accumulated exactly once. Only the new
            // monthly research/investment expense remains to be booked here.
            if let Some(r)=a.funded.as_ref().and_then(|s|s.last.as_ref()) {
                p.flow.profit-=r.research;
                p.flow.cash_flow-=r.research+r.investment();
            }
        } else {
            p.flow.revenue += a.revenue / 12.;
            p.flow.profit += a.eps * a.aktien_anzahl / 12.;
            p.flow.cash_flow += a.free_cash_flow / 12.;
        }
        p.flow.repricing += a.fundamental_repricing_remaining;

        if let Some(v) = banks.get(&r.ticker) {
            for (i, n) in v.iter().enumerate() {
                p.flow.bank_flows[i] += n;
            }
        }
        if let Some((psych, remaining, days, news)) = old.companies.get(&r.ticker) {
            a.news_momentum = *news;
            a.psychology = psych.clone();
            a.fundamental_repricing_remaining = *remaining;
            a.fundamental_repricing_days = *days;
        }
    }
    for r in &mut w.finance.opening.commodities {
        if let Some((psych, news)) = old.raw.get(&r.ticker) {
            let signal = psych.as_ref().map_or(0., |p| p.expectation)
                + r.asset.psychology.as_ref().map_or(0., |p| p.surprise);
            if let Some(p) = s.raw.get_mut(&r.ticker) {
                p.signal = Some((signal, r.asset.news_momentum));
            }
            r.asset.psychology = psych.clone();
            r.asset.news_momentum = *news;
        }
    }
    let active: std::collections::HashSet<_> = w
        .finance
        .market
        .companies
        .iter()
        .map(|r| r.ticker.as_str())
        .collect();
    s.companies.retain(|id, _| active.contains(id.as_str()));
}
fn seen(s: &State, base: &str, period: &str) -> bool {
    s.records
        .get(base)
        .is_some_and(|r| r.iter().any(|n| n.period == period))
}
fn previous(s: &State, base: &str) -> Option<f64> {
    s.records.get(base).and_then(|r| r.back()).map(|n| n.actual)
}
pub(crate) fn notice(w: &mut GenesisWorld, n: Notice) {
    let base = format!("{}:{}:{}", n.kind, n.country, n.indicator);
    let s = w.daily.releases.as_mut().unwrap();
    let h = s.records.entry(base).or_default();
    h.push_back(n.clone());
    while h.len() > 2 {
        h.pop_front();
    }
    s.events.push(n);
}
pub(crate) fn message(w: &mut GenesisWorld, at: NaiveDateTime, text: String, kind: &str) {
    let news = &mut w.finance.opening.status.news;
    news.insert(
        0,
        json!([format!("{} UTC", at.format("%Y-%m-%d %H:%M")), text, kind]),
    );
    news.truncate(50);
}
fn nominal_end(d: NaiveDate) -> NaiveDate {
    let next = if d.month() == 12 {
        NaiveDate::from_ymd_opt(d.year() + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(d.year(), d.month() + 1, 1).unwrap()
    };
    next - Duration::days(1)
}
fn candidates(w: &GenesisWorld, at: NaiveDateTime) -> Vec<NaiveDateTime> {
    let mut v = vec![];
    for c in &w.finance.opening.countries {
        let local = at + Duration::minutes(crate::world_clock::offset(&c.country) as i64);
        let d = local.date();
        for m in [d.with_day(1).unwrap() - Duration::days(1), d] {
            v.push(due(m.with_day(15).unwrap(), &c.country));
            v.push(due(nominal_end(m), &c.country));
        }
        let start = qstart(d);
        v.push(due(start, &c.country));
        v.push(due(next_q(d), &c.country));
        v.push(
            start.and_hms_opt(0, 0, 0).unwrap()
                - Duration::minutes(crate::world_clock::offset(&c.country) as i64),
        );
        v.push(
            next_q(d).and_hms_opt(0, 0, 0).unwrap()
                - Duration::minutes(crate::world_clock::offset(&c.country) as i64),
        );
    }
    v.push(due(at.date().with_day(15).unwrap(), "GD"));
    v
}
pub fn cuts(w: &GenesisWorld, start: NaiveDateTime, end: NaiveDateTime) -> Vec<NaiveDateTime> {
    let mut v: Vec<_> = candidates(w, start)
        .into_iter()
        .filter(|t| *t > start && *t < end)
        .collect();
    v.push(start);
    v.push(end);
    v.sort();
    v.dedup();
    v
}
pub fn process(w: &mut GenesisWorld, at: NaiveDateTime) {
    if !enabled(w) {
        return;
    }
    let events_before = w.daily.releases.as_ref().unwrap().events.len();
    let start = parse(&w.daily.releases.as_ref().unwrap().start).unwrap();
    // Keep only the recent public window; full published facts live in Parquet.
    let floor = iso(at - Duration::days(40));
    w.daily.releases.as_mut().unwrap().records.retain(|_, r| {
        r.retain(|n| n.at >= floor);
        !r.is_empty()
    });
    for index in 0..w.finance.opening.countries.len() {
        let country = w.finance.opening.countries[index].country.clone();
        let local = at + Duration::minutes(crate::world_clock::offset(&country) as i64);
        let d = local.date();
        let period = month(d);
        let nominal = d.with_day(15).unwrap();
        let when = due(nominal, &country);
        let activity=crate::aggregate_activity::state(&w.finance.opening.countries[index].values).is_some();
        let activity_period=if activity{crate::prices::previous_period(d)}else{period.clone()};
        let activity_due=crate::aggregate_activity::state(&w.finance.opening.countries[index].values)
            .is_none_or(|s|s.last_release.as_ref()!=Some(&activity_period));
        let base = format!("macro:{country}:BIP-Wachstum");
        if when >= start && when <= at && activity_due && !seen(w.daily.releases.as_ref().unwrap(), &base, &activity_period)
        {
            let m = &w.finance.opening.countries[index].values;
            let expected_serial=crate::aggregate_activity::period_serial(m,&activity_period);
            let expected = [
                expected_serial.map_or(m.expected_growth,|n|crate::stable_markets::growth_forecast(m,n)),
                m.expected_inflation,
                m.expected_unemployment,
            ];
            let old = [m.bip_prozent, m.inflation, m.arbeitslosigkeit];
            crate::macro_daily::monthly_country_at(w, at.date(), index,when);
            crate::sovereign::apply(w,index,when);
            let organic=crate::prices::enabled(w);
            let measurement=crate::prices::publish(w,index,d,when);
            crate::property::publish(w,index,&crate::prices::previous_period(d),&iso(when));
            let activity_known=crate::aggregate_activity::state(&w.finance.opening.countries[index].values)
                .and_then(|s|s.published.as_ref()).is_some_and(|p|p.measurement.period==activity_period);
            if organic && (!activity || activity_known || measurement.is_some()){crate::macro_daily::measured_macro_finish(w,index,measurement.is_some());}
            let m = &w.finance.opening.countries[index].values;
            let actual = [m.bip_prozent, m.inflation, m.arbeitslosigkeit];
            let activity_measurement=crate::aggregate_activity::state(m).and_then(|s|s.published.as_ref())
                .filter(|p|p.measurement.period==activity_period).map(|p|p.measurement.clone());
            for (i, indicator) in ["BIP-Wachstum", "Inflation", "Arbeitslosigkeit"]
                .iter()
                .enumerate()
            {
                if organic&&i==1&&measurement.is_none(){continue;}
                if activity&&i!=1&&activity_measurement.is_none(){continue;}
                let b = format!("macro:{country}:{indicator}");
                let report_period=if organic&&i==1{measurement.as_ref().unwrap().measurement.period.clone()}else if activity&&i!=1{activity_period.clone()}else{period.clone()};
                let same_basis=i!=0 || expected_serial.is_none_or(|n|n>2 && n!=13);
                let prev = if !same_basis{None}else if organic&&i==1{measurement.as_ref().unwrap().previous}else{previous(w.daily.releases.as_ref().unwrap(), &b).or(Some(old[i]))};
                notice(
                    w,
                    Notice {
                        id: format!("macro:{country}:{report_period}:{indicator}"),
                        kind: "macro".into(),
                        country: country.clone(),
                        ticker: String::new(),
                        period: report_period,
                        nominal: nominal.to_string(),
                        at: iso(when),
                        indicator: indicator.to_string(),
                        previous: prev,
                        expected: expected[i],
                        actual: actual[i],
                        unit: "%".into(),
                    },
                );
            }
            if !activity || activity_measurement.is_some() {message(
                w,
                when,
                format!("MAKROBERICHT · {country} · {period}: BIP {} · {} · Arbeitslosigkeit {:.2}%",if activity_measurement.as_ref().is_some_and(|m|m.serial<2){"erste Messung, noch kein Wachstumsvergleich".into()}else{format!("{:+.2}%",actual[0]*100.)},
                    if organic{measurement.as_ref().map_or("Inflation: noch kein abgeschlossener Preismonat".into(),|p|format!("Inflation {}: {:.2}% ({})",p.measurement.period,p.measurement.annual*100.,p.measurement.basis))}else{format!("Inflation {:.2}%",actual[1]*100.)},actual[2]*100.)+&if activity{format!(" · {}",crate::aggregate_activity::basis(&w.finance.opening.countries[index].values))}else{String::new()},
                "ZENTRALBANK",
            );}
        }
        for pd in [d.with_day(1).unwrap() - Duration::days(1), d] {
            let p = month(pd);
            let nom = nominal_end(pd);
            let when = due(nom, &country);
            let b = format!("policy:{country}:Leitzins");
            if when >= start && when <= at && !seen(w.daily.releases.as_ref().unwrap(), &b, &p) {
                let m = &w.finance.opening.countries[index].values;
                let old = m.zins;
                let expected = m.expected_rate;
                crate::macro_daily::policy_country(w, at.date(), index);
                let actual = w.finance.opening.countries[index].values.zins;
                notice(
                    w,
                    Notice {
                        id: format!("policy:{country}:{p}:Leitzins"),
                        kind: "policy".into(),
                        country: country.clone(),
                        ticker: String::new(),
                        period: p.clone(),
                        nominal: nom.to_string(),
                        at: iso(when),
                        indicator: "Leitzins".into(),
                        previous: Some(old),
                        expected,
                        actual,
                        unit: "%".into(),
                    },
                );
                message(
                    w,
                    when,
                    format!(
                        "ZENTRALBANK · {country} · {p}: Leitzins {:.2}% (vorher {:.2}%)",
                        actual * 100.,
                        old * 100.
                    ),
                    "ZENTRALBANK",
                );
            }
        }
    }
    // Quarter closing precedes publication, in each issuer's local calendar.
    let mut seal = vec![];
    for (i, r) in w.finance.market.companies.iter().enumerate() {
        if let Some(p) = w.daily.releases.as_ref().unwrap().companies.get(&r.ticker) {
            let local = at + Duration::minutes(crate::world_clock::offset(&p.country) as i64);
            if p.flow.period != qperiod(local.date()) {
                seal.push(i);
            }
        }
    }
    for i in seal {
        let r = &w.finance.market.companies[i];
        let mut f = snapshot(w, i);
        let local = at + Duration::minutes(crate::world_clock::offset(&r.asset.land) as i64);
        let p = w
            .daily
            .releases
            .as_mut()
            .unwrap()
            .companies
            .get_mut(&r.ticker)
            .unwrap();
        let flow = &p.flow;
        if flow.months > 0 || flow.sales_minutes>0 {
            if let Some(bank) = f.get_mut("__bank").and_then(Value::as_object_mut) {
                for (i, key) in [
                    "profit",
                    "interest_income",
                    "interest_expense",
                    "operating_costs",
                    "losses",
                ]
                .iter()
                .enumerate()
                {
                    bank.insert(key.to_string(), json!(flow.bank_flows[i]));
                }
                f.insert("bank_profit".into(), json!(flow.bank_flows[0]));
                f.insert("bank_losses".into(), json!(flow.bank_flows[4]));
                if let Some(report) = f.get_mut("bank_report").and_then(Value::as_object_mut) {
                    report.insert("net_income".into(), json!(flow.bank_flows[0] * 4.));
                }
            }
            let q = Quarter {
                final_report:false,acquisition_cash_flow:flow.acquisition_cash_flow,
                funded:flow.funded.clone().map(|mut d|{d.capacity=r.asset.production.production_capacity;d.innovation=r.asset.funded.as_ref().unwrap().innovation;d}),
                period: flow.period.clone(),
                at: iso(due(qstart(local.date()), &r.asset.land)),
                revenue: flow.revenue,
                profit: flow.profit,
                cash_flow: flow.cash_flow,
                eps: flow.profit / r.asset.aktien_anzahl.max(1.),
                cash: r.asset.cash_reserves,
                debt: r.asset.debt,
                equity: f.get("bank_equity").and_then(Value::as_f64),
                expected: flow.expected,
                repricing: (flow.repricing / flow.months.max(1) as f64).clamp(-0.12,0.12),
            };
            p.sealed = Some((q, f));
        }
        p.flow = Flow {
            acquisition_cash_flow:0.,
            sales_minutes:0,
            funded:None,
            period: qperiod(local.date()),
            months: 0,
            revenue: 0.,
            profit: 0.,
            cash_flow: 0.,
            expected: number(&p.fields, "eps") * r.asset.aktien_anzahl / 4.,
            repricing: 0.,
            bank_flows: [0.; 5],
        };
    }
    let ready: Vec<_> = w
        .daily
        .releases
        .as_ref()
        .unwrap()
        .companies
        .iter()
        .filter(|(_, p)| p.sealed.as_ref().is_some_and(|(q, _)| q.at <= iso(at)))
        .map(|(k, _)| k.clone())
        .collect();
    let positions: std::collections::HashMap<_, _> = w
        .finance
        .market
        .companies
        .iter()
        .enumerate()
        .map(|(i, r)| (r.ticker.clone(), i))
        .collect();
    let mut announcements = BTreeMap::<String, usize>::new();
    for id in ready {
        let Some(&i) = positions.get(&id) else {
            continue;
        };
        let p = w
            .daily
            .releases
            .as_mut()
            .unwrap()
            .companies
            .get_mut(&id)
            .unwrap();
        let (q, mut f) = p.sealed.take().unwrap();
        f.insert("revenue".into(), json!(q.revenue * 4.));
        f.insert("free_cash_flow".into(), json!(q.cash_flow * 4.));
        f.insert("eps".into(), json!(q.eps * 4.));
        if let Some(d)=&q.funded {
            f.insert("quarter_investment".into(),json!(d.investment));
            f.insert("quarter_research".into(),json!(d.research));
            f.insert("quarter_capacity".into(),json!(d.capacity));
            f.insert("quarter_innovation".into(),json!(d.innovation));
        }
        f.insert("fcf_margin".into(), json!(q.cash_flow / q.revenue.max(1.)));
        let prev = p.latest.as_ref().map(|p| p.profit);
        p.previous = p.latest.take();
        p.fields = f;
        p.latest = Some(q.clone());
        p.flow.expected = q.profit;
        let country = p.country.clone();
        let a = &mut w.finance.market.companies[i].asset;
        let denom = q.expected.abs().max(q.revenue.abs() * 0.01).max(1.);
        let psych = a.psychology.get_or_insert_with(Default::default);
        psych.expectation = q.expected / denom;
        crate::company_daily::expectations(psych, q.profit / denom);
        psych.surprise=crate::stable_markets::surprise(psych.surprise);
        a.fundamental_repricing_remaining = q.repricing.clamp(-0.12,0.12);
        a.fundamental_repricing_days = 22;
        notice(
            w,
            Notice {
                id: format!("quarter:{id}:{}", q.period),
                kind: "quarter".into(),
                country: country.clone(),
                ticker: id.clone(),
                period: q.period.clone(),
                nominal: qstart(
                    (parse(&q.at).unwrap()
                        + Duration::minutes(crate::world_clock::offset(&country) as i64))
                    .date(),
                )
                .to_string(),
                at: q.at.clone(),
                indicator: format!("{id} · Quartalsgewinn"),
                previous: prev,
                expected: q.expected,
                actual: q.profit,
                unit: crate::finance_view::currency_code(&country),
            },
        );
        w.daily
            .releases
            .as_mut()
            .unwrap()
            .quarters
            .push((id, country.clone(), q));
        *announcements.entry(country).or_default() += 1;
    }
    for (country, count) in announcements {
        message(
            w,
            at,
            format!(
                "QUARTALSZAHLEN · {country}: {count} Unternehmen veröffentlichten ihre Quartalsberichte."
            ),
            "WEISS",
        );
    }
    let nom = at.date().with_day(15).unwrap();
    let when = due(nom, "GD");
    let period = month(nom);
    let base = "commodity:Global:Welt-Rohstoffbericht";
    if when >= start && when <= at && !seen(w.daily.releases.as_ref().unwrap(), base, &period) {
        crate::resources::publish(w,when);
        let mut sum = [0.; 3];
        let mut prev = [0.; 3];
        let mut updated = vec![];
        for r in &mut w.finance.opening.commodities {
            let p = w
                .daily
                .releases
                .as_ref()
                .unwrap()
                .raw
                .get(&r.ticker)
                .unwrap();
            let q = r.asset.quantities.as_ref().unwrap();
            sum[0] += q.production.unwrap_or(0.);
            sum[1] += q.demand;
            sum[2] += q.inventories;
            prev[0] += number(&p.fields, "production");
            prev[1] += number(&p.fields, "demand");
            prev[2] += number(&p.fields, "inventories");
            if let Some((actual, news)) = p.signal {
                crate::company_daily::expectations(
                    r.asset.psychology.get_or_insert_with(Default::default),
                    actual,
                );
                r.asset.news_momentum = news;
            }
            updated.push((
                r.ticker.clone(),
                fields(serde_json::to_value(&r.asset).unwrap(), RAW_FIELDS),
            ));
        }
        for (id, f) in updated {
            let p = w.daily.releases.as_mut().unwrap().raw.get_mut(&id).unwrap();
            p.fields = f;
            p.at = iso(when);
            p.signal = None;
        }
        for (i, indicator) in ["Welt-Rohstoffbericht", "Rohstoffnachfrage", "Rohstofflager"]
            .iter()
            .enumerate()
        {
            notice(
                w,
                Notice {
                    id: format!("commodity:{period}:{indicator}"),
                    kind: "commodity".into(),
                    country: "Global".into(),
                    ticker: String::new(),
                    period: period.clone(),
                    nominal: nom.to_string(),
                    at: iso(when),
                    indicator: indicator.to_string(),
                    previous: Some(prev[i]),
                    expected: prev[i],
                    actual: sum[i],
                    unit: "Modellmenge".into(),
                },
            );
        }
        message(
            w,
            when,
            format!(
                "ROHSTOFFBERICHT · {period}: Förderung {:.2} · Nachfrage {:.2} · Lager {:.2}",
                sum[0], sum[1], sum[2]
            ),
            "WEISS",
        );
    }
    if w.daily.releases.as_ref().unwrap().events[events_before..]
        .iter()
        .any(|n| matches!(n.kind.as_str(), "macro" | "policy"))
    {
        crate::macro_daily::public_headlines(w);
    }
}
pub fn overlay(w: &GenesisWorld, kind: &str, id: &str, v: &mut Value) {
    let Some(s) = &w.daily.releases else { return };
    let f = if kind == "Stock" {
        s.companies.get(id).map(|p| &p.fields)
    } else if kind == "Commodity" {
        s.raw.get(id).map(|p| &p.fields)
    } else {
        None
    };
    if let (Some(f), Some(o)) = (f, v.as_object_mut()) {
        for (k, v) in f {
            if !k.starts_with("__") {
                o.insert(k.clone(), v.clone());
            }
        }
        if kind == "Stock" {
            let p = &s.companies[id];
            o.insert("quarterly_report".into(), json!(p.latest));
            if let Some(q) = &p.latest {
                for (k, v) in [
                    ("quarter_revenue", q.revenue),
                    ("quarter_profit", q.profit),
                    ("quarter_cash_flow", q.cash_flow),
                    ("quarter_eps", q.eps),
                ] {
                    o.insert(k.into(), json!(v));
                }
            }
            o.insert(
                "report_status".into(),
                json!(if p.latest.is_some() {
                    "Veröffentlicht"
                } else {
                    "Eröffnungsstand · noch kein Quartalsbericht"
                }),
            );
        }
    }
}
fn item(n: &Notice, actual: bool) -> EconomicCalendarItem {
    let at = parse(&n.at).unwrap();
    let local = at + Duration::minutes(crate::world_clock::offset(&n.country) as i64);
    EconomicCalendarItem {
        basis:String::new(),price_index:None,monthly_change:None,
        date: crate::daily::date_label(local.date()),
        time: format!(
            "13:00 {} · {} UTC",
            if n.country == "Global" {
                "UTC"
            } else {
                "Ortszeit"
            },
            at.format("%d.%m. %H:%M")
        ),
        country: n.country.clone(),
        indicator: n.indicator.clone(),
        period: n.period.clone(),
        actual: actual.then_some(n.actual),
        previous: n.previous,
        expected: n.expected,
        unit: n.unit.clone(),
        history_key: n.id.clone(),
        history: vec![],
        surprise: actual.then_some(n.actual - n.expected),
    }
}
pub fn calendar(w: &GenesisWorld) -> Vec<EconomicCalendarItem> {
    let Some(s) = &w.daily.releases else {
        return vec![];
    };
    let at = crate::world_clock::now(w);
    let mut rows: Vec<_> = s
        .records
        .values()
        .flat_map(|r| r.iter())
        .filter(|n| parse(&n.at).is_ok_and(|t| t >= at - Duration::days(35)))
        .map(|n| item(n, true))
        .collect();
    for c in &w.finance.opening.countries {
        let local = at + Duration::minutes(crate::world_clock::offset(&c.country) as i64);
        let d = local.date();
        let period = month(d);
        let m = &c.values;
        for (kind, indicator, nom, expected, prev) in [
            (
                "macro",
                "BIP-Wachstum",
                d.with_day(15).unwrap(),
                m.expected_growth,
                m.bip_prozent,
            ),
            (
                "macro",
                "Inflation",
                d.with_day(15).unwrap(),
                m.expected_inflation,
                m.inflation,
            ),
            (
                "macro",
                "Arbeitslosigkeit",
                d.with_day(15).unwrap(),
                m.expected_unemployment,
                m.arbeitslosigkeit,
            ),
            (
                "policy",
                "Leitzins",
                nominal_end(d),
                m.expected_rate,
                m.zins,
            ),
        ] {
            let organic_inflation=indicator=="Inflation"&&crate::prices::enabled(w);
            let activity_macro=kind=="macro" && indicator!="Inflation" && crate::aggregate_activity::state(m).is_some();
            let report_period=if organic_inflation||activity_macro{crate::prices::previous_period(d)}else{period.clone()};
            if activity_macro && report_period.as_str()<&crate::aggregate_activity::state(m).unwrap().start[..7]{continue;}
            if organic_inflation&&report_period.as_str()<&w.daily.prices.as_ref().unwrap().start[..7]{continue;}
            let base = format!("{kind}:{}:{indicator}", c.country);
            if !seen(s, &base, &report_period) {
                let when = due(nom, &c.country);
                if when >= parse(&s.start).unwrap() {
                    rows.push(item(
                        &Notice {
                            id: format!("{kind}:{}:{report_period}:{indicator}", c.country),
                            kind: kind.into(),
                            country: c.country.clone(),
                            ticker: String::new(),
                            period: report_period,
                            nominal: nom.to_string(),
                            at: iso(when),
                            indicator: indicator.into(),
                            previous: if organic_inflation{w.daily.prices.as_ref().unwrap().countries.iter().find(|p|p.country==c.country).and_then(|p|p.published.as_ref()).map(|p|p.measurement.annual)}else{Some(prev)},
                            expected,
                            actual: 0.,
                            unit: "%".into(),
                        },
                        false,
                    ));
                }
            }
        }
    }
    let existing: std::collections::HashSet<_> =
        rows.iter().map(|r| r.history_key.clone()).collect();
    for (id, p) in &s.companies {
        let (period, when, expected) = if let Some((q, _)) = &p.sealed {
            (q.period.clone(), parse(&q.at).unwrap(), q.expected)
        } else {
            let local = at + Duration::minutes(crate::world_clock::offset(&p.country) as i64);
            (
                p.flow.period.clone(),
                due(next_q(local.date()), &p.country),
                p.flow.expected,
            )
        };
        let event = format!("quarter:{id}:{period}");
        if !existing.contains(&event) {
            rows.push(item(
                &Notice {
                    id: event,
                    kind: "quarter".into(),
                    country: p.country.clone(),
                    ticker: id.clone(),
                    period,
                    nominal: String::new(),
                    at: iso(when),
                    indicator: format!("{id} · Quartalsgewinn"),
                    previous: p.latest.as_ref().map(|q| q.profit),
                    expected,
                    actual: 0.,
                    unit: crate::finance_view::currency_code(&p.country),
                },
                false,
            ));
        }
    }
    let period = month(at.date());
    if !seen(s, "commodity:Global:Welt-Rohstoffbericht", &period) {
        let nominal = at.date().with_day(15).unwrap();
        let prev = s
            .raw
            .values()
            .map(|p| number(&p.fields, "production"))
            .sum();
        rows.push(item(
            &Notice {
                id: format!("commodity:{period}:Welt-Rohstoffbericht"),
                kind: "commodity".into(),
                country: "Global".into(),
                ticker: String::new(),
                period,
                nominal: nominal.to_string(),
                at: iso(due(nominal, "GD")),
                indicator: "Welt-Rohstoffbericht".into(),
                previous: Some(prev),
                expected: prev,
                actual: 0.,
                unit: "Modellmenge".into(),
            },
            false,
        ));
    }
    rows.extend(crate::mergers::calendar(w));
    for row in &mut rows {
        if row.indicator=="BIP-Wachstum" {
            if let Some(c)=w.finance.opening.countries.iter().find(|c|c.country==row.country) {
                if let Some(n)=crate::aggregate_activity::period_serial(&c.values,&row.period) {
                    row.basis=crate::aggregate_activity::comparison_basis(n).into();
                    if n<2 {row.actual=None;row.previous=None;row.surprise=None;}
                    if n==2||n==13{row.previous=None;}
                    if row.actual.is_none(){row.expected=crate::stable_markets::growth_forecast(&c.values,n);}
                }
            }
        }
    }
    rows.sort_by(|a, b| {
        crate::history::parse_date(&a.date)
            .ok()
            .cmp(&crate::history::parse_date(&b.date).ok())
            .then(a.time.cmp(&b.time))
            .then(a.history_key.cmp(&b.history_key))
    });
    for row in &mut rows{crate::prices::annotate(w,row);}
    rows
}
pub fn validate(w: &GenesisWorld) -> Result<(), String> {
    let required = w.config.country_catalog_version == 1
        && matches!(w.config.economic_model_version.as_str(), "organic-prices-v1" | "regional-trade-v1" | "funded-companies-v1" | "aggregate-sales-v1" | "demand-led-v1" | "balanced-production-v1" | "matched-trade-v1" | "aggregate-property-v1" | "cash-mergers-v1" | "resource-reserves-v1" | "aggregate-energy-v1" | "financial-distress-v1" | "sovereign-restructuring-v1" | "bank-resolution-v1" | "aggregate-fiscal-policy-v1" | "coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1");
    let Some(s) = &w.daily.releases else {
        return if required {
            Err("Fehlendes Veröffentlichungsmodell.".into())
        } else {
            Ok(())
        };
    };
    let invalid = || "Ungültiges Veröffentlichungsmodell.".to_string();
    let now = crate::world_clock::now(w);
    let start = parse(&s.start)?;
    if w.daily.clock.is_none()
        || s.version != 1
        || start > now
        || s.companies.len() != w.finance.market.companies.len()
        || s.events.len() > 100_000
        || s.quarters.len() > 100_000
        || s.raw.len() != w.finance.opening.commodities.len()
    {
        return Err(invalid());
    }
    let quarter = |q: &Quarter| -> Result<(), String> {
        let d = parse(&q.at)?;
        let local = d.date();
        if let Some(v)=&q.funded {if ![v.investment,v.research,v.capacity,v.innovation].iter().all(|x|x.is_finite()&&*x>=0.)||v.innovation>1.{return Err(invalid());}}
        if ![
            q.revenue,
            q.profit,
            q.cash_flow,
            q.eps,
            q.cash,
            q.debt,
            q.acquisition_cash_flow,
            q.expected,
            q.repricing,
            q.equity.unwrap_or(0.),
        ]
        .iter()
        .all(|x| x.is_finite())
            || q.revenue < 0.
            || q.cash < 0.
            || q.debt < 0.
            || q.period.len() != 7
            || !q.period.contains("-Q")
            || local < start.date()
        {
            return Err(invalid());
        }
        Ok(())
    };
    let check_notice = |n: &Notice| -> Result<(), String> {
        let at = parse(&n.at)?;
        let nominal = NaiveDate::parse_from_str(&n.nominal, "%Y-%m-%d").map_err(|_| invalid())?;
        if at < start
            || at > now
            || at
                != due(
                    nominal,
                    if n.kind == "commodity" {
                        "GD"
                    } else {
                        &n.country
                    },
                )
            || ![
                n.actual,
                n.expected,
                n.previous.unwrap_or(0.),
                n.actual - n.expected,
            ]
            .iter()
            .all(|x| x.is_finite())
            || !matches!(
                n.kind.as_str(),
                "macro" | "policy" | "quarter" | "commodity" | "sovereign"
            )
        {
            return Err(invalid());
        }
        Ok(())
    };
    for (base, rows) in &s.records {
        if rows.len() > 2 || rows.is_empty() {
            return Err(invalid());
        }
        let mut prior = None;
        for n in rows {
            check_notice(n)?;
            if *base != format!("{}:{}:{}", n.kind, n.country, n.indicator)
                || prior.is_some_and(|p| p >= n.at.as_str())
            {
                return Err(invalid());
            }
            prior = Some(n.at.as_str());
        }
    }
    for n in &s.events {
        check_notice(n)?;
    }
    for r in &w.finance.market.companies {
        let p = s.companies.get(&r.ticker).ok_or_else(invalid)?;
        if let Some(v)=&p.flow.funded {
            if ![v.investment,v.research,v.capacity,v.innovation].iter().all(|x|x.is_finite()&&*x>=0.)||v.innovation>1.{return Err(invalid());}
        }
        if p.country != r.asset.land
            || p.flow.months > 3 || p.flow.sales_minutes>93*1440
            || ![
                p.flow.revenue,
                p.flow.profit,
                p.flow.cash_flow,
                p.flow.acquisition_cash_flow,
                p.flow.expected,
                p.flow.repricing,
            ]
            .iter()
            .chain(p.flow.bank_flows.iter())
            .all(|x| x.is_finite())
            || p.flow.period.len() != 7
            || COMPANY_FIELDS
                .iter()
                .filter(|k| matches!(**k, "revenue" | "eps" | "cash_reserves" | "debt"))
                .any(|k| p.fields.get(*k).and_then(Value::as_f64).is_none())
        {
            return Err(invalid());
        }
        for q in [&p.latest, &p.previous].into_iter().flatten() {
            quarter(q)?;
            if parse(&q.at)? > now {
                return Err(invalid());
            }
        }
        if let Some((q, _)) = &p.sealed {
            quarter(q)?;
            if parse(&q.at)? <= now {
                return Err(invalid());
            }
        }
    }
    for r in &w.finance.opening.commodities {
        let p = s.raw.get(&r.ticker).ok_or_else(invalid)?;
        if parse(&p.at)? > now
            || p.fields.get("demand").and_then(Value::as_f64).is_none()
            || p.signal
                .is_some_and(|(a, b)| !a.is_finite() || !b.is_finite())
        {
            return Err(invalid());
        }
    }
    for (_, _, q) in &s.quarters {
        quarter(q)?;
        if parse(&q.at)? > now {
            return Err(invalid());
        }
    }
    Ok(())
}

pub fn banking_view(w: &GenesisWorld, s: &crate::banking::Sector) -> Value {
    let Some(public) = &w.daily.releases else {
        return crate::banking::view(s);
    };
    let mut sector = s.clone();
    sector.unassigned = [0.; 3];
    sector.banks = sector
        .banks
        .iter()
        .filter_map(|b| {
            public
                .companies
                .get(&b.ticker)
                .and_then(|p| p.fields.get("__bank"))
                .and_then(|v| serde_json::from_value(v.clone()).ok())
        })
        .collect();
    sector.last_report = sector
        .banks
        .first()
        .and_then(|b| public.companies.get(&b.ticker))
        .and_then(|p| p.latest.as_ref())
        .map(|q| q.at[..10].to_string());
    sector.month_fraction = if sector.last_report.is_some() { 3. } else { 0. };
    let mut view=crate::banking::view(&sector);
    if let Some(rows)=view.get_mut("banks").and_then(Value::as_array_mut){for row in rows {
        let state=row.get("ticker").and_then(Value::as_str).and_then(|id|w.finance.market.companies.iter().find(|r|r.ticker==id)).map_or(Value::Null,|r|crate::financial_distress::view(&r.asset));
        row.as_object_mut().unwrap().insert("financial_distress".into(),state);
    }}
    view
}
pub fn raw_value(w: &GenesisWorld, id: &str, key: &str, fallback: f64) -> f64 {
    w.daily
        .releases
        .as_ref()
        .and_then(|s| s.raw.get(id))
        .and_then(|p| p.fields.get(key))
        .and_then(Value::as_f64)
        .unwrap_or(fallback)
}

pub fn detail(w: &GenesisWorld, key: &str) -> Result<EconomicCalendarItem, String> {
    let mut row = calendar(w)
        .into_iter()
        .find(|r| r.history_key == key)
        .ok_or("Dieser Kalendertermin ist nicht mehr vorhanden.")?;
    if let Some(s) = &w.daily.releases {
        for records in s.records.values() {
            if records.iter().any(|n| n.id == key)
                || records
                    .back()
                    .is_some_and(|n| n.country == row.country && n.indicator == row.indicator)
            {
                row.history = records.iter().map(|n| n.actual).collect();
                break;
            }
        }
    }
    Ok(row)
}
