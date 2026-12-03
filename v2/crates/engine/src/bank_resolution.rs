//! W34: one national runoff pool and terminal loss, no depositor micro-ledger.
use crate::{banking::Bank,finance_opening::FinanceOpening,world_start::GenesisWorld};
use chrono::NaiveDate;
use serde::{Deserialize,Serialize};
use serde_json::{Value,json};
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
pub struct Runoff {
    pub version:u32,pub corporate_loans:f64,pub household_loans:f64,pub deposits:f64,
    pub loss:f64,pub count:u32,pub entry_capital:f64,pub last:Option<Event>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct Event {pub ticker:String,pub name:String,pub at:String,pub corporate_loans:f64,pub household_loans:f64,pub deposits:f64,pub loss:f64}
impl Runoff {pub fn loans(&self)->f64{self.corporate_loans+self.household_loans}pub fn decay(&mut self,months:f64){let f=0.9_f64.powf(months);self.corporate_loans*=f;self.household_loans*=f;self.deposits*=f;}}
pub fn enabled(w:&GenesisWorld)->bool{w.daily.clock.is_some()&&w.finance.opening.countries.first().and_then(|c|c.values.activity.as_ref()).and_then(|a|a.banking.as_ref()).is_some_and(|s|s.resolution.is_some())}
pub fn initialize(w:&mut GenesisWorld){
    if !matches!(w.config.economic_model_version.as_str(),"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")||w.daily.clock.is_none(){return;}
    for c in &mut w.finance.opening.countries {let s=c.values.activity.as_mut().unwrap().banking.as_mut().unwrap();s.resolution=Some(Runoff{version:1,..Default::default()});for b in &mut s.banks{b.insolvent_months=0;b.resolution_checked=None;}}
}
/// Membership changes retain existing identities/books. Only actually available
/// founding cash is converted to new equity, once, before the monthly inputs.
pub fn prepare(f:&mut FinanceOpening)->Result<(),String>{
    let positions:std::collections::HashMap<_,_>=f.market.companies.iter().enumerate().filter(|(_,r)|r.asset.branche=="Finanzen").map(|(i,r)|(r.ticker.clone(),i)).collect();
    for c in &mut f.opening.countries {
        let s=c.values.activity.as_mut().unwrap().banking.as_mut().unwrap();if s.resolution.is_none(){continue;}
        if s.banks.iter().any(|b|!positions.contains_key(&b.ticker)){return Err("Bank ohne geordneten Abwicklungsabschluss verschwunden.".into());}
        let mut incoming=Vec::new();
        for (id,i) in &positions {if f.market.companies[*i].asset.land==c.country&&!s.banks.iter().any(|b|b.ticker==*id){incoming.push((*i,id.clone()));}}
        incoming.sort_by_key(|(i,_)|*i);
        for (i,id) in incoming {
            let a=&mut f.market.companies[i].asset;
            let reserved=(a.market_cap.max(0.)*a.dividend_yield.max(0.)/12.).min(a.cash_reserves.max(0.));
            let capital=(a.cash_reserves-a.revenue.max(0.)*0.08-reserved-a.funded.as_ref().map_or(0.,|s|s.reserved_acquisition)).max(0.);
            a.cash_reserves-=capital;let mut b=Bank::empty(id);b.equity=capital;s.banks.push(b);s.resolution.as_mut().unwrap().entry_capital+=capital;
        }
        s.climate=crate::banking::climate(s);
    }
    Ok(())
}
pub fn observe(b:&mut Bank,date:NaiveDate){let month=date.format("%Y-%m").to_string();if b.resolution_checked.as_ref()==Some(&month){return;}b.resolution_checked=Some(month);b.insolvent_months=if b.equity<=0.{(b.insolvent_months+1).min(3)}else{0};}
/// Only the existing monthly UTC-day opening calls this. All failures are then
/// retired in a single batch with ordinary company failures, before new marks.
pub fn process(w:&mut GenesisWorld,date:NaiveDate)->Vec<(String,String,String)>{
    if !enabled(w){return vec![];}
    // The product path always has an empty fund base at this boundary. A direct
    // out-of-phase caller must not silently rebase an unfinished market day.
    if w.daily.clock.as_ref().is_some_and(|c|!c.fund_base.is_empty()){return vec![];}
    let names:std::collections::HashMap<_,_>=w.finance.market.companies.iter().map(|r|(r.ticker.clone(),r.asset.name.clone())).collect();let mut failed=Vec::new();
    for c in &mut w.finance.opening.countries {
        let s=c.values.activity.as_mut().unwrap().banking.as_mut().unwrap();
        if s.last_report.as_deref()!=Some(&date.to_string())||s.month_fraction<1.-1e-12{continue;}
        for b in &mut s.banks {observe(b,date);}
        let mut live=Vec::with_capacity(s.banks.len());
        for b in std::mem::take(&mut s.banks){if b.insolvent_months>=3{
            let name=names.get(&b.ticker).cloned().unwrap_or_else(||b.ticker.clone());let loss=(-b.equity).max(0.);
            let r=s.resolution.as_mut().unwrap();r.corporate_loans+=b.corporate_loans;r.household_loans+=b.household_loans;r.deposits+=b.deposits;r.loss+=loss;r.count+=1;
            r.last=Some(Event{ticker:b.ticker.clone(),name:name.clone(),at:date.and_hms_opt(0,0,0).unwrap().format("%Y-%m-%dT%H:%M:%S").to_string(),corporate_loans:b.corporate_loans,household_loans:b.household_loans,deposits:b.deposits,loss});
            failed.push((b.ticker,name,"Finanzen".into()));
        }else{live.push(b);}}
        s.banks=live;s.climate=crate::banking::climate(s);
    }
    failed
}
pub fn view(r:&Runoff)->Value{json!({"corporate_loans":r.corporate_loans,"household_loans":r.household_loans,"deposits":r.deposits,"loss":r.loss,"count":r.count,"entry_capital":r.entry_capital,"last":r.last})}
pub fn validate(w:&GenesisWorld)->Result<(),String>{
    let required=matches!(w.config.economic_model_version.as_str(),"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")&&w.daily.clock.is_some();let today=crate::daily::today(w);let month=today.format("%Y-%m").to_string();
    for c in &w.finance.opening.countries {let s=c.values.activity.as_ref().unwrap().banking.as_ref().unwrap();
        let Some(r)=&s.resolution else {if required{return Err("Fehlendes W34-Abwicklungsmodell.".into());}continue;};
        if r.version!=1||[r.corporate_loans,r.household_loans,r.deposits,r.loss,r.entry_capital].iter().any(|v|!v.is_finite()||*v<0.)
            ||(r.count==0)!=r.last.is_none()||r.last.as_ref().is_some_and(|e|crate::releases::parse(&e.at).is_err()||crate::releases::parse(&e.at).unwrap()>crate::world_clock::now(w)||!w.daily.retired_companies.contains(&e.ticker)||[e.corporate_loans,e.household_loans,e.deposits,e.loss].iter().any(|v|!v.is_finite()||*v<0.))
            ||s.banks.iter().any(|b|b.insolvent_months>2||b.resolution_checked.as_ref().is_some_and(|d|NaiveDate::parse_from_str(&format!("{d}-01"),"%Y-%m-%d").is_err()||*d>month))
        {return Err("Ungültiges W34-Abwicklungsmodell.".into());}
    }
    Ok(())
}
