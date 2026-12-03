//! W07 statistical bank books. No customer contracts, payments or new money.
use crate::{finance_opening::FinanceOpening, households, ratings};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
pub const VERSION: u32 = 1;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bank {
    #[serde(default)]
    pub insolvent_months:u8,
    #[serde(default)]
    pub resolution_checked:Option<String>,
    pub ticker: String,
    pub corporate_loans: f64,
    pub household_loans: f64,
    pub deposits: f64,
    pub equity: f64,
    pub profit: f64,
    pub interest_income: f64,
    pub interest_expense: f64,
    pub operating_costs: f64,
    pub losses: f64,
    pub corporate_rate: f64,
    pub household_rate: f64,
    pub deposit_rate: f64,
}
impl Bank {
    pub fn loans(&self) -> f64 {
        self.corporate_loans + self.household_loans
    }
    pub fn capital_ratio(&self) -> Option<f64> {
        (self.loans() > 0.).then(|| self.equity / self.loans())
    }
    pub fn health(&self) -> f64 {
        health(self.equity, self.loans())
    }
    pub(crate) fn empty(ticker: String) -> Self {
        Self {
            insolvent_months:0,resolution_checked:None,
            ticker,
            corporate_loans: 0.,
            household_loans: 0.,
            deposits: 0.,
            equity: 0.,
            profit: 0.,
            interest_income: 0.,
            interest_expense: 0.,
            operating_costs: 0.,
            losses: 0.,
            corporate_rate: 0.,
            household_rate: 0.,
            deposit_rate: 0.,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sector {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub resolution:Option<crate::bank_resolution::Runoff>,
    pub model_version: u32,
    pub opened_at: String,
    pub last_report: Option<String>,
    pub month_fraction: f64,
    pub anchor_credit: f64,
    pub anchor_loans: f64,
    pub climate: f64,
    pub household_access: f64,
    pub corporate_access: f64,
    pub build_up: bool,
    pub unassigned: [f64; 3],
    pub banks: Vec<Bank>,
}
impl Sector {
    pub fn loans(&self) -> f64 {
        self.banks.iter().map(Bank::loans).sum::<f64>() + self.unassigned[0] + self.unassigned[1]+self.resolution.as_ref().map_or(0.,|r|r.loans())
    }
    pub fn equity(&self) -> f64 {
        self.banks.iter().map(|b| b.equity).sum::<f64>() + self.unassigned[2]
    }
}
pub fn corporate_access(p: f64) -> f64 {
    (1. - p.sqrt()).clamp(0., 1.)
}
pub fn household_access(income: f64, need: f64) -> f64 {
    if income <= 0. || need <= 0. {
        0.
    } else {
        ((income / need - 0.75) / 1.50).clamp(0., 1.)
    }
}
pub fn monthly_pd(p: f64, months: f64) -> f64 {
    1. - (1. - p.clamp(0., 1.)).powf(months / 12.)
}
pub fn health(equity: f64, loans: f64) -> f64 {
    if loans > 0. {
        (equity / loans / 0.10).clamp(0., 1.)
    } else if equity > 0. {
        1.
    } else {
        0.
    }
}
pub fn demand(growth: f64, rate: f64) -> f64 {
    (1. + 5. * growth - 2. * rate).clamp(0.50, 1.25)
}
pub fn funding_rate(m: &crate::opening::CountryMacro, rating: &str) -> f64 {
    let climate = m
        .activity
        .as_ref()
        .and_then(|a| a.banking.as_ref())
        .map_or(1., |s| s.climate);
    (m.zins + ratings::rating_spread(Some(rating)) + 0.010 + 0.020 * (1. - climate)).max(0.)
}
pub(crate) fn climate(s: &Sector) -> f64 {
    if s.banks.is_empty() {
        return 0.;
    }
    let live=s.banks.iter().map(Bank::loans).sum::<f64>();
    let runoff=s.resolution.as_ref().map_or(0.,|r|r.loans());
    if live==0. && runoff>0. {let seed=s.banks.iter().map(|b|b.equity.max(0.)/0.10).sum::<f64>();return seed/(seed+runoff);}
    let total=live+runoff;
    if total > 0. {
        s.banks.iter().map(|b| b.loans() * b.health()).sum::<f64>() / total
    } else {
        s.banks.iter().map(Bank::health).sum::<f64>() / s.banks.len() as f64
    }
}
#[derive(Default)]
struct Input {
    banks: Vec<(String, f64)>,
    cash: f64,
    debt: f64,
    target: f64,
    pd: f64,
    spread: f64,
    access: f64,
    hh_target: f64,
    hh_access: f64,
    hh_pd: f64,
    hh_lgd: f64,
    deposits: f64,
    policy: f64,
    efficiency:HashMap<String,f64>,
}
fn inputs(f: &FinanceOpening, months: f64) -> Vec<Input> {
    let mut values: Vec<Input> = f
        .opening
        .countries
        .iter()
        .map(|c| {
            let m = &c.values;
            let h = m.activity.as_ref().unwrap().households.as_ref().unwrap();
            let b = households::budget(m);
            let a = household_access(
                b.income,
                m.bevoelkerung * 600. * h.currency_anchor * h.price_factor,
            );
            let health = m
                .activity
                .as_ref()
                .unwrap()
                .banking
                .as_ref()
                .map_or(1., |s| s.climate);
            let household_rate =
                (m.zins + 0.020 + 0.040 * (1. - a) + 0.020 * (1. - health)).max(0.);
            Input {
                hh_access: a,
                hh_lgd:crate::property::household_loss_severity(crate::property::bank_lgd(f,&c.country)),
                hh_pd: monthly_pd(0.005 + 0.115 * (1. - a).powi(2), months),
                hh_target: 0.25
                    * 12.
                    * b.income
                    * a
                    * demand(crate::stable_markets::growth(&m), household_rate)
                    * health,
                deposits: households::estimated_deposits(h.liquid, b.income),
                policy: m.zins,
                ..Default::default()
            }
        })
        .collect();
    let positions: HashMap<&str, usize> = f
        .opening
        .countries
        .iter()
        .enumerate()
        .map(|(i, c)| (c.country.as_str(), i))
        .collect();
    for c in &f.market.companies {
        let i = positions[c.asset.land.as_str()];
        let v = &mut values[i];
        let a = &c.asset;
        if a.branche == "Finanzen" {
            v.banks.push((c.ticker.clone(), a.revenue.max(0.)));
            v.efficiency.insert(c.ticker.clone(),crate::funded_companies::efficiency(a));
            continue;
        }
        let debt = a.debt.max(0.);
        let p = ratings::default_probability(Some(&a.rating));
        let access = corporate_access(p);
        v.cash += a.cash_reserves.max(0.);
        v.debt += debt;
        v.pd += debt * monthly_pd(p, months);
        v.spread += debt * ratings::rating_spread(Some(&a.rating));
        v.access += debt * access;
        v.target += 0.50
            * debt
            * access
            * demand(
                crate::stable_markets::growth(&f.opening.countries[i].values),
                funding_rate(&f.opening.countries[i].values, &a.rating),
            );
    }
    for (v, c) in values.iter_mut().zip(&f.opening.countries) {
        if v.debt > 0. {
            v.pd /= v.debt;
            v.spread /= v.debt;
            v.access /= v.debt;
        }
        v.target *= c
            .values
            .activity
            .as_ref()
            .unwrap()
            .banking
            .as_ref()
            .map_or(1., |s| s.climate);
        v.deposits += v.cash;
    }
    values
}
fn shares(v: &Input) -> Vec<f64> {
    let sum = v.banks.iter().map(|(_, r)| r).sum::<f64>();
    v.banks
        .iter()
        .map(|(_, r)| {
            if sum > 0. {
                r / sum
            } else {
                1. / v.banks.len() as f64
            }
        })
        .collect()
}
fn allocate(total: f64, shares: &[f64]) -> Vec<f64> {
    let mut used = 0.;
    shares
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let value = if i + 1 == shares.len() {
                total - used
            } else {
                total * w
            };
            used += value;
            value
        })
        .collect()
}
fn reconcile(s: &mut Sector, v: &Input) {
    if s.resolution.is_some(){return;}
    let same = s.banks.len() == v.banks.len()
        && v.banks
            .iter()
            .all(|(id, _)| s.banks.iter().any(|b| b.ticker == *id));
    if same {
        return;
    }
    let totals = [
        s.banks.iter().map(|b| b.corporate_loans).sum::<f64>() + s.unassigned[0],
        s.banks.iter().map(|b| b.household_loans).sum::<f64>() + s.unassigned[1],
        s.equity(),
    ];
    if v.banks.is_empty() {
        s.banks.clear();
        s.unassigned = totals;
        return;
    }
    let w = shares(v);
    let flows = (0..5)
        .map(|j| {
            allocate(
                s.banks
                    .iter()
                    .map(|b| {
                        [
                            b.profit,
                            b.interest_income,
                            b.interest_expense,
                            b.operating_costs,
                            b.losses,
                        ][j]
                    })
                    .sum(),
                &w,
            )
        })
        .collect::<Vec<_>>();
    let cs = allocate(totals[0], &w);
    let hs = allocate(totals[1], &w);
    let es = allocate(totals[2], &w);
    s.banks = v
        .banks
        .iter()
        .enumerate()
        .map(|(i, (id, _))| {
            let mut b = Bank::empty(id.clone());
            b.corporate_loans = cs[i];
            b.household_loans = hs[i];
            b.equity = es[i];
            b.profit = flows[0][i];
            b.interest_income = flows[1][i];
            b.interest_expense = flows[2][i];
            b.operating_costs = flows[3][i];
            b.losses = flows[4][i];
            b
        })
        .collect();
    s.unassigned = [0.; 3];
}
fn rates(b: &mut Bank, v: &Input, old_health: f64) {
    b.corporate_rate = (v.policy + v.spread + 0.010 + 0.020 * (1. - old_health)).max(0.);
    b.household_rate =
        (v.policy + 0.020 + 0.040 * (1. - v.hh_access) + 0.020 * (1. - old_health)).max(0.);
    b.deposit_rate = if b.deposits > 0. {
        (0.50 * v.policy * (b.loans() / b.deposits).min(1.)).max(0.)
    } else {
        0.
    };
}
pub fn initialize(f: &mut FinanceOpening, date: NaiveDate) {
    let data = inputs(f, 1.);
    for (c, v) in f.opening.countries.iter_mut().zip(data) {
        let w = shares(&v);
        let cs = allocate(v.target, &w);
        let hs = allocate(v.hh_target, &w);
        let ds = allocate(v.deposits, &w);
        let banks = v
            .banks
            .iter()
            .enumerate()
            .map(|(i, (id, _))| {
                let mut b = Bank::empty(id.clone());
                b.corporate_loans = cs[i];
                b.household_loans = hs[i];
                b.deposits = ds[i];
                b.equity = 0.12 * b.loans();
                rates(&mut b, &v, 1.);
                b
            })
            .collect::<Vec<_>>();
        let loans = banks.iter().map(Bank::loans).sum::<f64>();
        let opening_credit = c.values.private_credit;
        if loans == 0. {
            c.values.private_credit = 0.;
        }
        c.values.activity.as_mut().map(|a|a.make_mut()).unwrap().banking = Some(Sector {
            resolution:None,
            model_version: VERSION,
            opened_at: date.to_string(),
            last_report: None,
            month_fraction: 0.,
            anchor_credit: opening_credit,
            anchor_loans: loans,
            climate: if loans > 0. { 1. } else { 0. },
            household_access: v.hh_access,
            corporate_access: v.access,
            build_up: false,
            unassigned: [0.; 3],
            banks,
        });
    }
}
/// One calendar-model month, with fractional coarse-generator catch-up. An
/// already fully reported month is idempotent; no extra opening capital.
pub fn advance(f: &mut FinanceOpening, date: NaiveDate, months: f64) -> Result<(), String> {
    if !months.is_finite() || months <= 0. || months > 1. {
        return Err("Ungültige Bankperiode.".into());
    }
    let mut fractions = vec![];
    for c in &f.opening.countries {
        let s = c
            .values
            .activity
            .as_ref()
            .and_then(|a| a.banking.as_ref())
            .ok_or("Fehlendes Bankmodell.")?;
        if s.last_report
            .as_ref()
            .is_some_and(|d| d.as_str() > date.to_string().as_str())
        {
            return Err("Rückläufige Bankperiode.".into());
        }
        let same = s
            .last_report
            .as_ref()
            .is_some_and(|d| d[..7] == date.to_string()[..7]);
        fractions.push(if same {
            months.min((1. - s.month_fraction).max(0.))
        } else {
            months
        });
    }
    // All countries share the calendar fraction; validate rather than silently mix clocks.
    if fractions.windows(2).any(|w| w[0] != w[1]) {
        return Err("Abweichende Bankperioden.".into());
    }
    let amount = fractions.first().copied().unwrap_or(0.);
    if amount <= 1e-12 {
        return Ok(());
    }
    crate::bank_resolution::prepare(f)?;
    let data = inputs(f, amount);
    let mut next = Vec::with_capacity(data.len());
    for ((c, v), _) in f.opening.countries.iter().zip(&data).zip(&fractions) {
        let mut s = c
            .values
            .activity
            .as_ref()
            .unwrap()
            .banking
            .as_ref()
            .unwrap()
            .clone();
        let same = s
            .last_report
            .as_ref()
            .is_some_and(|d| d[..7] == date.to_string()[..7]);
        reconcile(&mut s, v);
        let before = s.loans();
        if let Some(r)=&mut s.resolution{r.decay(amount);}
        let w = if f.opening.financial_distress==Some(1){crate::financial_distress::bank_weights(&s,&v.banks)}else{shares(v)};
        let lending=w.iter().any(|v|*v>0.);
        let targets = allocate(if lending{v.target}else{0.}, &w);
        let htargets = allocate(if lending{v.hh_target}else{0.}, &w);
        let deposits = allocate((v.deposits-s.resolution.as_ref().map_or(0.,|r|r.deposits)).max(0.), &shares(v));
        let by_id: HashMap<&str, usize> = v
            .banks
            .iter()
            .enumerate()
            .map(|(i, (id, _))| (id.as_str(), i))
            .collect();
        for b in &mut s.banks {
            if !same {
                b.profit = 0.;
                b.interest_income = 0.;
                b.interest_expense = 0.;
                b.operating_costs = 0.;
                b.losses = 0.;
            }
            let i = by_id[b.ticker.as_str()];
            let old_health = b.health();
            let adjustment = 1. - 0.90_f64.powf(amount);
            b.corporate_loans += (targets[i] - b.corporate_loans) * adjustment;
            b.household_loans += (htargets[i] - b.household_loans) * adjustment;
            b.deposits = deposits[i];
            rates(b, v, old_health);
            let income = (b.corporate_loans * b.corporate_rate
                + b.household_loans * b.household_rate)
                * amount
                / 12.;
            let expense = b.deposits * b.deposit_rate * amount / 12.;
            let costs = (0.0075 * b.loans() * amount / 12. - income*v.efficiency.get(&b.ticker).copied().unwrap_or(0.)).max(0.);
            let losses = b.corporate_loans * v.pd * (1.-ratings::RECOVERY_RATE) + b.household_loans * v.hh_pd * v.hh_lgd;
            let profit = income - expense - costs - losses;
            b.interest_income += income;
            b.interest_expense += expense;
            b.operating_costs += costs;
            b.losses += losses;
            b.profit += profit;
            b.equity += profit;
        }
        s.household_access = v.hh_access;
        s.corporate_access = v.access;
        s.last_report = Some(date.to_string());
        s.month_fraction = if same {
            s.month_fraction + amount
        } else {
            amount
        };
        s.month_fraction = s.month_fraction.min(1.);
        s.climate = climate(&s);
        let total = s.loans();
        s.build_up = before == 0. && total > 0.;
        if s.anchor_loans == 0. && total > 0. {
            s.anchor_loans = total;
        }
        check_sector(&s)?;
        let growth = if before > 0. {
            (total / before - 1.) * 12. / amount
        } else {
            0.
        };
        let credit = if s.anchor_loans > 0. {
            s.anchor_credit * total / s.anchor_loans
        } else {
            0.
        };
        if !growth.is_finite() || !credit.is_finite() {
            return Err("Ungültige Bank-Kreditbrücke.".into());
        }
        next.push((s, credit, growth));
    }
    for (c, (s, credit, growth)) in f.opening.countries.iter_mut().zip(next) {
        c.values.private_credit = credit;
        c.values.credit_growth = growth;
        c.values.activity.as_mut().map(|a|a.make_mut()).unwrap().banking = Some(s);
    }
    if amount>=1.-1e-12 {crate::funded_companies::settle_banks(f,date);}
    publish_reports(f);
    Ok(())
}
pub fn monthly(w: &mut crate::world_start::GenesisWorld, date: NaiveDate) -> Result<(), String> {
    if w.finance.opening.countries.iter().all(|c| {
        let s = c
            .values
            .activity
            .as_ref()
            .unwrap()
            .banking
            .as_ref()
            .unwrap();
        s.last_report
            .as_ref()
            .is_some_and(|d| d[..7] == date.to_string()[..7])
            && s.month_fraction >= 1. - 1e-12
    }) {
        return Ok(());
    }
    advance(&mut w.finance, date, 1.)?;
    crate::macro_daily::record_bank_credit(w, date);
    let countries: HashMap<_, _> = w.finance.opening.countries.iter_mut().map(|c| {
        (c.country.as_str(), c.values.activity.as_mut().unwrap().banking.as_mut().unwrap())
    }).collect();
    let mut countries = countries;
    for c in &mut w.finance.market.companies {
        let a = &mut c.asset;
        if a.branche == "Finanzen" && a.kurs > 10. && a.dividend_yield > 0. {
            let sector = countries.get_mut(a.land.as_str()).unwrap();
            if let Some(b) = sector.banks.iter_mut().find(|b| b.ticker == c.ticker) {
                let available = (b.equity - 0.10 * b.loans()).min(b.profit);
                b.equity -= crate::company_daily::pay_dividend(&c.ticker, a, available, &mut w.daily.player_events);
                if let Some(report) = a.report.as_mut().and_then(|r| r.bank_report.as_mut()) {
                    report.capital_ratio = b.capital_ratio().unwrap_or(0.10);
                }
            }
        }
    }
    for sector in countries.values_mut() { sector.climate = climate(sector); }
    Ok(())
}
fn publish_reports(f: &mut FinanceOpening) {
    let sectors: HashMap<&str, &Sector> = f
        .opening
        .countries
        .iter()
        .map(|c| {
            (
                c.country.as_str(),
                c.values
                    .activity
                    .as_ref()
                    .unwrap()
                    .banking
                    .as_ref()
                    .unwrap(),
            )
        })
        .collect();
    for row in &mut f.market.companies {
        let a = &mut row.asset;
        if a.branche != "Finanzen" {
            continue;
        }
        let s = sectors[a.land.as_str()];
        let Some(b) = s.banks.iter().find(|b| b.ticker == row.ticker) else {
            continue;
        };
        let scale = 12. / s.month_fraction;
        let net = b.profit * scale;
        let revenue = b.interest_income * scale;
        a.previous_revenue = a.revenue;
        a.previous_revenue_growth = a.revenue_growth;
        a.previous_free_cash_flow = a.free_cash_flow;
        a.previous_fcf_margin = a.fcf_margin;
        a.previous_dividend_yield = a.dividend_yield;
        a.previous_eps = a.eps;
        a.revenue_growth = if a.revenue > 0. {
            (revenue / a.revenue - 1.).clamp(-0.12, 0.12)
        } else {
            0.
        };
        a.revenue = revenue;
        // Cash operating earnings exclude the noncash expected-loss charge.
        // Neither this proxy nor the net accounting result is credited to cash.
        a.free_cash_flow = (b.interest_income - b.interest_expense - b.operating_costs) * scale
            - a.funded.as_ref().and_then(|s|s.last.as_ref()).filter(|r|s.last_report.as_deref()==Some(r.date.as_str())).map_or(0.,|r|r.investment()*scale);
        a.fcf_margin = a.free_cash_flow / a.revenue.max(1.);
        a.eps = net / a.aktien_anzahl.max(1.);
        let profile = crate::companies::catalog()
            .profiles
            .get(&a.branche)
            .copied()
            .unwrap_or(crate::companies::catalog().default_profile);
        crate::financial_distress::bank_month(a,NaiveDate::parse_from_str(s.last_report.as_ref().unwrap(),"%Y-%m-%d").unwrap(),b.equity,b.loans());
        a.dividend_yield = if net > 0. && !crate::financial_distress::restricted(a) {
            (profile.dividend_yield + (net / a.revenue.max(1.)) * 0.08
                - a.revenue_growth.max(0.) * 0.08)
                .clamp(0., 0.08)
        } else {
            0.
        };
        a.operating_health = (a.operating_health * 0.78
            + (net / a.revenue.max(1.)).clamp(-0.50, 0.50) * 0.22)
            .clamp(-0.50, 0.50);
        let old = a.report.take();
        a.report = Some(crate::daily_types::CompanyReport {
            bank_report: Some(BankReport {
                capital_ratio: b
                    .capital_ratio()
                    .unwrap_or(if b.equity > 0. { 0.10 } else { 0. }),
                net_income: net,
            }),
            capital_return: None,
            funding_rate: b.deposit_rate,
            interest_expense: b.interest_expense * scale,
            interest_coverage: revenue
                / ((b.interest_expense + b.operating_costs + b.losses) * scale).max(1.),
            hedge_benefit: 0.,
            credit_score: 0.,
            credit_rating_target: String::new(),
            default_probability: ratings::default_probability(Some(&a.rating)),
            distress_episodes: old.as_ref().and_then(|r| r.distress_episodes),
            rating_upgrades: old.as_ref().and_then(|r| r.rating_upgrades),
            rating_downgrades: old.and_then(|r| r.rating_downgrades),
        });
        crate::company_daily::finish_result(a, net, s.month_fraction >= 1. - 1e-12);
        if let Some(c) = &mut a.coarse {
            c.free_cash_flow_margin = a.fcf_margin;
            c.base_margin = Some(a.fcf_margin);
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BankReport {
    pub capital_ratio: f64,
    pub net_income: f64,
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-10 * a.abs().max(b.abs()).max(1.)
}
fn check_sector(s: &Sector) -> Result<(), String> {
    let fail = || "Ungültiges aggregiertes Bankmodell.".to_string();
    if s.model_version != VERSION
        || NaiveDate::parse_from_str(&s.opened_at, "%Y-%m-%d").is_err()
        || s.last_report
            .as_ref()
            .is_some_and(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").is_err())
        || ![
            s.anchor_credit,
            s.anchor_loans,
            s.month_fraction,
            s.unassigned[0],
            s.unassigned[1],
        ]
        .iter()
        .all(|x| x.is_finite() && *x >= 0.)
        || !s.unassigned[2].is_finite()
        || ![
            s.climate,
            s.household_access,
            s.corporate_access,
            s.month_fraction,
        ]
        .iter()
        .all(|x| x.is_finite() && (0.0..=1.0).contains(x))
    {
        return Err(fail());
    }
    let mut ids = HashSet::new();
    for b in &s.banks {
        if b.ticker.is_empty()
            || !ids.insert(&b.ticker)
            || ![
                b.corporate_loans,
                b.household_loans,
                b.deposits,
                b.interest_income,
                b.interest_expense,
                b.operating_costs,
                b.losses,
                b.corporate_rate,
                b.household_rate,
                b.deposit_rate,
            ]
            .iter()
            .all(|x| x.is_finite() && *x >= 0.)
            || ![b.equity, b.profit].iter().all(|x| x.is_finite())
            || !close(
                b.profit,
                b.interest_income - b.interest_expense - b.operating_costs - b.losses,
            )
        {
            return Err(fail());
        }
    }
    if !close(s.climate, climate(s)) {
        return Err(fail());
    }
    Ok(())
}
pub fn validate(w: &crate::world_start::GenesisWorld, as_of: NaiveDate) -> Result<(), String> {
    let clock = w
        .finance
        .opening
        .countries
        .first()
        .and_then(|c| c.values.activity.as_ref())
        .and_then(|a| a.banking.as_ref())
        .ok_or("Fehlende Bankuhr.")?;

    for c in &w.finance.opening.countries {
        let s = c
            .values
            .activity
            .as_ref()
            .and_then(|a| a.banking.as_ref())
            .ok_or("Fehlendes aggregiertes Bankmodell.")?;
        check_sector(s)?;
        if s.opened_at != clock.opened_at
            || s.last_report != clock.last_report
            || s.month_fraction != clock.month_fraction
            || !c.values.credit_growth.is_finite()
            || !s.banks.is_empty() && s.unassigned.iter().any(|v| *v != 0.)
        {
            return Err("Abweichende Bankuhr oder doppelt zugeordnetes Bankbuch.".into());
        }

        if s.opened_at > as_of.to_string()
            || s.last_report
                .as_ref()
                .is_some_and(|d| d > &as_of.to_string() || d < &s.opened_at)
            || s.last_report.is_none() && s.month_fraction != 0.
            || s.last_report.is_some() && s.month_fraction <= 0.
        {
            return Err("Bankperiode passt nicht zum Weltstand.".into());
        }
        let credit = if s.anchor_loans > 0. {
            s.anchor_credit * s.loans() / s.anchor_loans
        } else {
            0.
        };
        if !close(credit, c.values.private_credit) {
            return Err("Abweichende Bank-Kreditbrücke.".into());
        }
        for b in &s.banks {
            if s.last_report.is_some() {
                if let Some(company) = w
                    .finance
                    .market
                    .companies
                    .iter()
                    .find(|r| r.ticker == b.ticker)
                {
                    let report = company
                        .asset
                        .report
                        .as_ref()
                        .and_then(|r| r.bank_report.as_ref())
                        .ok_or("Fehlendes Bankergebnis im Unternehmensbericht.")?;
                    let expected = b.profit * 12. / s.month_fraction;
                    let ratio = b
                        .capital_ratio()
                        .unwrap_or(if b.equity > 0. { 0.10 } else { 0. });
                    if !report.net_income.is_finite()
                        || !report.capital_ratio.is_finite()
                        || !close(report.net_income, expected)
                        || !close(report.capital_ratio, ratio)
                        || !close(
                            company.asset.eps,
                            expected / company.asset.aktien_anzahl.max(1.),
                        )
                    {
                        return Err("Bank- und Unternehmensbericht widersprechen sich.".into());
                    }
                }
            }

            if !w.finance.market.companies.iter().any(|r| {
                r.ticker == b.ticker && r.asset.land == c.country && r.asset.branche == "Finanzen"
            }) && !w.daily.retired_companies.contains(&b.ticker)
            {
                return Err("Unbekannte Bankkennung.".into());
            }
        }
    }
    Ok(())
}
pub fn view(s: &Sector) -> Value {
    json!({"resolution":s.resolution.as_ref().map(crate::bank_resolution::view),"model_version":s.model_version,"last_report":s.last_report,"month_fraction":s.month_fraction,"climate":s.climate,"household_access":s.household_access,"corporate_access":s.corporate_access,"loans":s.loans(),"equity":s.equity(),"deposits":s.banks.iter().map(|b|b.deposits).sum::<f64>(),"profit":s.banks.iter().map(|b|b.profit).sum::<f64>(),"build_up":s.build_up,"banks":s.banks.iter().map(|b|json!({"ticker":b.ticker,"corporate_loans":b.corporate_loans,"household_loans":b.household_loans,"deposits":b.deposits,"equity":b.equity,"profit":b.profit,"losses":b.losses,"deposit_rate":b.deposit_rate,"corporate_rate":b.corporate_rate,"household_rate":b.household_rate,"capital_ratio":b.capital_ratio(),"health":b.health()})).collect::<Vec<_>>()})
}

#[derive(Clone, Debug)]
pub struct BankMonth {
    pub date: String,
    pub region: String,
    pub banks: Vec<Bank>,
}
