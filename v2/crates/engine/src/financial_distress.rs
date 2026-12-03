//! W32: aggregate restructuring, one monthly funding allowance and bank stress.
use crate::{companies::Company, finance_opening::FinanceOpening, world_start::GenesisWorld};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status { #[default] Normal, Restructuring, Failed, BankStress, BankRestructuring, BankCritical }
impl Status {
    pub fn label(self)-> &'static str {match self {
        Self::Normal=>"Normalbetrieb", Self::Restructuring=>"Restrukturierung", Self::Failed=>"Insolvenz",
        Self::BankStress=>"Kapitalstress", Self::BankRestructuring=>"Bankensanierung", Self::BankCritical=>"Kritische Bankensanierung",
    }}
    pub fn restricted(self)->bool {matches!(self,Self::Restructuring|Self::Failed|Self::BankRestructuring|Self::BankCritical)}
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version:u32, pub status:Status, pub announced:Status, pub since:String,
    pub observed:Option<String>, pub weak:u8, pub recovery:u8, pub months:u8,
    pub funding_month:Option<String>, pub funding_limit:f64, pub funding_used:f64, pub unfunded:f64,
}
impl State {pub fn new(date:NaiveDate)->Self {Self {version:1,status:Status::Normal,announced:Status::Normal,since:date.to_string(),observed:None,weak:0,recovery:0,months:0,funding_month:None,funding_limit:0.,funding_used:0.,unfunded:0.}}}
pub fn state(a:&Company)->Option<&State>{a.funded.as_ref()?.distress.as_ref()}
pub fn restricted(a:&Company)->bool {state(a).is_some_and(|s|s.status.restricted())}
pub fn initialize(f:&mut FinanceOpening,date:NaiveDate){
    f.opening.financial_distress=Some(1);
    for r in &mut f.market.companies {initialize_one(&mut r.asset,date);}
}
pub fn initialize_one(a:&mut Company,date:NaiveDate){if let Some(s)=&mut a.funded {s.distress=Some(State::new(date));}}
fn set(s:&mut State,status:Status,date:NaiveDate){if s.status!=status {s.status=status;s.since=date.to_string();}}
/// Net cash, shared by cash-deficit financing and every cash-bearing bond issue.
/// The first request fixes the month's allowance. Neither fees nor face value
/// create an independent cash allowance; the existing debt/cash ratio is kept.
pub fn finance(a:&mut Company,date:NaiveDate,climate:f64,wanted:f64,net_ratio:f64)->f64 {
    if a.branche=="Finanzen" || !wanted.is_finite() || !net_ratio.is_finite() || net_ratio<=0. || net_ratio>1. {return 0.;}
    let limit=0.02*a.revenue.max(0.)*crate::banking::corporate_access(crate::ratings::default_probability(Some(&a.rating)))*climate.clamp(0.,1.);
    let Some(s)=a.funded.as_mut().and_then(|s|s.distress.as_mut()) else{return 0.;};
    if s.status==Status::Failed {return 0.;}
    let month=date.format("%Y-%m").to_string();
    if s.funding_month.as_ref()!=Some(&month){s.funding_month=Some(month);s.funding_limit=limit;s.funding_used=0.;}
    let cash=wanted.max(0.).min((s.funding_limit-s.funding_used).max(0.));
    s.funding_used+=cash;
    a.debt+=cash/net_ratio;
    a.cash_reserves+=cash;
    cash
}
pub fn company_month(a:&mut Company,date:NaiveDate,profit:f64,interest:f64){
    let revenue=a.revenue.max(0.); let cash=a.cash_reserves.max(0.);
    let weak=interest>0. && profit+interest<interest && cash<0.02*revenue;
    let recovered=(interest<=0. || profit+interest>=1.2*interest) && cash>=0.03*revenue;
    let Some(s)=a.funded.as_mut().and_then(|s|s.distress.as_mut()) else{return;};
    let month=date.format("%Y-%m").to_string();
    if s.observed.as_ref()==Some(&month){return;}
    s.observed=Some(month);
    if s.unfunded>0. {set(s,Status::Failed,date);return;}
    if s.status==Status::Restructuring {
        s.months=(s.months+1).min(6);
        s.recovery=if recovered {(s.recovery+1).min(2)}else{0};
        if s.recovery>=2 {set(s,Status::Normal,date);s.weak=0;s.months=0;s.recovery=0;}
        else if s.months>=6 {set(s,Status::Failed,date);}
    } else if s.status==Status::Normal {
        s.weak=if weak {(s.weak+1).min(3)}else{0};
        if s.weak>=3 {set(s,Status::Restructuring,date);s.months=0;s.recovery=0;}
    }
}
pub fn bank_status(equity:f64,loans:f64)->Status {
    if equity<=0. {Status::BankCritical}
    else if loans>0. && equity/loans<0.05 {Status::BankRestructuring}
    else if loans>0. && equity/loans<0.10 {Status::BankStress}
    else {Status::Normal}
}
pub fn bank_month(a:&mut Company,date:NaiveDate,equity:f64,loans:f64){
    if let Some(s)=a.funded.as_mut().and_then(|s|s.distress.as_mut()){
        set(s,bank_status(equity,loans),date);s.observed=Some(date.format("%Y-%m").to_string());
    }
}
/// Retain the already reduced national target; only its distribution changes.
pub fn bank_weights(s:&crate::banking::Sector,banks:&[(String,f64)])->Vec<f64>{
    let sum:f64=banks.iter().map(|(_,v)|v).sum();
    let mut w:Vec<_>=banks.iter().map(|(id,v)|{
        let base=if sum>0.{v/sum}else{1./banks.len().max(1) as f64};
        base*s.banks.iter().find(|b|&b.ticker==id).map_or(0.,|b|b.health())
    }).collect();
    let total:f64=w.iter().sum();if total>0.{for v in &mut w{*v/=total;}}
    w
}
pub fn announce(w:&mut GenesisWorld,date:NaiveDate){
    let mut news=Vec::new();
    for r in &mut w.finance.market.companies {
        if let Some(s)=r.asset.funded.as_mut().and_then(|s|s.distress.as_mut()){
            if s.status!=s.announced {s.announced=s.status;
                if s.status!=Status::Failed {news.push(format!(" FINANCIAL STATUS: {} {} · {} ({date}).",r.ticker,r.asset.name,s.status.label()));}
            }
        }
    }
    for n in news {crate::daily::add_news(w,n,"WEISS");}
}
pub fn view(a:&Company)->Value {state(a).map_or(Value::Null,|s|json!({"status":s.status,"label":s.status.label(),"since":s.since}))}
pub fn validate(w:&GenesisWorld)->Result<(),String>{
    let required=matches!(w.config.economic_model_version.as_str(),"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1") && w.daily.clock.is_some();
    if w.finance.opening.financial_distress!=Some(1) {return if required {Err("Fehlendes W32-Modell.".into())}else{Ok(())};}
    let today=crate::daily::today(w);let month=today.format("%Y-%m").to_string();
    for r in &w.finance.market.companies {
        let s=state(&r.asset).ok_or("Fehlender W32-Firmenzustand.")?;
        let since=NaiveDate::parse_from_str(&s.since,"%Y-%m-%d").map_err(|_|"Ungültiges W32-Datum.")?;
        if s.version!=1 || since>today || s.weak>3 || s.recovery>2 || s.months>6
            || [s.funding_limit,s.funding_used,s.unfunded].iter().any(|v|!v.is_finite()||*v<0.)
            || s.funding_used>s.funding_limit+1e-8*s.funding_limit.max(1.)
            || s.funding_month.as_ref().is_some_and(|m|NaiveDate::parse_from_str(&format!("{m}-01"),"%Y-%m-%d").is_err()||m>&month)
            || s.observed.as_ref().is_some_and(|m|NaiveDate::parse_from_str(&format!("{m}-01"),"%Y-%m-%d").is_err()||m>&month)
            || (s.funding_month.is_none()&&(s.funding_used!=0.||s.funding_limit!=0.))
            || (r.asset.branche=="Finanzen" && matches!(s.status,Status::Restructuring|Status::Failed))
            || (r.asset.branche!="Finanzen" && matches!(s.status,Status::BankStress|Status::BankRestructuring|Status::BankCritical))
        {return Err("Ungültiges W32-Modell.".into());}
    }
    Ok(())
}
