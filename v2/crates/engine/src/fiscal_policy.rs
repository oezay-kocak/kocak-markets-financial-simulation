//! W35: aggregate national fiscal choices, not tax accounts or public orders.
use crate::{finance_opening::FinanceOpening, opening::CountryMacro, world_start::GenesisWorld};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Budget {
    pub effective_on: String,
    pub gdp: f64,
    pub tax: f64,
    pub planned_quote: f64,
    pub revenue: f64,
    pub interest_need: f64,
    pub interest_paid: f64,
    pub spending: f64,
    pub deficit: f64,
}
impl Budget {
    pub fn quote(&self) -> f64 { self.spending / self.gdp }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub start: String,
    pub last: Option<String>,
    pub initial_tax: f64,
    pub initial_quote: f64,
    pub initial_cycle: f64,
    pub initial_infrastructure: f64,
    pub initial_education: f64,
    pub infrastructure: f64,
    pub education: f64,
    pub sector: Option<String>,
    pub active: Budget,
    pub pending: Option<Budget>,
}
pub fn state(m: &CountryMacro) -> Option<&State> { m.activity.as_ref()?.fiscal_policy.as_ref() }
pub fn cycle(m: &CountryMacro) -> f64 {
    (m.arbeitslosigkeit-0.052).max(0.)*0.42 + (-crate::stable_markets::growth(&m)).max(0.)*0.24
        - m.fiscal_adjustment - (crate::stable_markets::growth(&m)-0.02).max(0.)*0.18
        - (crate::stable_markets::inflation(&m)-0.03).max(0.)*0.08
}
pub fn tax_target(m: &CountryMacro) -> f64 {
    let axis=crate::country_view::politics(m.activity.as_ref().and_then(|a|a.politics.as_ref()))
        ["ideology"][0].as_f64().unwrap_or(0.).clamp(-1.,1.);
    0.30-0.05*axis
}
fn infrastructure_target(q: f64) -> f64 { 100.*(0.10*q/0.05).clamp(0.,1.) }
fn education_target(q: f64) -> f64 { 100.*(0.15*q/0.08).clamp(0.,1.) }
pub fn income_factor(m: &CountryMacro) -> f64 {
    state(m).map_or(1., |s| (1.-s.active.tax)/(1.-s.initial_tax))
}
pub fn infrastructure_factor(m: &CountryMacro) -> f64 {
    state(m).map_or(1., |s| (1.-0.02*(s.infrastructure-s.initial_infrastructure)/100.).clamp(0.98,1.02))
}
pub fn education_factor(m: &CountryMacro) -> f64 {
    state(m).map_or(1., |s| (1.+0.20*(s.education-s.initial_education)/100.).clamp(0.8,1.2))
}
pub fn subsidy(m: &CountryMacro, sector: &str) -> f64 {
    state(m).filter(|s|s.sector.as_deref()==Some(sector) && sector!="Finanzen")
        .map_or(0., |s|0.01*(0.02*s.active.quote()/0.005).clamp(0.,1.))
}
pub fn variable_factor(m: &CountryMacro, sector: &str) -> f64 {
    infrastructure_factor(m)*(1.-subsidy(m,sector))
}
fn impulse(s: &State) -> f64 { (0.73*(s.active.quote()-s.initial_quote)).clamp(-0.04,0.08) }

pub fn initialize(w: &mut GenesisWorld) {
    if !matches!(w.config.economic_model_version.as_str(),"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1") || w.daily.clock.is_none() { return; }
    let date=crate::daily::today(w).to_string();
    for c in &mut w.finance.opening.countries {
        let mut sectors:Vec<_>=w.finance.market.companies.iter()
            .filter(|r|r.asset.land==c.country && r.asset.branche!="Finanzen")
            .map(|r|r.asset.branche.clone()).collect();
        sectors.sort();sectors.dedup();
        let sector=if sectors.is_empty(){None}else{Some(crate::heterogeneous::stream(
            &format!("fiscal:1:{}:{}:sector",w.config.seed,c.country)).choose(&sectors).clone())};
        let m=&mut c.values;let gdp=m.bip_abs.max(1.);let tax=tax_target(m);
        let revenue=tax*gdp;let interest=m.government_debt.max(0.)*m.sovereign_funding_rate.max(0.);
        let spending=(revenue+m.fiscal_deficit-interest).max(0.);
        let q=spending/gdp;let i=infrastructure_target(q);let e=education_target(q);
        let s=State {version:1,start:date.clone(),last:None,initial_tax:tax,initial_quote:q,
            initial_cycle:cycle(m),initial_infrastructure:i,initial_education:e,
            infrastructure:i,education:e,sector,active:Budget {effective_on:date.clone(),gdp,tax,
                planned_quote:q,revenue,interest_need:interest,interest_paid:interest,spending,
                deficit:spending+interest-revenue},pending:None};
        m.fiscal_deficit=s.active.deficit;m.fiscal_impulse=0.;
        m.activity.as_mut().unwrap().fiscal_policy=Some(s);
    }
}
/// Replace only the old deficit plan; W33 still performs the one financing close.
pub fn plan(m: &mut CountryMacro, date: NaiveDate, cyclical: f64) -> bool {
    let Some(mut s)=m.activity.as_mut().and_then(|a|a.fiscal_policy.take()) else {return false;};
    let month=date.format("%Y-%m").to_string();
    if s.last.as_ref()==Some(&month) {m.activity.as_mut().unwrap().fiscal_policy=Some(s);return true;}
    let tax=s.active.tax+(tax_target(m)-s.active.tax).clamp(-0.0025,0.0025);
    let target=(s.initial_quote+tax-s.initial_tax+cyclical-s.initial_cycle).max(0.);
    let q=(s.active.planned_quote+(target-s.active.planned_quote).clamp(-0.0025,0.0025)).max(0.);
    let gdp=m.bip_abs.max(1.);let revenue=tax*gdp;
    let interest=m.government_debt.max(0.)*m.sovereign_funding_rate.max(0.);
    let deficit=q*gdp+interest-revenue;
    s.pending=Some(Budget {effective_on:date.succ_opt().unwrap().to_string(),gdp,tax,planned_quote:q,
        revenue,interest_need:interest,interest_paid:interest,spending:q*gdp,deficit});
    s.last=Some(month);m.fiscal_deficit=deficit;
    m.activity.as_mut().unwrap().fiscal_policy=Some(s);true
}
/// W33 cuts are reflected in the pending appropriation, never credited as plans.
pub fn funded(m: &mut CountryMacro) {
    let deficit=m.fiscal_deficit;
    if let Some(s)=m.activity.as_mut().and_then(|a|a.fiscal_policy.as_mut()) {
        if let Some(b)=&mut s.pending {
            let available=(b.revenue+deficit).max(0.);
            b.interest_paid=b.interest_need.min(available);
            b.spending=(available-b.interest_paid).max(0.).min(b.planned_quote*b.gdp);
            b.deficit=b.spending+b.interest_paid-b.revenue;
        }
        // No early policy effects at the release; adoption is next UTC day.
        m.fiscal_impulse=impulse(s);
    }
}
pub fn begin_day(f: &mut FinanceOpening, date: NaiveDate) {
    for c in &mut f.opening.countries {
        let m=&mut c.values;
        if let Some(s)=m.activity.as_mut().and_then(|a|a.fiscal_policy.as_mut()) {
            if s.pending.as_ref().is_some_and(|b|b.effective_on.as_str()<=date.to_string().as_str()) {
                // Indices reflect the completed period's financed budget, not
                // the newly announced period's future expenditure.
                s.infrastructure+=(infrastructure_target(s.active.quote())-s.infrastructure)/60.;
                s.education+=(education_target(s.active.quote())-s.education)/120.;
                s.active=s.pending.take().unwrap();
            }
            m.fiscal_impulse=impulse(s);
        }
    }
}
pub fn view(m: &CountryMacro) -> Value {
    state(m).map_or(Value::Null,|s|json!({"tax":s.active.tax,"effective_on":s.active.effective_on,
        "revenue":s.active.revenue,"spending":s.active.spending,"gdp":s.active.gdp,
        "interest_need":s.active.interest_need,"interest_paid":s.active.interest_paid,
        "deficit":s.active.deficit,"infrastructure":s.infrastructure,"education":s.education,
        "sector":s.sector,"subsidy":s.sector.as_ref().map_or(0.,|b|subsidy(m,b)),
        "pending":s.pending}))
}
pub fn validate(w: &GenesisWorld) -> Result<(),String> {
    let required=matches!(w.config.economic_model_version.as_str(),"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")&&w.daily.clock.is_some();
    let today=crate::daily::today(w);
    let close=|a:f64,b:f64|(a-b).abs()<=1e-9*a.abs().max(b.abs()).max(1.);
    let valid_budget=|b:&Budget| {
        [b.gdp,b.tax,b.planned_quote,b.revenue,b.interest_need,b.interest_paid,b.spending,b.deficit].iter().all(|v|v.is_finite())
        && b.gdp>=1. && (0.25-1e-12..=0.35+1e-12).contains(&b.tax) && b.planned_quote>=0.
        && b.interest_need>=0. && b.interest_paid>=0. && b.interest_paid<=b.interest_need
        && b.spending>=0. && b.spending<=b.planned_quote*b.gdp+1e-8*b.gdp
        && close(b.revenue,b.tax*b.gdp) && close(b.deficit,b.spending+b.interest_paid-b.revenue)
        && NaiveDate::parse_from_str(&b.effective_on,"%Y-%m-%d").is_ok()
    };
    for c in &w.finance.opening.countries {
        let Some(s)=state(&c.values) else {if required{return Err("Fehlendes W35-Modell.".into());}continue;};
        if s.version!=1 || ![s.initial_tax,s.initial_quote,s.initial_cycle,s.initial_infrastructure,
            s.initial_education,s.infrastructure,s.education].iter().all(|v|v.is_finite())
            || !(0.25-1e-12..=0.35+1e-12).contains(&s.initial_tax) || s.initial_quote<0.
            || !close(s.initial_infrastructure,infrastructure_target(s.initial_quote))
            || !close(s.initial_education,education_target(s.initial_quote))
            || ![s.initial_infrastructure,s.initial_education,s.infrastructure,s.education].iter().all(|v|(0.0..=100.).contains(v))
            || NaiveDate::parse_from_str(&s.start,"%Y-%m-%d").is_err()
            || s.start>today.to_string() || !valid_budget(&s.active) || s.active.effective_on>today.to_string()
            || s.last.as_ref().is_some_and(|d|NaiveDate::parse_from_str(&format!("{d}-01"),"%Y-%m-%d").is_err()||*d>today.format("%Y-%m").to_string())
            || s.pending.as_ref().is_some_and(|b|!valid_budget(b)||b.effective_on<today.to_string()
                || b.effective_on>today.succ_opt().unwrap().to_string() || s.last.is_none()
                || (b.tax-s.active.tax).abs()>0.0025+1e-12
                || (b.planned_quote-s.active.planned_quote).abs()>0.0025+1e-12)
            || s.sector.as_ref().is_some_and(|b|b=="Finanzen"||!crate::companies::catalog().sector_outputs.contains_key(b))
        {return Err("Ungültiges W35-Modell.".into());}
    }
    Ok(())
}
