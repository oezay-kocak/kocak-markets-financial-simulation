//! W66: bounded aggregate 170-country opening; no person, contract or building model.
use crate::{companies::{self,ListedCompany},countries,finance_opening::FinanceOpening,
    heterogeneous::{stream,triangular},market_opening,opening::{self,CountryOpening,CountryMacro},
    python_random::PythonRandom,real_state::CountryActivity,world_config::{WorldGenerationConfig,WorldMode}};
use serde::{Serialize,Deserialize};
use std::collections::HashSet;

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CountryRoot {
    pub country:String, pub population:f64, pub wealth:f64, pub economy:f64,
    pub company_count:usize, pub listed_capital:f64, pub sectors:Vec<(String,f64)>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldStart {
    pub version:u32,pub seed:i64,pub homogeneous:bool,pub roots:Vec<CountryRoot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deposit_reference: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) market_liquidity: Option<crate::macro_daily::MarketLiquidity>,
}
pub fn weighted(rng:&mut PythonRandom,weights:&[f64])->usize {
    let total=weights.iter().sum::<f64>();let mut mark=rng.random()*total;
    for (i,w) in weights.iter().enumerate(){mark-=w;if mark<0.0{return i;}}
    weights.len()-1
}
pub fn roots(seed:i64,homogeneous:bool)->WorldStart {
    let sectors=&companies::catalog().sectors;
    let roots=countries::real_countries().iter().map(|c|{
        let mut p=stream(&format!("w01:1:{seed}:{}:population",c.iso));
        let population=(c.reference_population*triangular(&mut p,0.25,1.75,1.0)).round().max(1.0);
        let mut r=stream(&format!("w01:1:{seed}:{}:economy",c.iso));
        let wealth=if homogeneous{1.0}else{r.uniform(0.25_f64.ln(),4.0_f64.ln()).exp()};
        let economy=population/20_000_000.0*wealth;
        let mut weights:Vec<f64>=sectors.iter().map(|s|{
            let v=(if homogeneous{1.0}else{r.uniform(0.5,1.5)})*crate::start_calibration::sector_weight(s);
            v*if matches!(s.as_str(),"Öl und Gas"|"Edelmetallförderer"|"Landwirtschaft"){
                (c.land_area/100_000.0).powf(0.25).clamp(0.25,2.0)
            }else{1.0}
        }).collect();
        if !homogeneous{
            let a=weighted(&mut r,&weights);let mut eligible=weights.clone();eligible[a]=0.0;
            let b=weighted(&mut r,&eligible);weights[a]*=r.uniform(3.0,6.0);weights[b]*=r.uniform(3.0,6.0);
        }
        let total=weights.iter().sum::<f64>();for w in &mut weights{*w/=total;}
        let factor=if homogeneous{1.0}else{r.uniform(0.6,1.6)};
        let company_count=24+(16.0*economy.powf(0.45)*factor).round() as usize;
        let listed_capital=64_000_000_000.0*economy*if homogeneous{1.0}else{r.uniform(0.6,1.5)};
        CountryRoot{country:c.name.clone(),population,wealth,economy,company_count,listed_capital,
            sectors:sectors.iter().cloned().zip(weights).collect()}
    }).collect();
    WorldStart{version:3,seed,homogeneous,roots,deposit_reference:None,market_liquidity:None}
}
pub fn enabled(f:&FinanceOpening)->bool{f.opening.worldstart.is_some()}
pub fn population_floor(f:&FinanceOpening)->f64{if enabled(f){1.0}else{2_000_000.0}}
pub fn distance_weight(a:&str,b:&str)->f64{
    if a==b{return 0.0;}
    if countries::w04_reference(){
        let (Some(a),Some(b))=(countries::reference(a),countries::reference(b))else{return 1.0;};
        let (p,q)=(a.latitude.to_radians(),b.latitude.to_radians());
        let h=((q-p)/2.0).sin().powi(2)+p.cos()*q.cos()*((b.longitude-a.longitude).to_radians()/2.0).sin().powi(2);
        let d=12_742.0*h.clamp(0.0,1.0).sqrt().asin();return 1.0/(1.0+d/3000.0);
    }
    let (Some(i),Some(j))=(countries::reference_index(a),countries::reference_index(b))else{return 1.0;};
    // Only immutable catalogue geometry; no economic or world state is cached.
    static WEIGHTS:std::sync::OnceLock<Vec<f64>>=std::sync::OnceLock::new();
    let refs=countries::real_countries();
    WEIGHTS.get_or_init(||refs.iter().flat_map(|a|refs.iter().map(move|b|{
        if a.name==b.name{return 0.0;}
        let (p,q)=(a.latitude.to_radians(),b.latitude.to_radians());
        let h=((q-p)/2.0).sin().powi(2)+p.cos()*q.cos()*((b.longitude-a.longitude).to_radians()/2.0).sin().powi(2);
        let d=12_742.0*h.clamp(0.0,1.0).sqrt().asin();1.0/(1.0+d/3000.0)
    })).collect())[i*refs.len()+j]
}
fn production_budget(e:f64,sector:&str,weight:f64)->f64{
    let p=companies::catalog().profiles.get(sector).copied().unwrap_or(companies::catalog().default_profile);
    let reference=((1_000_000_000.0/p.ps).sqrt()/95.0*(1.0+p.fcf_margin.clamp(-0.35,0.45))).max(12.0);
    4.0*reference*e*weight*16.0
}
pub fn target_capacity(c:&ListedCompany)->f64{
    if let Some(k)=c.asset.production.capacity_per_revenue{(c.asset.revenue.max(0.0)*k).max(1e-9)}
    else{(c.asset.revenue.max(1.0).sqrt()/95.0*(1.0+c.asset.fcf_margin.clamp(-0.35,0.45))).max(12.0)}
}
pub fn capacity_floor(c:&ListedCompany)->f64{if c.asset.production.capacity_per_revenue.is_some(){1e-9}else{8.0}}
pub fn restrict_coastal_output(country:&str,sector:&str,p:&mut companies::ProductionAssignment){
    if p.capacity_per_revenue.is_none()||countries::reference(country).is_none_or(|r|r.coastal){return;}
    p.output_mix.0.retain(|(s,_)|s!="FISH");
    if p.output_mix.0.is_empty(){if let Some(s)=companies::catalog().sector_outputs[sector].iter().find(|s|*s!="FISH"){p.output_mix.0.push((s.clone(),1.0));}}
    let total:f64=p.output_mix.0.iter().map(|(_,w)|w).sum();
    if total>0.0{for (_,w)in &mut p.output_mix.0{*w/=total;}}
    if let Some((code,_))=p.output_mix.0.iter().max_by(|a,b|a.1.total_cmp(&b.1)){
        p.specialization=code.clone();p.specialization_name=companies::catalog().output_names.get(code).cloned().unwrap_or_else(||code.clone());
        p.production_role=if companies::catalog().commodity_codes.contains(code){"extractor"}else{"processor"}.into();
    }
}
pub fn initialize(config:&WorldGenerationConfig,rng:&mut PythonRandom)->FinanceOpening{
    let state=roots(config.seed,config.mode==WorldMode::Genesis);
    let mut opening=opening::initialize_opening_stocks();
    opening.countries=state.roots.iter().map(|r|{
        let mut values=CountryMacro::from_roots(5000.0*r.economy,r.population);
        values.balance_sheet=values.bip_abs*0.2;
        let mut a=CountryActivity::new(&r.country);
        a.economic_profile.sector_focus=companies::OutputMix(r.sectors.iter().map(|(s,w)|(s.clone(),w*16.0)).collect());
        a.economic_profile.product_focus=companies::OutputMix(vec![]);
        values.activity=Some(a.into());CountryOpening{country:r.country.clone(),values}
    }).collect();
    opening.currencies=countries::definitions(1).iter().map(|c|opening::CurrencyOpening{key:c.name.into(),symbol:c.symbol.into()})
        .chain(std::iter::once(opening::CurrencyOpening{key:"GD".into(),symbol:"GD".into()})).collect();
    opening.waehrungen_staerke=opening.currencies.iter().map(|c|(c.key.clone(),1.0)).collect();
    opening.player.forex_depot=opening.currencies.iter().map(|c|(c.key.clone(),if c.key=="GD"{25_000.0}else{0.0})).collect();
    opening.player.kredite=opening.currencies.iter().map(|c|(c.key.clone(),0.0)).collect();
    opening.forex_history=opening.currencies.iter().flat_map(|a|opening.currencies.iter().filter(move|b|a.key!=b.key)
        .map(move|b|opening::ForexHistory{pair:format!("{}/{}",a.key,b.key),points:vec![]})).collect();
    opening.macro_history=opening::initial_macro_history(&opening.countries);
    let gdp:f64=opening.countries.iter().map(|c|c.values.bip_abs).sum();
    for key in ["global_m2","rrp","tga"]{if let Some(v)=opening.global_macro.get_mut(key){*v*=gdp/100_000.0;}}
    let mut names=HashSet::new();let mut tickers=HashSet::new();let mut companies=vec![];
    for r in &state.roots{
        let mut cr=stream(&format!("w01:1:{}:{}:companies",config.seed,r.country));
        let weights:Vec<_>=r.sectors.iter().map(|(_,w)|*w).collect();
        let bank=r.sectors.iter().position(|(s,_)|s=="Finanzen").unwrap();
        let focus=r.sectors.iter().enumerate().filter(|(i,_)|*i!=bank).max_by(|a,b|a.1.1.total_cmp(&b.1.1)).unwrap().0;
        // The economic allocation determines the represented sector budgets.
        // Extra listings split those budgets; they must not change the country's
        // capacity or workforce requirement just by adding more equity names.
        let economic_slots=(r.company_count-24).max(2);
        let mut slots:Vec<_>=(0..economic_slots).map(|i|if i==0{bank}else if i==1{focus}else{weighted(&mut cr,&weights)}).collect();
        let represented:Vec<_>=weights.iter().enumerate().map(|(i,w)|if slots.contains(&i){*w}else{0.0}).collect();
        while slots.len()<r.company_count{slots.push(weighted(&mut cr,&represented));}
        let size:Vec<_>=slots.iter().map(|_|cr.uniform(0.0,30.0_f64.ln()).exp()).collect();
        let active: f64=weights.iter().enumerate().filter(|(i,_)|slots.contains(i)).map(|(_,w)|*w).sum();
        for (k,&s) in slots.iter().enumerate(){
            let denom:f64=slots.iter().enumerate().filter(|(_,v)|**v==s).map(|(j,_)|size[j]).sum();
            let share=size[k]/denom;let sector=&r.sectors[s].0;
            let cap=r.listed_capital*weights[s]/active*share;
            let mut c=companies::spawn(&mut cr,&r.country,sector,&names,&tickers,companies.len(),opening::START_DATE_LABEL,Some(cap));
            let capacity=production_budget(r.economy,sector,weights[s]/active)*share;
            c.asset.production.production_capacity=capacity;
            c.asset.production.capacity_per_revenue=Some(capacity/c.asset.revenue);
            if countries::reference(&r.country).is_some_and(|c|!c.coastal){
                c.asset.production.output_mix.0.retain(|(code,_)|code!="FISH");
                if c.asset.production.output_mix.0.is_empty(){
                    if let Some(code)=companies::catalog().sector_outputs[sector].iter().find(|s|*s!="FISH"){
                        c.asset.production.output_mix.0.push((code.clone(),1.0));
                    }
                }
                normalize_mix(&mut c);
            }
            names.insert(c.asset.name.clone());tickers.insert(c.ticker.clone());companies.push(c);
        }
    }
    cover_outputs(&mut companies);
    for c in &mut companies{restrict_coastal_output(&c.asset.land,&c.asset.branche,&mut c.asset.production);}
    let cryptos=market_opening::initialize_crypto_universe(rng);
    let indices=market_opening::initialize_real_indices(&companies, &state);
    let mut market=market_opening::MarketOpening{companies,cryptos,indices};
    let bonds=crate::bond_opening::initialize_bonds(rng,&mut market.companies,&mut opening.countries,chrono::NaiveDate::from_ymd_opt(1990,1,1).unwrap());
    let funds=crate::fund_opening::initialize_funds(rng,&market,&bonds,&opening.commodities);
    opening.worldstart=Some(state);
    FinanceOpening{opening,market,bonds,funds,fund_universe_complete:true,fund_runtime_cache_dirty:true}
}
fn normalize_mix(c:&mut ListedCompany){let sum:f64=c.asset.production.output_mix.0.iter().map(|(_,w)|w).sum();if sum>0.0{for (_,w)in &mut c.asset.production.output_mix.0{*w/=sum;}}}
pub fn fit_initial_workforce(f:&mut FinanceOpening){
    let factors:Vec<_>=f.opening.countries.iter().map(|c|{
        let w=c.values.activity.as_ref().unwrap().workforce.as_ref().unwrap();
        let factor=w.supply.iter().filter_map(|(k,s)|{let d=w.demand.get(k).copied().unwrap_or(0.0);if d>0.0{Some((s*(1.0-c.values.arbeitslosigkeit)/d).min(1.0))}else{None}}).fold(1.0_f64,f64::min);
        (c.country.clone(),factor)
    }).collect();
    for c in &mut f.market.companies{let factor=factors.iter().find(|(n,_)|*n==c.asset.land).unwrap().1;
        c.asset.production.production_capacity*=factor;
        if let Some(k)=&mut c.asset.production.capacity_per_revenue{*k*=factor;}
    }
    crate::society_start::workforce_on(f,chrono::NaiveDate::from_ymd_opt(1990,1,1).unwrap(),false);
}
fn cover_outputs(cs:&mut [ListedCompany]){
    // Repair only output assignments in the generated company/capacity budgets.
    let covered:HashSet<_>=cs.iter().flat_map(|c|c.asset.production.output_mix.0.iter().map(|(s,_)|s.clone())).collect();
    let defs=companies::catalog();let mut missing:Vec<_>=defs.sector_outputs.values().flatten().filter(|s|!covered.contains(*s)).cloned().collect();missing.sort();missing.dedup();
    for code in missing{
        if let Some(c)=cs.iter_mut().find(|c|defs.sector_outputs.get(&c.asset.branche).is_some_and(|o|o.contains(&code))&&
            (code!="FISH"||countries::reference(&c.asset.land).is_some_and(|r|r.coastal))){
            c.asset.production.output_mix.0.push((code,0.1));normalize_mix(c);
        }
    }
}
pub fn validate(w:&crate::world_start::GenesisWorld)->Result<(),String>{
    if w.config.country_catalog_version==0{
        return if w.finance.opening.worldstart.is_none(){Ok(())}else{Err("Länderkatalog und Weltstart widersprechen sich.".into())};
    }
    if w.config.country_catalog_version!=1{return Err("Unbekannter Länderkatalog.".into());}
    let s=w.finance.opening.worldstart.as_ref().ok_or("Fehlender W01-Weltstart.")?;
    if s.version!=3||s.seed!=w.config.seed||s.roots.len()!=countries::real_countries().len(){return Err("Ungültiger W01-Weltstart.".into());}
    if s.deposit_reference.is_some_and(|v| !v.is_finite() || v <= 0.0) {
        return Err("Invalid opening bank deposit reference.".into());
    }
    if s.market_liquidity.as_ref().is_some_and(|v| !v.valid()) {
        return Err("Invalid market liquidity state.".into());
    }
    let expected=roots(s.seed,s.homogeneous);
    if !s.roots.iter().zip(&expected.roots).all(|(a,b)| same_root(a,b)){
        return Err("Veränderte W01-Anfangsdefinition.".into());
    }
    let currencies:Vec<_>=countries::real_countries().iter().map(|r|r.name.as_str()).chain(std::iter::once("GD")).collect();
    if w.finance.opening.currencies.iter().map(|c|c.key.as_str()).collect::<Vec<_>>()!=currencies {
        return Err("Ungültiger W01-Währungsbestand.".into());
    }
    let keys:HashSet<_>=w.finance.opening.waehrungen_staerke.keys().map(String::as_str).collect();
    if keys.len()!=currencies.len()||!currencies.iter().all(|c|keys.contains(c)){return Err("Unvollständige W01-Wechselkurse.".into());}
    let pairs:HashSet<_>=w.finance.opening.forex_history.iter().map(|h|h.pair.as_str()).collect();
    if pairs.len()!=currencies.len()*(currencies.len()-1)||pairs.len()!=w.finance.opening.forex_history.len()
        ||pairs.iter().any(|p|p.split_once('/').is_none_or(|(a,b)|a==b||!keys.contains(a)||!keys.contains(b))){
        return Err("Ungültige W01-Devisenpaare.".into());
    }
    for c in &w.finance.opening.countries{
        if !c.values.bevoelkerung.is_finite()||c.values.bevoelkerung<1.0{return Err("Ungültige W01-Bevölkerung.".into());}
    }
    if w.finance.market.companies.iter().any(|c|c.asset.production.capacity_per_revenue.is_none_or(|v|!v.is_finite()||v<=0.0)){
        return Err("Fehlende W01-Kapazitätsbindung.".into());
    }
    Ok(())
}

fn same_root(a: &CountryRoot, b: &CountryRoot) -> bool {
    // Windows GNU libm can return different last bits for exp/pow on the
    // worker and the thread that loads its save. Compare the regenerated
    // floating parameters within a few ULPs; stored bytes are still hashed.
    fn close(a: f64, b: f64) -> bool {
        a.is_finite() && a > 0.0 && a.to_bits().abs_diff(b.to_bits()) <= 8
    }
    a.country == b.country && a.population == b.population && a.company_count == b.company_count
        && close(a.wealth, b.wealth) && close(a.economy, b.economy)
        && close(a.listed_capital, b.listed_capital) && a.sectors.len() == b.sectors.len()
        && a.sectors.iter().zip(&b.sectors).all(|((key, a), (expected, b))| key == expected && close(*a, *b))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn w111_world_roots_allow_roundoff_but_reject_economic_changes() {
        let root = roots(1729, false).roots.remove(0);
        let mut changed = root.clone();
        changed.wealth = f64::from_bits(root.wealth.to_bits() + 1);
        assert!(same_root(&changed, &root));
        changed.sectors[0].1 *= 1.001;
        assert!(!same_root(&changed, &root));
        changed = root.clone();
        changed.company_count += 1;
        assert!(!same_root(&changed, &root));
    }
    #[test]
    fn w04_cached_geometry_matches_original_for_every_catalogue_pair(){
        for a in countries::real_countries(){for b in countries::real_countries(){
            let expected=if a.name==b.name{0.0}else{
                let (p,q)=(a.latitude.to_radians(),b.latitude.to_radians());
                let h=((q-p)/2.0).sin().powi(2)+p.cos()*q.cos()*((b.longitude-a.longitude).to_radians()/2.0).sin().powi(2);
                let d=12_742.0*h.clamp(0.0,1.0).sqrt().asin();1.0/(1.0+d/3000.0)
            };
            assert_eq!(distance_weight(&a.name,&b.name).to_bits(),expected.to_bits());
        }}
        assert_eq!(distance_weight("unknown","Deutschland"),1.0);
        assert_eq!(distance_weight("unknown","unknown"),0.0);
    }
    #[test]
    fn w66_roots_have_170_countries_bounded_population_and_variable_firms(){
        let refs=countries::real_countries();assert_eq!(refs.len(),countries::REAL_COUNTRY_COUNT);
        assert!(refs.iter().all(|r|r.iso!="PSE"&&r.iso!="VAT"));
        let codes:HashSet<_>=refs.iter().map(|r|&r.code).collect();assert_eq!(codes.len(),countries::REAL_COUNTRY_COUNT);
        let mut sizes=HashSet::new();
        for seed in [0,1,42,1729,2147483647]{
            let s=roots(seed,false);assert_eq!(serde_json::to_vec(&s).unwrap(),serde_json::to_vec(&roots(seed,false)).unwrap());
            for (r,c)in s.roots.iter().zip(refs){
                assert!((r.population-c.reference_population*0.25)>=-0.5);
                assert!(r.population<=c.reference_population*1.75+0.5);
                assert!((0.25..=4.0).contains(&r.wealth));assert!(r.company_count>=24);
                assert!((r.sectors.iter().map(|(_,v)|v).sum::<f64>()-1.0).abs()<1e-12);
                sizes.insert(r.company_count);
            }
        }
        assert!(sizes.len()>10);
        let reference=roots(1729,false);
        assert_eq!(reference.roots.iter().find(|r|r.country=="Island").unwrap().company_count,26);
        assert!(distance_weight("Deutschland","Frankreich")>distance_weight("Deutschland","Australien"));
        let homogeneous=roots(1729,true);assert!(homogeneous.roots.iter().all(|r|r.wealth==1.0));
    }
    #[test]
    fn w01_full_world_has_own_currencies_firms_and_output_coverage(){
        let config=WorldGenerationConfig{world_id:"w01-full".into(),..WorldGenerationConfig::new_world()};
        let mut w=crate::world_start::initialize_genesis(config).unwrap();
        assert_eq!(w.finance.opening.countries.len(),countries::REAL_COUNTRY_COUNT);assert_eq!(w.finance.opening.currencies.len(),countries::REAL_COUNTRY_COUNT+1);
        let s=w.finance.opening.worldstart.as_ref().unwrap();
        assert_eq!(w.finance.market.companies.len(),s.roots.iter().map(|r|r.company_count).sum::<usize>());
        assert!(w.finance.opening.countries.iter().any(|c|c.values.bevoelkerung<100_000.0));
        for r in &s.roots{
            let rows:Vec<_>=w.finance.market.companies.iter().filter(|c|c.asset.land==r.country).collect();
            assert_eq!(rows.len(),r.company_count);
            assert!(rows.iter().any(|c|c.asset.branche=="Finanzen"));
            let capital:f64=rows.iter().map(|c|c.asset.market_cap).sum();
            assert!((capital/r.listed_capital-1.0).abs()<1e-10);
        }
        validate(&w).unwrap();
        let before=w.finance.market.companies.len();
        crate::company_daily::spawn(&mut w,Some("Finanzen".into()),chrono::NaiveDate::from_ymd_opt(1990,1,1).unwrap());
        assert_eq!(w.finance.market.companies.len(),before+1);validate(&w).unwrap();
        let encoded=serde_json::to_vec(&w).unwrap();let restored:crate::world_start::GenesisWorld=serde_json::from_slice(&encoded).unwrap();
        validate(&restored).unwrap();
        assert!(serde_json::to_vec(&restored.finance.opening.worldstart).unwrap()==serde_json::to_vec(&w.finance.opening.worldstart).unwrap(),"Worldstart metadata changed on JSON roundtrip");
        for (a,b)in restored.finance.market.companies.iter().zip(&w.finance.market.companies){
            assert_eq!(a.asset.production.capacity_per_revenue,b.asset.production.capacity_per_revenue);
        }
        let mut invalid=restored;invalid.finance.opening.currencies.pop();assert!(validate(&invalid).is_err());
        println!("W66 companies={} countries={} currencies={} bytes={}",before,countries::REAL_COUNTRY_COUNT,countries::REAL_COUNTRY_COUNT+1,encoded.len());
    }
}
