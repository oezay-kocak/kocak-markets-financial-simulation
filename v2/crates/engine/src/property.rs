//! W28: two national pools, statistical credit exposure, no buildings/payments.
use crate::{finance_opening::FinanceOpening, world_start::GenesisWorld};
use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

pub const MORTGAGE_SHARE: f64 = 0.70;
pub const RENT_COST_SHARE: f64 = 0.25; // part of existing 20% fixed operating cost
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Construction {
    pub pipeline: [f64; 6],
    pub supply: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BuildFlow {
    pub deferred: f64,
    pub completed: f64,
    pub rental_before: f64,
    pub rental_after: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Market {
    pub stock: f64,
    pub demand: f64,
    pub occupied: f64,
    pub rent: f64,
    pub price: f64,
    pub opening_rent: f64,
    pub opening_price: f64,
    pub opening_demand: f64,
    pub units_per_capacity: f64,
    pub budget: f64,
    pub completions: f64,
    pub construction: f64,
}
impl Market {
    pub fn vacancy(&self) -> f64 { (1. - self.occupied / self.stock).clamp(0., 1.) }
    pub fn income(&self) -> f64 { self.occupied * self.rent }
    pub fn yield_rate(&self) -> f64 { 12. * self.rent * (1. - self.vacancy()) / self.price }
    fn occupy(&mut self) { self.occupied = self.stock.min(self.demand).min(self.budget / self.rent).max(0.); }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub period: String,
    pub at: String,
    pub markets: [Market; 2],
    pub mortgages: f64,
    pub mortgage_lgd: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Country {
    pub country: String,
    pub population: f64,
    pub real_income: f64,
    pub real_activity: f64,
    pub markets: [Market; 2],
    pub activity_sum: f64,
    pub activity_days: u32,
    pub recent_prices: VecDeque<f64>,
    pub mortgage_lgd: f64,
    pub rental_scale: [f64; 2],
    pub business_scale: f64,
    pub completed: Option<Snapshot>,
    pub public: Snapshot,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub start: String,
    pub day: Option<String>,
    pub funding_date: Option<String>,
    pub countries: Vec<Country>,
    pub publications: Vec<(String, Snapshot)>,
}
fn housing_weight() -> f64 {
    crate::households::basket().iter().find(|(c,_)|c=="REAL").map_or(0.,|(_,v)|*v)
}
fn business_budget(f: &FinanceOpening, land: &str) -> f64 {
    let wage=f.opening.countries.iter().find(|c|c.country==land).and_then(|c|c.values.activity.as_ref())
        .and_then(|a|a.households.as_ref()).map_or(1.,|h|h.net_income);
    f.market.companies.iter().filter(|r|r.asset.land==land && r.asset.branche!="Finanzen")
        .map(|r| {let a=&r.asset; let s=a.sales.as_ref();
            s.map_or(a.revenue*(1.-a.fcf_margin)*0.2/12.,|s|s.reference_revenue*(1.-s.reference_margin)*0.2/12.*wage/s.wage) * RENT_COST_SHARE
        }).sum()
}
fn activity(f: &FinanceOpening, land: &str) -> f64 {
    // Fixed monetary anchors turn actual heterogeneous quantities into a real
    // activity measure; current quotes/FX cannot manufacture floor demand.
    f.market.companies.iter().filter(|r|r.asset.land==land).map(|r| {
        let a=&r.asset;
        match (&a.sales, a.activity.as_ref().and_then(|a|a.realised.as_ref())) {
            (Some(s),Some(p)) => s.outputs.iter().filter(|(g,_)|g.as_str()!="REAL")
                .map(|(g,b)|s.reference_revenue*b.weight*p.outputs.get(g).copied().unwrap_or(0.)/b.quantity).sum(),
            _ => a.revenue.max(0.)
        }
    }).sum::<f64>().max(0.)
}
pub fn initialize(w: &mut GenesisWorld) {
    if !matches!(w.config.economic_model_version.as_str(),"aggregate-property-v1"|"cash-mergers-v1"|"resource-reserves-v1"|"aggregate-energy-v1"|"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1") || w.daily.clock.is_none() || w.finance.opening.funded_companies.is_none() { return; }
    let date=crate::daily::today(w).to_string();
    let f=&mut w.finance;
    let mut countries=vec![];
    for c in &f.opening.countries {
        let m=&c.values;
        let h=m.activity.as_ref().unwrap().households.as_ref().unwrap();
        let b=crate::households::budget(m);
        let budgets=[b.consumption*housing_weight(),business_budget(f,&c.country)];
        let cap:f64=f.market.companies.iter().filter(|r|r.asset.land==c.country)
            .map(|r| rental_capacity(&r.asset)).sum();
        let listed:f64=f.market.companies.iter().filter(|r|r.asset.land==c.country)
            .map(|r|r.asset.revenue*real_share(&r.asset)/12.*0.85*0.85).sum();
        let total=budgets.iter().sum::<f64>();
        let fraction=if cap>0. && total>0. {(listed/total).clamp(0.,1.)} else {0.};
        let rate=m.activity.as_ref().unwrap().banking.as_ref().and_then(|s|s.banks.first()).map_or(m.zins+0.02,|b|b.household_rate);
        let markets=std::array::from_fn(|i| {
            let vacancy=0.03+0.04*crate::companies::stable_unit_interval(&format!("w28:{}:{}:{i}",w.config.seed,c.country));
            // Keep the existing REAL quantity scale; these are abstract service
            // units, never square metres or individual homes.
            let housing=m.activity.as_ref().unwrap().regional_demand.get("REAL").copied().unwrap_or(1.).max(1e-9);
            let demand=if i==0 {housing} else {housing*(budgets[1]/budgets[0].max(1e-12)).max(1e-3)};
            let rent=(budgets[i]/demand.max(1e-12)).max(1e-12);
            let stock=demand/(1.-vacancy);
            let price=12.*rent*(1.-vacancy)/(rate+0.02).max(0.02);
            Market {stock,demand,occupied:demand,rent,price,opening_rent:rent,opening_price:price,opening_demand:demand,
                units_per_capacity:if cap>0. {(stock*fraction/cap).max(1e-12)}else{stock/m.bevoelkerung.max(1.)},budget:budgets[i],completions:0.,construction:0.}
        });
        let mortgages=m.activity.as_ref().unwrap().banking.as_ref().map_or(0.,|s|s.banks.iter().map(|b|b.household_loans*MORTGAGE_SHARE).sum());
        let public=Snapshot {period:"Anfangsbestand".into(),at:format!("{date}T00:00:00"),markets:markets.clone(),mortgages,mortgage_lgd:0.6};
        countries.push(Country {country:c.country.clone(),population:m.bevoelkerung,real_income:crate::households::net_income(m)/h.price_factor,
            real_activity:activity(f,&c.country).max(1e-12),markets,activity_sum:0.,activity_days:0,recent_prices:VecDeque::new(),
            mortgage_lgd:0.6,rental_scale:[1.;2],business_scale:1.,completed:None,public});
    }
    // Close the opening commercial budget algebraically. Its fixed-cost share
    // includes landlords themselves; do not iterate or count this twice.
    for c in &mut countries {
        let mut other=0.;let mut housing=0.;let mut commercial=0.;
        for row in f.market.companies.iter().filter(|r|r.asset.land==c.country) {
            if let Some(s)=&row.asset.sales {
                let real=s.outputs.get("REAL").map_or(0.,|a|a.weight);
                other+=s.reference_revenue*(1.-real)*(1.-s.reference_margin)*0.20*RENT_COST_SHARE/12.;
                let k=rental_capacity(&row.asset)*(1.-s.reference_margin)*0.20*RENT_COST_SHARE;
                housing+=k*c.markets[0].units_per_capacity*c.markets[0].rent;
                commercial+=k*c.markets[1].units_per_capacity/c.markets[1].demand;
            }
        }
        let m=&mut c.markets[1];let budget=(other+housing)/(1.-commercial).max(1e-12);
        let rent=(budget/m.demand).max(1e-12);m.price*=rent/m.rent;m.rent=rent;m.opening_rent=rent;m.opening_price=m.price;m.budget=budget;m.occupy();
        c.public.markets=c.markets.clone();
    }
    f.opening.property=Some(State {version:1,start:date,day:None,funding_date:None,countries,publications:vec![]});
    let units:BTreeMap<_,(f64,f64)>=f.opening.property.as_ref().unwrap().countries.iter().map(|c|(c.country.clone(),(c.markets.iter().map(|m|m.units_per_capacity).sum(),c.markets.iter().map(|m|m.units_per_capacity*m.rent).sum()))).collect();
    for row in &mut f.market.companies { let share=real_share(&row.asset); if share>0. {
        if let Some(s)=&mut row.asset.funded {s.property=Some(Construction {pipeline:[0.;6],supply:1.});}
        let (units,rent)=units[&row.asset.land];anchor_lease(&mut row.asset,units,rent);
    }}
}
fn anchor_lease(a:&mut crate::companies::Company,units:f64,rent:f64) {
    let capacity=rental_capacity(a);
    let Some(s)=&mut a.sales else{return};
    let old=s.reference_revenue;let real=s.outputs.get("REAL").map_or(0.,|a|a.weight)*old;
    let rental=(capacity*rent*12.).max(1e-12);
    let total=(old-real+rental).max(1e-12);
    for (g,anchor) in &mut s.outputs {anchor.weight=if g=="REAL"{rental/total}else{anchor.weight*old/total};if g=="REAL"{anchor.quantity=(capacity*units).max(1e-12);}}
    s.reference_revenue=total;
}
pub fn real_share(a:&crate::companies::Company)->f64 {
    a.production.output_mix.0.iter().find(|(g,_)|g=="REAL").map_or(0.,|(_,q)|*q)
}
pub fn rental_capacity(a:&crate::companies::Company)->f64 {a.production.production_capacity*real_share(a)}
/// Only the REAL expansion is held back. Maintenance, research, borrowing costs
/// and the one existing W12 debit retain their meanings.
pub fn settle_build(s:&mut Construction,k:f64,share:f64,maintenance:f64,expansion:f64,unit:f64)->BuildFlow {
    let completed=s.pipeline[0]*s.supply;
    let old=s.pipeline;
    for i in 0..6 {s.pipeline[i]=old[i]*(1.-s.supply)+if i<5 {old[i+1]*s.supply}else{0.};}
    let deferred=expansion/unit*share;
    s.pipeline[5]+=deferred;
    BuildFlow {deferred,completed,rental_before:k*share,
        rental_after:(k*(1.-crate::funded_companies::WEAR)+maintenance/unit)*share+completed}
}
pub fn country<'a>(f:&'a FinanceOpening,land:&str)->Option<&'a Country> {
    f.opening.property.as_ref()?.countries.iter().find(|c|c.country==land)
}
pub fn bank_lgd(f:&FinanceOpening,land:&str)->f64 {country(f,land).map_or(0.6,|c|c.mortgage_lgd)}
pub fn household_loss_severity(lgd:f64)->f64 {(1.-MORTGAGE_SHARE)*0.6+MORTGAGE_SHARE*lgd}
/// Apply completed W12 receipts once. New listings transfer existing pool
/// operation; merely appearing in the company catalog creates no national stock.
pub fn capture_funding(f:&mut FinanceOpening,date:NaiveDate) {
    let day=date.to_string();
    if f.opening.property.as_ref().is_none_or(|s|s.funding_date.as_deref()==Some(&day)){return;}
    let mut changes=BTreeMap::<String,(f64,f64,f64)>::new();
    for r in &f.market.companies {
        let Some(s)=&r.asset.funded else{continue};
        let Some(p)=&s.property else{continue};
        let e=changes.entry(r.asset.land.clone()).or_default(); e.2+=p.pipeline.iter().sum::<f64>();
        if let Some(m)=s.last.as_ref().filter(|m|m.date==day) {if let Some(b)=&m.property {
            e.0+=b.rental_after-b.rental_before; e.1+=b.completed;
        }}
    }
    let s=f.opening.property.as_mut().unwrap();
    for c in &mut s.countries { let (change,done,pending)=changes.get(&c.country).copied().unwrap_or_default();
        for m in &mut c.markets {m.stock=(m.stock+(change*m.units_per_capacity).max(-m.stock*crate::funded_companies::WEAR)).max(1e-12);
            m.completions+=done*m.units_per_capacity;m.construction=pending*m.units_per_capacity;m.occupy();}
    }
    s.funding_date=Some(day);
}
/// One existing REAL service pool. National supply includes the aggregated
/// unlisted remainder; construction materials continue through ordinary trade.
pub fn pools(f:&FinanceOpening,land:&str)->Option<(f64,f64)> {
    let c=country(f,land)?;
    Some((c.markets.iter().map(|m|m.stock).sum(),c.markets.iter().map(|m|m.demand.min(m.budget/m.rent)).sum()))
}
pub fn rent_factor(f:&FinanceOpening,land:&str)->Option<f64> {country(f,land).map(|c|c.markets[0].rent/c.markets[0].opening_rent)}
pub fn price_index(f:&FinanceOpening)->Option<f64> {
    let s=f.opening.property.as_ref()?;
    let weight=s.countries.iter().map(|c|c.population).sum::<f64>();
    Some(100.*s.countries.iter().map(|c|c.population*c.markets[0].rent/c.markets[0].opening_rent).sum::<f64>()/weight)
}
pub fn utilization(f:&FinanceOpening,land:&str)->Option<f64> {
    let c=country(f,land)?;
    Some(c.markets.iter().map(|m|m.units_per_capacity*(1.-m.vacancy())).sum::<f64>()/c.markets.iter().map(|m|m.units_per_capacity).sum::<f64>())
}
pub fn housing_fulfilment(f:&FinanceOpening,land:&str)->Option<f64> {let m=&country(f,land)?.markets[0];Some(if m.budget>0. {(m.income()/m.budget).clamp(0.,1.)}else{0.})}
pub fn rental_income(f:&FinanceOpening,a:&crate::companies::Company)->Option<f64> {
    let c=country(f,&a.land)?;
    Some(c.markets.iter().enumerate().map(|(i,m)|rental_capacity(a)*m.units_per_capacity*c.rental_scale[i]*(1.-m.vacancy())*m.rent).sum())
}
pub fn prepare(f:&mut FinanceOpening,date:NaiveDate) {
    if f.opening.property.is_none(){return;}
    capture_funding(f,date);
    let caps:BTreeMap<_,f64>=f.market.companies.iter().fold(BTreeMap::new(),|mut v,r|{*v.entry(r.asset.land.clone()).or_default()+=rental_capacity(&r.asset);v});
    let budgets:Vec<_>=f.opening.countries.iter().map(|c|[crate::households::budget(&c.values).consumption*housing_weight(),business_budget(f,&c.country)]).collect();
    let s=f.opening.property.as_mut().unwrap();
    for (c,budgets) in s.countries.iter_mut().zip(budgets) {
        let cap=caps.get(&c.country).copied().unwrap_or(0.);
        for (m,budget) in c.markets.iter_mut().zip(budgets) {m.budget=budget;m.occupy();}
        for (i,m) in c.markets.iter().enumerate(){c.rental_scale[i]=if cap*m.units_per_capacity>0. {(m.stock/(cap*m.units_per_capacity)).min(1.)}else{1.};}
        c.business_scale=if c.markets[1].budget>0. {(c.markets[1].income()/c.markets[1].budget).clamp(0.,1.)}else{0.};
    }
    // Missing materials slow the existing paid pipeline; they do not create
    // new orders or a second cash charge when construction resumes.
    let coverage:BTreeMap<_,f64>=f.opening.countries.iter().map(|c| {
        let a=c.values.activity.as_ref().unwrap();
        let v=[("BLD",0.30),("CEM",0.25),("STL",0.20),("GLS",0.15),("WOOD",0.10)].iter()
            .map(|(g,w)|w*(1.-a.regional_shortage.get(*g).copied().unwrap_or(0.)).clamp(0.,1.)).sum();(c.country.clone(),v)
    }).collect();
    let units:BTreeMap<_,(f64,f64)>=f.opening.property.as_ref().unwrap().countries.iter().map(|c|(c.country.clone(),(c.markets.iter().map(|m|m.units_per_capacity).sum(),c.markets.iter().map(|m|m.units_per_capacity*m.rent).sum()))).collect();
    for r in &mut f.market.companies { let real=real_share(&r.asset);let mut created=false;if let Some(s)=&mut r.asset.funded {
        if real>0. && s.property.is_none(){s.property=Some(Construction {pipeline:[0.;6],supply:1.});
            created=true;
        }
        if let Some(p)=&mut s.property {p.supply=coverage[&r.asset.land];}
    }if created{let (u,rent)=units[&r.asset.land];anchor_lease(&mut r.asset,u,rent);}}
}
pub fn market_step(m:&mut Market,target:f64,budget:f64,rate:f64) {
    m.budget=budget.max(0.);m.demand+=(target.max(0.)-m.demand)*0.20;m.occupy();
    let affordability=if m.demand*m.rent>0. {(m.budget/(m.demand*m.rent)).max(1e-12).ln()}else{0.};
    m.rent*=1.+(0.20*(0.05-m.vacancy())+0.05*affordability).clamp(-0.01,0.01);
    m.occupy();
    let target_price=12.*m.rent*(1.-m.vacancy())/(rate+0.02).max(0.02);
    m.price*=1.+(0.10*(target_price/m.price-1.)).clamp(-0.02,0.02);
}
pub fn close_day(w:&mut GenesisWorld,date:NaiveDate)->Result<(),String> {
    let Some(state)=&w.finance.opening.property else{return Ok(())};
    if state.day.as_deref().is_some_and(|d| d>=date.to_string().as_str()){return Err("Immobilientag bereits erfasst.".into());}
    let inputs:Vec<_>=w.finance.opening.countries.iter().map(|c|{
        let m=&c.values;let h=m.activity.as_ref().unwrap().households.as_ref().unwrap();let s=m.activity.as_ref().unwrap().banking.as_ref().unwrap();
        let loans=s.banks.iter().map(|b|b.household_loans).sum::<f64>();
        let rate=if loans>0. {s.banks.iter().map(|b|b.household_loans*b.household_rate).sum::<f64>()/loans}else{m.zins+0.02};
        (m.bevoelkerung,crate::households::net_income(m)/h.price_factor,activity(&w.finance,&c.country),crate::households::budget(m).consumption*housing_weight(),business_budget(&w.finance,&c.country),rate,loans)
    }).collect();
    let next=date+Duration::days(1);
    let first=state.day.is_none();
    let state=w.finance.opening.property.as_mut().unwrap();
    for (c,(pop,income,act,hbudget,cbudget,rate,loans)) in state.countries.iter_mut().zip(inputs) {
        if first {c.real_activity=act.max(1e-12);}
        c.activity_sum+=act;c.activity_days+=1;
        if next.month()!=date.month(){
            let activity=c.activity_sum/c.activity_days as f64;
            let housing=c.markets[0].opening_demand*(pop/c.population)*(income/c.real_income).max(0.).powf(0.20);
            let commercial=c.markets[1].opening_demand*activity/c.real_activity;
            market_step(&mut c.markets[0],housing,hbudget,rate);
            market_step(&mut c.markets[1],commercial,cbudget,rate);
            let peak=c.recent_prices.iter().copied().reduce(f64::max).unwrap_or(c.markets[0].opening_price);
            c.mortgage_lgd=(0.6+0.9*(1.-c.markets[0].price/peak).max(0.)).clamp(0.6,0.9);
            c.recent_prices.push_back(c.markets[0].price);while c.recent_prices.len()>12{c.recent_prices.pop_front();}
            c.completed=Some(Snapshot {period:date.format("%Y-%m").to_string(),at:String::new(),markets:c.markets.clone(),mortgages:loans*MORTGAGE_SHARE,mortgage_lgd:c.mortgage_lgd});
            for m in &mut c.markets{m.completions=0.;}
            c.activity_sum=0.;c.activity_days=0;
        }
    }
    state.day=Some(date.to_string());Ok(())
}
pub fn publish(w:&mut GenesisWorld,index:usize,period:&str,at:&str) {
    let Some(s)=&mut w.finance.opening.property else{return};
    let c=&mut s.countries[index];
    let Some(p)=c.completed.as_ref().filter(|p|p.period==period && c.public.period!=p.period)else{return};
    let mut p=p.clone();p.at=at.into();c.public=p.clone();s.publications.push((c.country.clone(),p));
}
pub fn view(w:&GenesisWorld,land:&str)->serde_json::Value {
    country(&w.finance,land).map_or(serde_json::Value::Null,|c|serde_json::to_value(&c.public).unwrap())
}
pub fn validate(w:&GenesisWorld)->Result<(),String> {
    let required=matches!(w.config.economic_model_version.as_str(),"aggregate-property-v1"|"cash-mergers-v1"|"resource-reserves-v1"|"aggregate-energy-v1"|"financial-distress-v1"|"sovereign-restructuring-v1"|"bank-resolution-v1"|"aggregate-fiscal-policy-v1"|"coherent-commodity-signals-v1"|"fund-total-return-v1"|"coherent-producer-news-v1"|"funded-capacity-response-v1"|"coherent-commodity-level-v1"|"coherent-activity-start-v1"|"coherent-fx-signals-v1"|"fx-real-yield-valuation-v1") && (w.config.country_catalog_version==1 || w.finance.market.companies.iter().any(|r|r.asset.funded.as_ref().is_some_and(|s|s.property.is_some())));
    let Some(s)=&w.finance.opening.property else {return if required{Err("Fehlender Immobilienmarkt.".into())}else{Ok(())}};
    let bad=||"Ungültiger aggregierter Immobilienmarkt.".to_string();
    if s.version!=1||s.countries.len()!=w.finance.opening.countries.len()||s.publications.len()>s.countries.len()*13{return Err(bad());}
    if NaiveDate::parse_from_str(&s.start,"%Y-%m-%d").map_or(true,|d|d>crate::daily::today(w)) || s.day.as_ref().is_some_and(|d|NaiveDate::parse_from_str(d,"%Y-%m-%d").map_or(true,|d|d>crate::daily::today(w))) || s.funding_date.as_ref().is_some_and(|d|NaiveDate::parse_from_str(d,"%Y-%m-%d").map_or(true,|d|d>crate::daily::today(w))) {return Err(bad());}
    let now=crate::world_clock::now(w);
    for (c,original) in s.countries.iter().zip(&w.finance.opening.countries){
        if c.country!=original.country || ![c.population,c.real_income,c.real_activity].iter().all(|v|v.is_finite()&&*v>0.)
            || !c.activity_sum.is_finite()||c.activity_sum<0.||c.activity_days>31||c.recent_prices.len()>12
            || !(0.6..=0.9).contains(&c.mortgage_lgd)||!c.rental_scale.iter().all(|v|v.is_finite()&&(0.0..=1.).contains(v))
            || !c.business_scale.is_finite()||!(0.0..=1.).contains(&c.business_scale){return Err(bad());}
        for markets in std::iter::once(&c.markets).chain(std::iter::once(&c.public.markets)).chain(c.completed.iter().map(|p|&p.markets)) {
            for m in markets {
                if ![m.stock,m.rent,m.price,m.opening_rent,m.opening_price,m.opening_demand,m.units_per_capacity].iter().all(|v|v.is_finite()&&*v>0.)
                    || ![m.demand,m.occupied,m.budget,m.completions,m.construction].iter().all(|v|v.is_finite()&&*v>=0.)
                    || m.occupied>m.stock*(1.+1e-10)||m.occupied>m.demand*(1.+1e-10)||m.income()>m.budget*(1.+1e-10)+1e-7{return Err(bad());}
            }
        }
        for p in std::iter::once(&c.public).chain(c.completed.iter()) {if !p.mortgages.is_finite() || p.mortgages<0. || !p.mortgage_lgd.is_finite() || !(0.6..=0.9).contains(&p.mortgage_lgd) {return Err(bad());}}
        if crate::releases::parse(&c.public.at).map_or(true,|at|at>now)||!c.public.mortgages.is_finite()||c.public.mortgages<0.||c.recent_prices.iter().any(|v|!v.is_finite()||*v<=0.){return Err(format!("{} Termin/Preise {}",bad(),c.country));}
    }
    for r in &w.finance.market.companies {if real_share(&r.asset)>0. && r.asset.funded.as_ref().is_none_or(|s|s.property.is_none()){return Err(bad());}if let Some(s)=r.asset.funded.as_ref().and_then(|s|s.property.as_ref()) {
        if s.pipeline.iter().any(|v|!v.is_finite()||*v<0.)||!s.supply.is_finite()||!(0.0..=1.).contains(&s.supply){return Err(bad());}
    }}
    Ok(())
}
