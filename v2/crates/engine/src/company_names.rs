//! Seeded fictional brands for the real-country universe. Economic identifiers
//! and the legacy twenty-country naming rules remain separate from this catalog.
use std::{collections::{BTreeMap,HashSet},sync::OnceLock};
use serde::Deserialize;
use crate::python_random::PythonRandom;
#[derive(Deserialize)]struct Profile{cores:Vec<String>,legal:Vec<String>,bank:String}
#[derive(Deserialize)]struct Country{english:String,profile:String,roots:Vec<String>}
#[derive(Deserialize)]struct Catalog{profiles:BTreeMap<String,Profile>,countries:BTreeMap<String,Country>}
fn catalog()->&'static Catalog{static C:OnceLock<Catalog>=OnceLock::new();C.get_or_init(||serde_json::from_str(include_str!("../data/w85-company-names.json")).expect("Checked country naming catalog"))}
pub(crate) fn generate(rng:&mut PythonRandom,country:&str,sector:&str,used:&HashSet<String>)->Option<String>{
    let reference=crate::countries::reference(country)?;
    let data=catalog();let country=data.countries.get(&reference.iso).expect("Every active country has a naming profile");
    let profile=&data.profiles[&country.profile];
    let terms=&crate::companies::catalog().sector_terms[sector];
    for _ in 0..256{
        let root=rng.choose(&country.roots);let core=rng.choose(&profile.cores);let legal=rng.choose(&profile.legal);
        let brand=format!("{root}{core}");let variant=*rng.choose(&[0,1,2,3,4,5]);
        let name=if sector=="Finanzen"{format!("{brand} {} {legal}",profile.bank)}else{match variant{
            0|1=>brand,2=>format!("{brand} {legal}"),3=>format!("{brand} Holdings"),
            4=>format!("{brand} {}",rng.choose(terms)),_=>format!("{brand} {} {legal}",rng.choose(terms)),
        }};
        if !used.contains(&name){return Some(name);}
    }
    // Even an expanded future universe must not fall back to numbered brands.
    // An alphabetic extension is bounded by the occupied set and never draws
    // from an unrelated American profile when a local pool is crowded.
    let brand=format!("{}{}",country.roots[0],profile.cores[0]);
    for mut n in 0usize..{
        let mut suffix=String::new();loop{suffix.insert(0,(b'a'+(n%26)as u8)as char);n/=26;if n==0{break;}}
        let bank=if sector=="Finanzen"{format!(" {}",profile.bank)}else{String::new()};
        let name=format!("{brand}{suffix}{bank} {}",profile.legal[0]);if !used.contains(&name){return Some(name);}
    }
    unreachable!()
}

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn w85_all_countries_have_deterministic_local_names_without_numbers(){
        let mut used=HashSet::new();let mut count=0;
        for reference in crate::countries::real_countries(){
            let row=&catalog().countries[&reference.iso];assert!(!row.english.is_empty());let profile=&catalog().profiles[&row.profile];
            let(mut a,mut b)=(PythonRandom::new(1729),PythonRandom::new(1729));
            for i in 0..96{let sector=if i%4==0{"Finanzen"}else{"Automobil"};let name=generate(&mut a,&reference.name,sector,&used).unwrap();assert_eq!(Some(name.clone()),generate(&mut b,&reference.name,sector,&used));assert!(row.roots.iter().any(|r|name.starts_with(r)));assert!(!name.chars().any(|c|c.is_ascii_digit()));if sector=="Finanzen"{assert!(name.contains(&format!(" {} ",profile.bank)));}assert!(used.insert(name));count+=1;}
        }
        assert_eq!(count,170*96);assert_eq!(catalog().countries.len(),170);
        assert!(generate(&mut PythonRandom::new(1),"Ameron","Automobil",&HashSet::new()).is_none());
    }
    #[test]fn w85_fresh_world_names_and_genuine_fund_providers(){
        let mut cfg=crate::world_config::WorldGenerationConfig::new_world();cfg.world_id="w85-names".into();
        let world=crate::world_start::initialize_genesis(cfg).unwrap();let mut names=HashSet::new();let mut countries=HashSet::new();
        for c in &world.finance.market.companies{
            assert!(names.insert(&c.asset.name));assert!(!c.asset.name.chars().any(|x|x.is_ascii_digit()));countries.insert(&c.asset.land);
            let reference=crate::countries::reference(&c.asset.land).unwrap();assert!(catalog().countries[&reference.iso].roots.iter().any(|r|c.asset.name.starts_with(r)));
            assert_eq!(crate::finance_view::display_text(&c.asset.name),c.asset.name,"A proper company brand must not be translated");
        }
        assert_eq!(countries.len(),170);assert!(world.finance.funds.len()>100);
        let issuers:BTreeMap<_,_>=world.finance.market.companies.iter().map(|c|(&c.ticker,c)).collect();
        for f in &world.finance.funds{
            let bank=issuers[&f.asset.issuer];assert_eq!(bank.asset.branche,"Finanzen");assert_eq!(f.asset.issuer_bank,bank.asset.name);assert!(f.asset.name.starts_with(&format!("{} ",bank.asset.name)));
            assert_eq!(crate::finance_view::display_text(&f.asset.name),f.asset.name,"Fund descriptors use English words, not partial-word matches such as Island in Islands");
            if f.asset.fund_type=="Country Fund"{assert!(f.asset.name.ends_with(&format!(" {} Equity Fund",crate::finance_view::label(&f.asset.ziel))));}
        }
    }
    #[test]fn w85_english_notices_keep_original_classification_inputs(){
        let raw="QUARTALSZAHLEN · Deutschland: 24 Unternehmen veröffentlichten ihre Quartalsberichte.";
        let row=crate::news_view::item("1990-01-01",raw,"WEISS");
        assert_eq!(row.body,crate::news_view::translate(raw));assert_eq!(row.category,"Neutral");assert!(row.display_body.contains("QUARTERLY RESULTS"));assert!(row.display_body.contains("Germany"));assert!(!row.display_body.contains("veröffentlicht"));assert!(row.search_text.contains("germany"));
        assert_eq!(crate::finance_view::label("Deutschland"),"Germany");assert_eq!(crate::finance_view::label("Japan"),"Japan");
    }
}
