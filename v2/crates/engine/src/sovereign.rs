//! W33: one aggregate monthly sovereign funding/exchange, no creditor ledger.
use crate::{opening::CountryMacro, world_start::GenesisWorld};
use chrono::{Datelike, Months, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub const RECOVERY:f64=0.70;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Status {#[default] Normal, Stress, Restructuring}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {pub episode:u32,pub at:String,pub old_debt:f64,pub new_debt:f64,pub applied:bool}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version:u32,pub start:String,pub last:Option<String>,pub status:Status,
    pub weak:u8,pub recovery:u8,pub episode:u32,pub until:Option<String>,pub event:Option<Event>,
    pub buffer:f64,pub need:f64,pub financed:f64,pub draw:f64,pub coverage:f64,pub planned_deficit:f64,
}
pub fn state(m:&CountryMacro)->Option<&State>{m.activity.as_ref()?.sovereign.as_ref()}
pub fn episode(m:&CountryMacro)->u32{state(m).map_or(0,|s|s.episode)}
pub fn initialize(w:&mut GenesisWorld){
    if !matches!(w.config.economic_model_version.as_str(),"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")||w.daily.clock.is_none(){return;}
    let date=crate::daily::today(w).to_string();
    for c in &mut w.finance.opening.countries {
        let m=&mut c.values;let buffer=0.015*m.bip_abs.max(1.);
        m.sovereign_cash_buffer=Some(buffer);m.bond_funding_impulse=Some(0.);m.sovereign_default=Some(false);
        m.activity.as_mut().unwrap().sovereign=Some(State{version:1,start:date.clone(),last:None,status:Status::Normal,weak:0,recovery:0,episode:0,until:None,event:None,buffer,need:0.,financed:0.,draw:0.,coverage:1.,planned_deficit:0.});
    }
    for d in &mut w.derivatives {if d.asset.instrument_type=="Credit Default Swap"{d.asset.terms.recovery_rate=Some(RECOVERY);d.asset.terms.sovereign_episode=Some(0);}}
}
pub fn seen(m:&CountryMacro,date:NaiveDate)->bool{state(m).is_some_and(|s|s.last.as_deref()==Some(&date.format("%Y-%m").to_string()))}
/// Called after the old fiscal *plan* has been computed, without its automatic
/// debt addition. Deficit already includes the existing interest approximation.
pub fn finance(m:&mut CountryMacro,date:NaiveDate){
    let Some(mut s)=m.activity.as_mut().and_then(|a|a.sovereign.take()) else{return;};
    let month=date.format("%Y-%m").to_string();
    if s.last.as_ref()==Some(&month){m.activity.as_mut().unwrap().sovereign=Some(s);return;}
    let gdp=m.bip_abs.max(1.);let mut debt=m.government_debt.max(0.);
    let access=crate::banking::corporate_access(crate::ratings::default_probability(Some(&m.rating)));
    let mut deficit=m.fiscal_deficit/12.;s.planned_deficit=m.fiscal_deficit;
    let in_program=s.until.as_ref().is_some_and(|d|date.to_string()<*d);
    let mut principal=if in_program{0.}else{debt/60.};
    let planned_need=(principal+deficit).max(0.);
    let cap=access*(principal+0.005*gdp);
    let gap=planned_need-cap-s.buffer;
    let event=gap>1e-10*gdp && !in_program;
    if event {
        s.episode+=1;let old=debt;debt*=RECOVERY;
        s.until=Some(date.checked_add_months(Months::new(12)).unwrap().to_string());
        s.event=Some(Event{episode:s.episode,at:date.and_hms_opt(0,0,0).unwrap().format("%Y-%m-%dT%H:%M:%S").to_string(),old_debt:old,new_debt:debt,applied:false});
        principal=0.;s.weak=0;s.recovery=0;
    }
    let program=in_program||event;
    let cap=access*(principal+0.005*gdp);
    if program {deficit=deficit.min(s.buffer+cap);}
    let need=(principal+deficit).max(0.);
    let financed=need.min(cap);let draw=(need-financed).max(0.).min(s.buffer);
    let mut cash=(s.buffer+financed-principal-deficit).max(0.);
    debt=(debt-principal+financed).max(0.);
    let extra=(cash-0.015*gdp).max(0.).min(debt);debt-=extra;cash-=extra;
    s.buffer=cash;s.need=need;s.financed=financed;s.draw=draw;
    s.coverage=if need>0.{((financed+draw)/need).min(1.)}else{1.};s.last=Some(month);
    if program {s.status=Status::Restructuring;}
    else {
        if s.status==Status::Restructuring{s.status=Status::Normal;}
        if draw>1e-10*gdp{s.weak=(s.weak+1).min(3);s.recovery=0;if s.weak>=3{s.status=Status::Stress;}}
        else {s.weak=0;s.recovery=(s.recovery+1).min(2);if s.recovery>=2{s.status=Status::Normal;}}
    }
    m.government_debt=debt;m.debt_to_gdp=debt/gdp;m.interest_burden=debt/gdp*m.sovereign_funding_rate;
    m.fiscal_deficit=deficit*12.;m.fiscal_impulse=(m.fiscal_deficit/gdp-0.025).clamp(-0.04,0.08);
    m.sovereign_cash_buffer=Some(cash);m.bond_funding_impulse=Some(0.);m.sovereign_default=Some(program);
    m.activity.as_mut().unwrap().sovereign=Some(s);
}
pub fn extend(date:&str)->String {format!("{}{}",NaiveDate::parse_from_str(&date[..10],"%Y-%m-%d").expect("validated bond date").checked_add_months(Months::new(12)).unwrap(),&date[10..])}
pub fn adjust_bond(b:&mut crate::bond_opening::Bond,land:&str,episode:u32,date:NaiveDate)->bool{
    if b.issuer_type!="Government"||b.region!=land||b.sovereign_episode>=episode||b.maturity_date[..10]<date.to_string()[..]{return false;}
    b.nominal*=RECOVERY;b.price*=RECOVERY;b.fair_price*=RECOVERY;b.maturity_date=extend(&b.maturity_date);
    b.aenderung=100.*((if b.last_price_update_ordinal==date.num_days_from_ce(){1.+b.aenderung/100.}else{1.})*RECOVERY-1.);b.last_price_update_ordinal=date.num_days_from_ce();
    b.maturity_years=((NaiveDate::parse_from_str(&b.maturity_date[..10],"%Y-%m-%d").unwrap()-date).num_days()as f64/365.).max(0.);
    (b.yield_to_maturity, b.duration) = crate::bond_opening::market_metrics(
        b.nominal, b.coupon, b.price, b.maturity_years, b.yield_to_maturity);
    b.sovereign_episode=episode;true
}
/// Existing release cuts call this immediately after the one affected country's
/// fiscal close. The private hourly candidate remains private until commit.
pub fn apply(w:&mut GenesisWorld,index:usize,at:NaiveDateTime){
    let c=&w.finance.opening.countries[index];let land=c.country.clone();
    let Some(s)=state(&c.values) else{return;};
    let Some(e)=s.event.as_ref().filter(|e|!e.applied).cloned() else{return;};
    let mut before=crate::world_clock::prices(w);crate::fund_daily::archived_bond_prices(&w.daily.fund_cache,&mut before);
    let at_text=at.format("%Y-%m-%dT%H:%M:%S").to_string();
    for b in &mut w.finance.bonds.bonds {adjust_bond(b,&land,e.episode,at.date());}
    crate::fund_daily::sovereign_exchange(&mut w.daily.fund_cache,&land,e.episode,at.date());
    for v in &mut w.daily.bond_archive {
        if v["issuer_type"]=="Government"&&v["region"]==land&&v["sovereign_episode"].as_u64().unwrap_or(0)<e.episode as u64&&v["maturity_date"].as_str().is_some_and(|d|&d[..10]>=at.date().to_string().as_str()){
            let date=extend(v["maturity_date"].as_str().unwrap());v["last_price"]=json!(v["last_price"].as_f64().unwrap_or(100.)*RECOVERY);v["nominal"]=json!(v["nominal"].as_f64().unwrap_or(100.)*RECOVERY);v["maturity_date"]=json!(date);v["sovereign_episode"]=json!(e.episode);
        }
    }
    crate::fund_daily::record_sovereign_returns(w,&before);
    for b in &mut w.finance.opening.player.anleihen {
        let old=b.metadata.get("sovereign_episode").and_then(Value::as_u64).unwrap_or(0);
        if b.typ=="STAAT"&&b.land==land&&old<e.episode as u64&&b.resttage>=0{
            let date=at.date()+chrono::Duration::days(b.resttage);let new=NaiveDate::parse_from_str(&extend(&date.to_string()),"%Y-%m-%d").unwrap();
            b.resttage=(new-at.date()).num_days();b.nominal*=RECOVERY;
            // Linked prices are per original security unit, whose face also
            // shrinks. Unlinked legacy quotes remain per current nominal 100.
            if b.symbol.is_some(){if let Some(p)=&mut b.price{*p*=RECOVERY;}if let Some(p)=&mut b.market_price{*p*=RECOVERY;}let face=b.metadata.get("sovereign_face").and_then(Value::as_f64).unwrap_or(100.)*RECOVERY;b.metadata.insert("sovereign_face".into(),json!(face));}
            b.metadata.insert("sovereign_episode".into(),json!(e.episode));
        }
    }
    settle_cds(w,&land,e.episode,at.date());
    for d in &mut w.derivatives {if d.asset.instrument_type=="Credit Default Swap"&&d.asset.terms.underlying.as_deref()==Some(&land){d.asset.terms.sovereign_episode=Some(e.episode);d.asset.terms.recovery_rate=Some(RECOVERY);}}
    let ev=w.finance.opening.countries[index].values.activity.as_mut().unwrap().sovereign.as_mut().unwrap().event.as_mut().unwrap();ev.at=at_text.clone();ev.applied=true;
    let local=(at+chrono::Duration::minutes(crate::world_clock::offset(&land)as i64)).date();
    if w.daily.releases.is_some(){crate::releases::notice(w,crate::releases::Notice{id:format!("sovereign:{land}:{}",e.episode),kind:"sovereign".into(),country:land.clone(),ticker:String::new(),period:format!("episode-{}",e.episode),nominal:local.to_string(),at:at_text,indicator:"Schuldenschnitt".into(),previous:Some(0.),expected:0.,actual:30.,unit:"%".into()});}
    crate::releases::message(w,at,format!("STAATSUMSCHULDUNG · {land}: 30 % Schuldenschnitt, bestehende Laufzeiten +12 Monate."),"ROT");
}
pub fn settle_cds(w:&mut GenesisWorld,land:&str,episode:u32,date:NaiveDate){
    let positions=w.finance.opening.player.depot.0.clone();
    for (ticker,p) in positions {
        let t=&p.contract;
        if t.instrument_type.as_deref()!=Some("Credit Default Swap")||t.underlying.as_deref()!=Some(land)||t.sovereign_episode.unwrap_or(0)>=episode||t.expires_at.as_ref().is_some_and(|d|&d[..10]<date.to_string().as_str()){continue;}
        let payout=p.stueck*t.notional.unwrap_or(10_000_000.)/t.contract_scale.unwrap_or(10_000.)*(1.-RECOVERY);
        let currency=crate::investor_market::accounting_quote(w,&ticker).map_or_else(||land.to_string(),|q|q.region);
        crate::investor_trading::credit(w,&currency,payout);crate::investor_trading::realized(w,payout-p.stueck*p.kaufkurs,&currency);
        w.finance.opening.player.depot.remove(&ticker);
    }
}
pub fn cds_trigger(m:&CountryMacro,contract:&crate::investor_types::SpotContract)->Option<bool>{state(m).map(|s|s.event.as_ref().is_some_and(|e|e.applied&&e.episode>contract.sovereign_episode.unwrap_or(0)&&contract.expires_at.as_ref().is_none_or(|d|d.get(..10)>=e.at.get(..10))))}
pub fn view(m:&CountryMacro)->Value {state(m).map_or(Value::Null,|s|json!({"status":s.status,"label":match s.status{Status::Normal=>"Normalbetrieb",Status::Stress=>"Finanzierungsstress",Status::Restructuring=>"Umschuldung"},"last":s.last,"buffer":s.buffer,"need":s.need,"financed":s.financed,"draw":s.draw,"coverage":s.coverage,"episode":s.episode,"until":s.until,"event":s.event}))}
pub fn validate(w:&GenesisWorld)->Result<(),String>{
    let required=matches!(w.config.economic_model_version.as_str(),"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1")&&w.daily.clock.is_some();let today=crate::daily::today(w);
    for c in &w.finance.opening.countries {
        let Some(s)=state(&c.values) else {if required{return Err("Fehlendes W33-Modell.".into());}continue;};
        let date=|d:&str|NaiveDate::parse_from_str(d,"%Y-%m-%d");
        if s.version!=1||date(&s.start).is_err()||date(&s.start).unwrap()>today||s.weak>3||s.recovery>2
            ||[s.buffer,s.need,s.financed,s.draw,s.coverage].iter().any(|v|!v.is_finite()||*v<0.)||!s.planned_deficit.is_finite()||s.coverage>1.||s.financed>s.need+1e-8*s.need.max(1.)
            ||s.last.as_ref().is_some_and(|d|date(&format!("{d}-01")).is_err()||*d>today.format("%Y-%m").to_string())
            ||s.until.as_ref().is_some_and(|d|date(d).is_err())
            ||c.values.sovereign_cash_buffer!=Some(s.buffer)
            ||s.event.as_ref().is_some_and(|e|e.episode!=s.episode||!e.applied||crate::releases::parse(&e.at).is_err()||crate::releases::parse(&e.at).unwrap()>crate::world_clock::now(w)||!e.old_debt.is_finite()||e.old_debt<0.||!e.new_debt.is_finite()||(e.new_debt-e.old_debt*RECOVERY).abs()>1e-8*e.old_debt.max(1.))
            ||(s.episode>0)!=s.event.is_some()
        {return Err("Ungültiges W33-Modell.".into());}
    }
    if required {
        for b in &w.finance.bonds.bonds {if b.issuer_type=="Government" && (!b.nominal.is_finite()||b.nominal<=0.||w.finance.opening.countries.iter().find(|c|c.country==b.region).is_none_or(|c|b.sovereign_episode>episode(&c.values))){return Err("Ungültige Staatsanleihe-Episode.".into());}}
        for b in &w.finance.opening.player.anleihen {if b.typ=="STAAT"&&w.finance.opening.countries.iter().find(|c|c.country==b.land).is_none_or(|c|b.metadata.get("sovereign_episode").and_then(Value::as_u64).unwrap_or(0)>episode(&c.values)as u64){return Err("Ungültige Staatsforderung-Episode.".into());}}
    }
    Ok(())
}
