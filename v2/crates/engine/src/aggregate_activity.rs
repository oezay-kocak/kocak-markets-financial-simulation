//! W37: fixed-value realised activity, not national accounts or another ledger.
use crate::{opening::CountryMacro, world_start::GenesisWorld};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};

pub const MODEL: &str = "fx-real-yield-valuation-v1";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Month {
    pub period: String,
    pub serial: u64,
    pub days: u32,
    pub index: f64,
    pub real_gdp: f64,
    pub nominal_gdp: f64,
    pub price: f64,
    pub growth: f64,
    pub growth_base: f64,
    pub basis: String,
    pub employed: f64,
    pub working_age: f64,
    pub unemployment: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Published {
    pub at: String,
    pub measurement: Month,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Today {
    pub date: String,
    pub real_gdp: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub growth_driver: f64,
    pub inflation_driver: f64,
    pub start: String,
    pub initial_gdp: f64,
    pub initial_employed: f64,
    // Goods have one immutable valuation across producers. Country scaling is
    // fixed, so company count, a merger, current margins or FX cannot rebase GDP.
    pub units: BTreeMap<String, f64>,
    pub rental_units: [f64; 2],
    pub bank_unit: f64,
    pub private_scale: f64,
    pub employed: f64,
    pub real_gdp: f64,
    pub today: Option<Today>,
    pub last_closed: Option<String>,
    pub month: String,
    pub days: u32,
    pub real_sum: f64,
    pub price_sum: f64,
    pub serial: u64,
    pub months: VecDeque<Month>,
    pub last_release: Option<String>,
    pub published: Option<Published>,
}
pub fn state(m: &CountryMacro) -> Option<&State> { m.activity.as_ref()?.aggregate_activity.as_ref() }
fn period(d: NaiveDate) -> String { d.format("%Y-%m").to_string() }
fn price(w: &GenesisWorld, i: usize) -> f64 {
    w.daily.prices.as_ref().map_or(1., |s|s.countries[i].cpi/100.)
}
fn currency(m: &CountryMacro) -> f64 {
    m.activity.as_ref().unwrap().households.as_ref().unwrap().currency_anchor
}
pub fn value_share(margin: f64) -> f64 { 1.-0.8*0.5*(1.-margin) }
pub fn employment_step(current: f64, initial: f64, index: f64, working_age: f64) -> f64 {
    let target=(initial*index.max(0.).powf(0.7)).min(0.98*working_age);
    (current+(0.20*(target-current)).clamp(-0.005*working_age,0.005*working_age))
        .clamp(0.,0.98*working_age)
}
/// Freeze the finalized known opening, never a later simulated day.
pub fn initialize(w: &mut GenesisWorld) -> Result<(), String> {
    if w.config.economic_model_version!=MODEL || w.daily.clock.is_none() { return Ok(()); }
    if w.daily.clock.as_ref().unwrap().step != 0 {
        return Err("BIP-Anfangsabgleich nur vor der ersten Weltstunde erlaubt.".into());
    }
    let trade=w.finance.opening.regional_trade.as_ref().ok_or("Fehlender BIP-Anfangshandel.")?;
    let indices:HashMap<_,_>=w.finance.opening.countries.iter().enumerate()
        .map(|(i,c)|(c.country.as_str(),i)).collect();
    let mut opening=vec![BTreeMap::<String,f64>::new();indices.len()];
    let mut totals=BTreeMap::<String,(f64,f64)>::new();
    let mut banks=vec![0.;indices.len()];
    let mut rentals=vec![(0.,0.);indices.len()];
    for (j,row) in w.finance.market.companies.iter().enumerate() {
        let a=&row.asset;let i=indices[a.land.as_str()];let fx=currency(&w.finance.opening.countries[i].values);
        if a.branche=="Finanzen" { banks[i]+=a.revenue.max(0.)/fx;continue; }
        let Some(s)=&a.sales else {continue;};
        let realised=a.activity.as_ref().and_then(|a|a.realised.as_ref())
            .ok_or_else(||format!("Fehlende BIP-Anfangsproduktion: {}",row.ticker))?;
        for (g,q) in &realised.outputs {
            if !q.is_finite() || *q < 0. { return Err(format!("Ungültige BIP-Anfangsmenge: {} {g}",row.ticker)); }
            if g!="REAL" || w.finance.opening.property.is_none() {*opening[i].entry(g.clone()).or_default()+=q;}
        }
        if let Some(b)=s.outputs.get("REAL") { rentals[i].0+=s.reference_revenue*b.weight*value_share(s.reference_margin);rentals[i].1+=s.reference_revenue*b.weight; }
        for (g,q) in crate::regional_supply::company_potential(&w.finance,j,&trade.supply_units) {
            if g=="REAL" && w.finance.opening.property.is_some(){continue;}
            let Some(b)=s.outputs.get(&g) else {continue;};
            let q=q*crate::start_calibration::NORMAL_UTILIZATION;
            let value=s.reference_revenue*b.weight*q/b.quantity*value_share(s.reference_margin)/fx;
            let t=totals.entry(g).or_default();t.0+=q;t.1+=value;
        }
    }
    let units:BTreeMap<_,_>=totals.into_iter().filter_map(|(g,(q,v))|(q>0. && v>0.).then_some((g,v/q))).collect();
    let date=crate::daily::today(w);
    for i in 0..w.finance.opening.countries.len() {
        let row=&w.finance.opening.countries[i];let m=&row.values;
        let rental_units=crate::property::country(&w.finance,&row.country).map_or([0.;2],|p| {
            let share=if rentals[i].1>0.{rentals[i].0/rentals[i].1}else{1.};
            std::array::from_fn(|j|12.*p.markets[j].opening_rent*share/currency(m))
        });
        let rent=crate::property::country(&w.finance,&row.country).map_or(0.,|p|
            p.markets.iter().zip(rental_units).map(|(m,u)|m.occupied*u).sum());
        let a=m.activity.as_ref().unwrap();
        let goods=opening[i].iter().map(|(g,q)| q*units.get(g).copied().unwrap_or(0.)).sum::<f64>();
        let p=price(w,i);
        let public=crate::fiscal_policy::state(m).map_or(0.,|s|0.73*s.active.spending/p);
        let loans=a.banking.as_ref().map_or(0.,|b|b.loans());
        let bank_unit=if loans>0.{banks[i]/loans}else{0.};
        let private=goods+rent+loans/p*bank_unit;
        let target=m.bip_abs-public;
        let scale=target/private;
        if !p.is_finite() || p<=0. || !private.is_finite() || private<=0.
            || !target.is_finite() || target<=0. || !scale.is_finite() || scale<=0. {
            return Err(format!("Ungültige BIP-Anfangsbewertung: {}",row.country));
        }
        let employed=crate::households::budget(m).employed;
        let s=State {version:2,growth_driver:0.,inflation_driver:m.inflation,start:date.to_string(),initial_gdp:m.bip_abs,initial_employed:employed,
            units:units.clone(),rental_units,bank_unit,private_scale:scale,
            employed,real_gdp:m.bip_abs,today:None,last_closed:None,month:period(date),days:0,
            real_sum:0.,price_sum:0.,serial:0,months:VecDeque::new(),last_release:None,published:None};
        let m=&mut w.finance.opening.countries[i].values;
        m.expected_growth=0.;m.bip_prozent=0.;m.expected_inflation=s.inflation_driver;
        m.activity.as_mut().unwrap().aggregate_activity=Some(s);
    }
    w.finance.opening.global_macro.insert("global_gdp_growth".into(),0.);
    w.finance.opening.global_macro.insert("expected_global_growth".into(),0.);
    if let Some(h)=w.finance.opening.global_macro_history.get_mut("global_gdp_growth"){h.clear();}
    Ok(())
}
/// Called beside the existing actual production/sales observation. No price,
/// nominal revenue, profit, investment cash, or equity quote enters this sum.
pub fn observe(w: &mut GenesisWorld, date: NaiveDate) {
    if state(&w.finance.opening.countries[0].values).is_none(){return;}
    let indices:HashMap<_,_>=w.finance.opening.countries.iter().enumerate().map(|(i,c)|(c.country.as_str(),i)).collect();
    let mut output=vec![BTreeMap::<String,f64>::new();indices.len()];
    for row in &w.finance.market.companies {
        if row.asset.branche=="Finanzen" {continue;}
        if let Some(r)=row.asset.activity.as_ref().and_then(|a|a.realised.as_ref()) {
            for (g,q) in &r.outputs {if g!="REAL" || w.finance.opening.property.is_none(){*output[indices[row.asset.land.as_str()]].entry(g.clone()).or_default()+=q;}}
        }
    }
    let values:Vec<_>=w.finance.opening.countries.iter().enumerate().map(|(i,c)|{
        let m=&c.values;let a=m.activity.as_ref().unwrap();let s=state(m).unwrap();
        // Value goods when produced. Sales from inventory must not create output
        // twice, and unsold current production contributes to inventory investment.
        let goods=output[i].iter().map(|(g,q)| q*s.units.get(g).copied().unwrap_or(0.)).sum::<f64>();
        let rentals=crate::property::country(&w.finance,&c.country).map_or(0.,|p|
            p.markets.iter().zip(s.rental_units).map(|(m,u)|m.occupied*u).sum());
        let p=price(w,i);
        let bank=a.banking.as_ref().map_or(0.,|b|b.loans()/p*s.bank_unit);
        let public=crate::fiscal_policy::state(m).map_or(0.,|s|0.73*s.active.spending/p);
        (goods+rentals+bank)*s.private_scale+public
    }).collect();
    for (c,real_gdp) in w.finance.opening.countries.iter_mut().zip(values) {
        let s=c.values.activity.as_mut().unwrap().aggregate_activity.as_mut().unwrap();
        if s.today.as_ref().is_none_or(|t|t.date!=date.to_string()) {s.today=Some(Today{date:date.to_string(),real_gdp});}
    }
}
pub fn close_day(w: &mut GenesisWorld, date: NaiveDate) -> Result<(),String> {
    // W10 has just closed the old CPI and prepared tomorrow's CPI. Use the
    // price that actually belonged to this day, as W10's monthly mean does.
    let prices:Vec<_>=(0..w.finance.opening.countries.len()).map(|i|
        w.daily.prices.as_ref().filter(|s|s.last_closed.as_deref()==Some(&date.to_string()))
            .map_or_else(||price(w,i),|s|s.countries[i].previous_cpi/100.)).collect();
    for (c,p) in w.finance.opening.countries.iter_mut().zip(prices) {
        let working_age=c.values.bevoelkerung*0.65;
        let Some(s)=c.values.activity.as_mut().and_then(|a|a.aggregate_activity.as_mut()) else {continue;};
        if s.last_closed.as_deref()==Some(&date.to_string()){continue;}
        let t=s.today.as_ref().ok_or("Fehlende W37-Tagesleistung.")?;
        if t.date!=date.to_string() || s.month!=period(date)
            || s.last_closed.as_ref().is_some_and(|d|NaiveDate::parse_from_str(d,"%Y-%m-%d").ok().and_then(|d|d.succ_opt())!=Some(date)) {
            return Err("Nicht fortlaufender W37-Aktivitätstag.".into());
        }
        s.real_sum+=t.real_gdp;s.price_sum+=p;s.days+=1;s.last_closed=Some(date.to_string());
        if date.succ_opt().unwrap().month()!=date.month() {
            let real=s.real_sum/s.days as f64;let price=s.price_sum/s.days as f64;
            let serial=s.serial+1;let index=real/s.initial_gdp;
            let base=if serial>12 {s.months.iter().find(|m|m.serial==serial-12).ok_or("Fehlende W41-Vorjahresbasis.")?.real_gdp}
                else if serial>1 {s.months.back().ok_or("Fehlende W41-Vormonatsbasis.")?.real_gdp} else {0.};
            let growth=if base>0. {real/base-1.}else{0.};
            s.employed=employment_step(s.employed,s.initial_employed,index,working_age);
            s.real_gdp=real;
            s.months.push_back(Month{period:s.month.clone(),serial,days:s.days,index,real_gdp:real,
                nominal_gdp:real*price,price,growth,growth_base:base,
                basis:comparison_basis(serial).into(),
                employed:s.employed,working_age,unemployment:1.-s.employed/working_age});
            while s.months.len()>13{s.months.pop_front();}
            s.serial=serial;s.month=period(date.succ_opt().unwrap());s.days=0;s.real_sum=0.;s.price_sum=0.;
        }
    }
    Ok(())
}
pub fn publish(w: &mut GenesisWorld, i: usize, at: chrono::NaiveDateTime) -> Option<Month> {
    let local=at+chrono::Duration::minutes(crate::world_clock::offset(&w.finance.opening.countries[i].country) as i64);
    let period=crate::prices::previous_period(local.date());
    let at=at.format("%Y-%m-%dT%H:%M:%S").to_string();
    let m=&mut w.finance.opening.countries[i].values;
    let s=m.activity.as_mut()?.aggregate_activity.as_mut()?;
    if s.last_release.as_ref()==Some(&period){return None;}
    s.last_release=Some(period.clone());
    let measured=s.months.iter().find(|m|m.period==period)?.clone();
    if measured.serial>1 {
        let x=if measured.real_gdp>0. && measured.growth_base>0. {
            (measured.real_gdp.ln()-measured.growth_base.ln())*if measured.serial<=12{12.}else{1.}
        }else{0.};
        s.growth_driver=0.8*s.growth_driver+0.2*crate::stable_markets::saturate(x,0.15);
    }
    m.bip_abs=measured.nominal_gdp;m.bip_prozent=measured.growth;m.arbeitslosigkeit=measured.unemployment;
    s.published=Some(Published{at,measurement:measured.clone()});Some(measured)
}
pub fn basis(m: &CountryMacro) -> String {
    state(m).map_or(String::new(),|s|s.published.as_ref().map_or("Startannahme · noch kein abgeschlossener Meldemonat".into(),|p|
        format!("{} · {} · reales Wachstum; BIP-Größe nominal (CPI-Näherung)",p.measurement.period,p.measurement.basis)))
}
pub fn validate(w: &GenesisWorld) -> Result<(),String> {
    let required=w.config.economic_model_version==MODEL && w.daily.clock.is_some();
    let now=crate::world_clock::now(w);
    let positive=|v:f64|v.is_finite()&&v>0.;let nonnegative=|v:f64|v.is_finite()&&v>=0.;
    let near=|a:f64,b:f64|(a-b).abs()<=1e-9*a.abs().max(b.abs()).max(1.);
    for c in &w.finance.opening.countries {
        let Some(s)=state(&c.values) else {if required{return Err("Fehlendes W37-Aktivitätsmodell.".into());}continue;};
        let valid_date=|d:&str|NaiveDate::parse_from_str(d,"%Y-%m-%d").is_ok_and(|d|d<=now.date());
        let bad=s.version!=2 || !s.growth_driver.is_finite() || s.growth_driver.abs()>0.15 || !s.inflation_driver.is_finite() || s.inflation_driver.abs()>0.20 || !valid_date(&s.start) || !positive(s.initial_gdp)
            || ![s.initial_employed,s.bank_unit,s.private_scale,s.employed,s.real_gdp,s.real_sum,s.price_sum].into_iter().all(nonnegative)
            || !s.rental_units.into_iter().all(nonnegative) || s.units.is_empty() || !s.units.values().copied().all(positive)
            || s.days>31 || s.months.len()>13 || s.months.len()!=s.serial.min(13) as usize
            || NaiveDate::parse_from_str(&format!("{}-01",s.month),"%Y-%m-%d").is_err()
            || s.last_closed.as_ref().is_some_and(|d|!valid_date(d)||d<&s.start)
            || s.today.as_ref().is_some_and(|t|!valid_date(&t.date)||!nonnegative(t.real_gdp))
            || (s.days==0 && (s.real_sum!=0. || s.price_sum!=0.))
            || (s.days>0 && !positive(s.price_sum));
        if bad {return Err(format!("Ungültiger W37-Laufzustand: {}",c.country));}
        let start=NaiveDate::parse_from_str(&s.start,"%Y-%m-%d").unwrap();
        let current=NaiveDate::parse_from_str(&format!("{}-01",s.month),"%Y-%m-%d").unwrap();
        let serial=(current.year()-start.year()) as i64*12+current.month() as i64-start.month() as i64;
        let expected_days=s.last_closed.as_ref().map_or(0,|d|{
            let d=NaiveDate::parse_from_str(d,"%Y-%m-%d").unwrap();
            if d<current{0}else{(d-start.max(current)).num_days()+1}
        });
        if serial<0 || s.serial!=serial as u64 || expected_days!=s.days as i64
            || s.last_closed.as_ref().is_some_and(|d| {
                let d=NaiveDate::parse_from_str(d,"%Y-%m-%d").unwrap();
                period(d)!=s.month && period(d.succ_opt().unwrap())!=s.month
            }) {return Err("Ungültige W37-Monatskontinuität.".into());}
        for (i,m) in s.months.iter().enumerate() {
            let growth=if m.growth_base>0.{m.real_gdp/m.growth_base-1.}else{0.};
            if m.serial!=s.serial-s.months.len()as u64+1+i as u64 || m.days==0 || m.days>31
                || ![m.index,m.real_gdp,m.nominal_gdp,m.growth_base,m.employed].into_iter().all(nonnegative)
                || !positive(m.price) || !positive(m.working_age) || !m.growth.is_finite()
                || !near(m.index,m.real_gdp/s.initial_gdp) || !near(m.nominal_gdp,m.real_gdp*m.price)
                || !near(m.unemployment,1.-m.employed/m.working_age) || !(0.02-1e-12..=1.).contains(&m.unemployment)
                || !near(m.growth,growth) || m.basis!=comparison_basis(m.serial)
                || NaiveDate::parse_from_str(&format!("{}-01",m.period),"%Y-%m-%d").is_err() {
                return Err("Ungültiger W37-Monatsstand.".into());
            }
            let d=NaiveDate::parse_from_str(&format!("{}-01",m.period),"%Y-%m-%d").unwrap();
            if (d.year()-start.year()) as i64*12+d.month() as i64-start.month() as i64+1!=m.serial as i64 {
                return Err("Ungültige W37-Messperiode.".into());
            }
        }
        if let Some(last)=s.months.back(){if !near(last.real_gdp,s.real_gdp)||!near(last.employed,s.employed){return Err("Inkonsistenter W37-Abschluss.".into());}}
        if let Some(p)=&s.published {
            if crate::releases::parse(&p.at).is_err() || crate::releases::parse(&p.at).unwrap()>now
                || !s.months.iter().any(|m|m==&p.measurement) || s.last_release.as_ref()!=Some(&p.measurement.period)
                || !near(c.values.bip_abs,p.measurement.nominal_gdp) || !near(c.values.bip_prozent,p.measurement.growth)
                || !near(c.values.arbeitslosigkeit,p.measurement.unemployment) {return Err("Ungültige W37-Veröffentlichung.".into());}
        }
        if let Some(last)=&s.last_release {
            let local=now+chrono::Duration::minutes(crate::world_clock::offset(&c.country) as i64);
            if NaiveDate::parse_from_str(&format!("{last}-01"),"%Y-%m-%d").is_err()
                || last>&crate::prices::previous_period(local.date()) {return Err("Ungültige W37-Meldefrist.".into());}
        }
    }
    Ok(())
}

pub fn comparison_basis(serial:u64)->&'static str {
    if serial<2 {"erste Messung · noch kein Vergleich"} else if serial<=12 {"Vormonat"} else {"Vorjahresmonat"}
}
pub fn period_serial(m:&CountryMacro,period:&str)->Option<u64> {
    let s=state(m)?;
    let start=NaiveDate::parse_from_str(&s.start,"%Y-%m-%d").ok()?;
    let d=NaiveDate::parse_from_str(&format!("{period}-01"),"%Y-%m-%d").ok()?;
    let n=(d.year()-start.year()) as i64*12+d.month() as i64-start.month() as i64+1;
    (n>0).then_some(n as u64)
}
