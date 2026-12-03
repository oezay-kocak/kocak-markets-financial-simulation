//! Save-local direct readers for complete flattened activities. No new save shape.
//! The explicit wire mirrors preserve every field; constructors require updates
//! at compile time when public model fields change. Irregular rows use serde's
//! unchanged original model reader instead. No RawValue leaves this call.
use serde::{Deserialize, de::Error};
use crate::{companies::{Company, ListedCompany, ProductionAssignment,OutputMix}, opening::{CountryMacro,CountryOpening}, real_state::{CompanyActivity,CountryActivity,EconomicProfile,MetricHistory,Series,Workforce,QuantityHistory,HedgeProfile}};
use std::collections::BTreeMap;

// Same explicit-null rule as real_state::present_non_null.
fn present_non_null<'de,D:serde::Deserializer<'de>,T:Deserialize<'de>>(d:D)->Result<Option<T>,D::Error>{
    Option::<T>::deserialize(d)?.map(Some).ok_or_else(||D::Error::custom("Vorhandenes Ländermodell darf nicht null sein"))
}

// ContentVisitor historically parses even ignored nested numbers. Keep rare
// long mantissas/exponents on the original reader, without rescanning every JSON
// character. False positives only select that reader, never reject a record.
pub(super) fn usual_numbers(raw:&str)->bool{
    let bytes=raw.as_bytes();
    // Every128 consecutive digits contain an aligned64-byte block. Ordinary
    // serializer numbers are much shorter; this check short-circuits per block.
    if bytes.chunks_exact(64).any(|chunk|chunk.iter().all(u8::is_ascii_digit)){return false;}
    for (i,_) in raw.match_indices('e').chain(raw.match_indices('E')){
        if i==0||!bytes[i-1].is_ascii_digit(){continue;}
        let mut end=i+1;if bytes.get(end).is_some_and(|b|*b==b'+'||*b==b'-'){end+=1;}
        let start=end;while bytes.get(end).is_some_and(u8::is_ascii_digit){end+=1;}
        if end-start>=3 && bytes.get(end).is_none_or(|b|b.is_ascii_whitespace()||matches!(*b,b','|b']'|b'}')){return false;}
    }
    true
}

#[cfg(test)]
fn uncommon_number()->serde_json::Error{
    serde_json::Error::io(std::io::Error::new(std::io::ErrorKind::InvalidData,"Use original numeric reader"))
}

#[derive(Deserialize)]
struct CompanyWire {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub sales:Option<crate::company_sales::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub funded:Option<crate::funded_companies::State>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sector_code:Option<String>,
    pub name:String,
    pub land:String,
    pub branche:String,
    pub kurs:f64,
    pub historie:Vec<crate::daily_types::PricePoint>,
    pub news_momentum:f64,
    pub aenderung:f64,
    pub aktien_anzahl:f64,
    pub market_cap:f64,
    pub long_interest:f64,
    pub short_interest:f64,
    pub open_interest:f64,
    pub open_interest_history:Vec<(f64, f64)>,
    pub eps:f64,
    pub prognose_target:f64,
    pub rating:String,
    pub cash_reserves:f64,
    pub debt:f64,
    pub debt_to_market_cap:f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refinancing_momentum:Option<f64>,
    pub credit_rating_pressure:f64,
    pub distress_months:u32,
    pub rating_migrations:u32,
    pub status:String,
    pub founded:String,
    pub revenue:f64,
    pub previous_revenue:f64,
    pub previous_revenue_growth:f64,
    pub revenue_growth:f64,
    pub free_cash_flow:f64,
    pub previous_free_cash_flow:f64,
    pub fcf_margin:f64,
    pub previous_fcf_margin:f64,
    pub dividend_yield:f64,
    pub previous_dividend_yield:f64,
    pub previous_eps:f64,
    pub operating_health:f64,
    pub fundamental_repricing_remaining:f64,
    pub fundamental_repricing_days:u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realised:Option<crate::regional_supply::RealisedProduction>,
    pub input_availability:f64,
    pub supply_chain_shortage:f64,
    pub production_score:f64,
    pub capacity_growth:f64,
    #[serde(serialize_with="crate::checkpoint_view::company")]
    pub company_output_history:crate::shared_state::Shared<BTreeMap<String, QuantityHistory>>,
    #[serde(serialize_with="crate::checkpoint_view::company")]
    pub company_input_history:crate::shared_state::Shared<BTreeMap<String, QuantityHistory>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity_per_revenue:Option<f64>,
    pub output_mix:OutputMix,
    pub production_role:String,
    pub specialization:String,
    pub specialization_name:String,
    pub production_capacity:f64,
    pub capacity_utilization:f64,
    #[serde(default, deserialize_with="present_non_null")]
    pub free_cash_flow_margin:Option<f64>,
    #[serde(
        rename = "_workforce_coarse_base_margin",
        skip_serializing_if = "Option::is_none"
    )]
    pub base_margin:Option<f64>,
    #[serde(
        rename = "_workforce_coarse_health",
        skip_serializing_if = "Option::is_none"
    )]
    pub health:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub fund_flow_pressure:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub open_interest_ratio:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub positioning_imbalance:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub squeeze_pressure:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub squeeze_type:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub bank_report:Option<crate::banking::BankReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capital_return:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub funding_rate:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub interest_expense:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub interest_coverage:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub hedge_benefit:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub credit_score:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub credit_rating_target:Option<String>,
    #[serde(default, deserialize_with="present_non_null")]
    pub default_probability:Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distress_episodes:Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating_upgrades:Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating_downgrades:Option<u32>,
    #[serde(default, deserialize_with="present_non_null")]
    pub hedge_profile:Option<HedgeProfile>,
    #[serde(default, deserialize_with="present_non_null")]
    pub hedge_summary:Option<String>,
    #[serde(default, deserialize_with="present_non_null")]
    pub sentiment:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub fear:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub euphoria:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub crowding:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub expectation:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub surprise:Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CountryWire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sovereign_default:Option<bool>,
    #[serde(default,rename="macro_surprise",skip_serializing_if="Option::is_none")]
    pub coarse_macro_surprise:Option<f64>,
    pub bip_abs:f64,
    pub bip_prozent:f64,
    pub zins:f64,
    pub inflation:f64,
    pub arbeitslosigkeit:f64,
    pub balance_sheet:f64,
    pub rating:String,
    pub bevoelkerung:f64,
    pub population_growth:f64,
    pub government_debt:f64,
    pub fiscal_deficit:f64,
    pub debt_to_gdp:f64,
    pub interest_burden:f64,
    pub fiscal_impulse:f64,
    pub fiscal_adjustment:f64,
    pub sovereign_funding_rate:f64,
    pub private_credit:f64,
    pub credit_growth:f64,
    pub expected_growth:f64,
    pub expected_inflation:f64,
    pub expected_unemployment:f64,
    pub expected_rate:f64,
    pub growth_surprise:f64,
    pub inflation_surprise:f64,
    pub unemployment_surprise:f64,
    pub rate_surprise:f64,
    pub macro_surprise_momentum:f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sovereign_cash_buffer:Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bond_funding_impulse:Option<f64>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub aggregate_activity:Option<crate::aggregate_activity::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub fiscal_policy:Option<crate::fiscal_policy::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub sovereign:Option<crate::sovereign::State>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub banking:Option<crate::banking::Sector>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub households:Option<crate::households::Households>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_change_news:Option<serde_json::Value>,
    pub economic_profile:EconomicProfile,
    pub regional_supply:BTreeMap<String, f64>,
    pub regional_demand:BTreeMap<String, f64>,
    pub regional_shortage:BTreeMap<String, f64>,
    pub regional_pressure:BTreeMap<String, f64>,
    pub exports:BTreeMap<String, f64>,
    pub imports:BTreeMap<String, f64>,
    pub trade_partners:crate::companies::OutputMix,
    // Same JSON object shape as before; retain V1's partner insertion order for
    // the selected-country first-three/first-four partner labels.
    pub trade_partner_details:BTreeMap<String, crate::investor_types::PlayerBook<f64>>,
    #[serde(serialize_with="crate::checkpoint_view::regional")]
    pub regional_history:crate::shared_state::Shared<BTreeMap<String, MetricHistory>>,
    pub trade_balance:f64,
    pub import_dependency:f64,
    pub export_strength:f64,
    pub main_sector:String,
    pub main_bottleneck:String,
    pub import_dependency_history:crate::shared_state::Shared<Series>,
    pub export_strength_history:crate::shared_state::Shared<Series>,
    pub trade_balance_history:crate::shared_state::Shared<Series>,
    #[serde(default, deserialize_with = "present_non_null", skip_serializing_if = "Option::is_none")]
    pub birth_rate:Option<f64>,
    #[serde(default, deserialize_with = "present_non_null", skip_serializing_if = "Option::is_none")]
    pub death_rate:Option<f64>,
    #[serde(default, deserialize_with = "present_non_null", skip_serializing_if = "Option::is_none")]
    pub workforce:Option<Workforce>,
    #[serde(default, deserialize_with = "present_non_null", skip_serializing_if = "Option::is_none")]
    pub politics:Option<serde_json::Value>,
    #[serde(default, deserialize_with="present_non_null")]
    pub default_probability:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub sovereign_credit_score:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub sovereign_rating_pressure:Option<f64>,
    #[serde(default, deserialize_with="present_non_null")]
    pub sovereign_rating_target:Option<String>,
}

// Partial or malformed optional groups fall back to the original flattened
// reader. No hand-written repair/default fills an incomplete model.
macro_rules! optional_group {
    ($wire:ident,$($kind:ident)::+,[$($required:ident),*],[$($optional:ident),*],[$($skipped:ident => $value:expr),*]) => {{
        if false $(||$wire.$required.is_some())* $(||$wire.$optional.is_some())* {
            Some($($kind)::+ {
                $($required:$wire.$required.ok_or_else(||serde_json::Error::io(std::io::Error::new(std::io::ErrorKind::InvalidData,"Use original partial model reader")))?,)*
                $($optional:$wire.$optional,)*
                $($skipped:$value,)*
            })
        }else{None}
    }};
}
#[cfg(test)]
pub(super) fn company_fast(raw:&str)->Result<Company,serde_json::Error>{
    if !usual_numbers(raw){return Err(uncommon_number());}
    finish_company(serde_json::from_str(raw)?)
}
fn finish_company(wire:CompanyWire)->Result<Company,serde_json::Error>{
    let coarse=optional_group!(wire,crate::prehistory::CoarseCompany,[free_cash_flow_margin],[base_margin,health],[]);
    let live=optional_group!(wire,crate::daily_types::LiveMarket,[fund_flow_pressure,open_interest_ratio,positioning_imbalance,squeeze_pressure,squeeze_type],[],[ema20 => None]);
    let report=optional_group!(wire,crate::daily_types::CompanyReport,[funding_rate,interest_expense,interest_coverage,hedge_benefit,credit_score,credit_rating_target,default_probability],[bank_report,capital_return,distress_episodes,rating_upgrades,rating_downgrades],[]);
    let hedge=optional_group!(wire,crate::real_state::HedgeData,[hedge_profile,hedge_summary],[],[]);
    let psychology=optional_group!(wire,crate::real_state::Psychology,[sentiment,fear,euphoria,crowding,expectation,surprise],[],[]);
    let production=ProductionAssignment{capacity_per_revenue:wire.capacity_per_revenue,output_mix:wire.output_mix,production_role:wire.production_role,specialization:wire.specialization,specialization_name:wire.specialization_name,production_capacity:wire.production_capacity,capacity_utilization:wire.capacity_utilization};
    let activity=CompanyActivity{realised:wire.realised,input_availability:wire.input_availability,supply_chain_shortage:wire.supply_chain_shortage,production_score:wire.production_score,capacity_growth:wire.capacity_growth,company_output_history:wire.company_output_history,company_input_history:wire.company_input_history};
    Ok(Company{
        sales:wire.sales,
        funded:wire.funded,
        coarse:coarse,
        live:live,
        report:report,
        hedge:hedge,
        sector_code:wire.sector_code,
        activity:Some(activity.into()),
        psychology:psychology,
        name:wire.name,
        land:wire.land,
        branche:wire.branche,
        kurs:wire.kurs,
        historie:wire.historie,
        news_momentum:wire.news_momentum,
        aenderung:wire.aenderung,
        aktien_anzahl:wire.aktien_anzahl,
        market_cap:wire.market_cap,
        long_interest:wire.long_interest,
        short_interest:wire.short_interest,
        open_interest:wire.open_interest,
        open_interest_history:wire.open_interest_history,
        eps:wire.eps,
        prognose_target:wire.prognose_target,
        rating:wire.rating,
        cash_reserves:wire.cash_reserves,
        debt:wire.debt,
        debt_to_market_cap:wire.debt_to_market_cap,
        refinancing_momentum:wire.refinancing_momentum,
        credit_rating_pressure:wire.credit_rating_pressure,
        distress_months:wire.distress_months,
        rating_migrations:wire.rating_migrations,
        status:wire.status,
        founded:wire.founded,
        revenue:wire.revenue,
        previous_revenue:wire.previous_revenue,
        previous_revenue_growth:wire.previous_revenue_growth,
        revenue_growth:wire.revenue_growth,
        free_cash_flow:wire.free_cash_flow,
        previous_free_cash_flow:wire.previous_free_cash_flow,
        fcf_margin:wire.fcf_margin,
        previous_fcf_margin:wire.previous_fcf_margin,
        dividend_yield:wire.dividend_yield,
        previous_dividend_yield:wire.previous_dividend_yield,
        previous_eps:wire.previous_eps,
        operating_health:wire.operating_health,
        fundamental_repricing_remaining:wire.fundamental_repricing_remaining,
        fundamental_repricing_days:wire.fundamental_repricing_days,
        production:production,
    })
}
#[cfg(test)]
pub(super) fn country_fast(raw:&str)->Result<CountryMacro,serde_json::Error>{
    if !usual_numbers(raw){return Err(uncommon_number());}
    finish_country(serde_json::from_str(raw)?)
}
fn finish_country(wire:CountryWire)->Result<CountryMacro,serde_json::Error>{
    let credit=optional_group!(wire,crate::daily_types::SovereignCredit,[default_probability,sovereign_credit_score,sovereign_rating_pressure,sovereign_rating_target],[],[]);
    let activity=CountryActivity{aggregate_activity:wire.aggregate_activity,fiscal_policy:wire.fiscal_policy,sovereign:wire.sovereign,banking:wire.banking,households:wire.households,profile_change_news:wire.profile_change_news,economic_profile:wire.economic_profile,regional_supply:wire.regional_supply,regional_demand:wire.regional_demand,regional_shortage:wire.regional_shortage,regional_pressure:wire.regional_pressure,exports:wire.exports,imports:wire.imports,trade_partners:wire.trade_partners,trade_partner_details:wire.trade_partner_details,regional_history:wire.regional_history,trade_balance:wire.trade_balance,import_dependency:wire.import_dependency,export_strength:wire.export_strength,main_sector:wire.main_sector,main_bottleneck:wire.main_bottleneck,import_dependency_history:wire.import_dependency_history,export_strength_history:wire.export_strength_history,trade_balance_history:wire.trade_balance_history,birth_rate:wire.birth_rate,death_rate:wire.death_rate,workforce:wire.workforce,politics:wire.politics};
    Ok(CountryMacro{
        sovereign_default:wire.sovereign_default,
        coarse_macro_surprise:wire.coarse_macro_surprise,
        credit:credit,
        activity:Some(activity.into()),
        bip_abs:wire.bip_abs,
        bip_prozent:wire.bip_prozent,
        zins:wire.zins,
        inflation:wire.inflation,
        arbeitslosigkeit:wire.arbeitslosigkeit,
        balance_sheet:wire.balance_sheet,
        rating:wire.rating,
        bevoelkerung:wire.bevoelkerung,
        population_growth:wire.population_growth,
        government_debt:wire.government_debt,
        fiscal_deficit:wire.fiscal_deficit,
        debt_to_gdp:wire.debt_to_gdp,
        interest_burden:wire.interest_burden,
        fiscal_impulse:wire.fiscal_impulse,
        fiscal_adjustment:wire.fiscal_adjustment,
        sovereign_funding_rate:wire.sovereign_funding_rate,
        private_credit:wire.private_credit,
        credit_growth:wire.credit_growth,
        expected_growth:wire.expected_growth,
        expected_inflation:wire.expected_inflation,
        expected_unemployment:wire.expected_unemployment,
        expected_rate:wire.expected_rate,
        growth_surprise:wire.growth_surprise,
        inflation_surprise:wire.inflation_surprise,
        unemployment_surprise:wire.unemployment_surprise,
        rate_surprise:wire.rate_surprise,
        macro_surprise_momentum:wire.macro_surprise_momentum,
        sovereign_cash_buffer:wire.sovereign_cash_buffer,
        bond_funding_impulse:wire.bond_funding_impulse,
    })
}

#[derive(Deserialize)]
struct CompanyRow{ticker:String,asset:CompanyWire}
#[derive(Deserialize)]
struct CountryRow{country:String,values:CountryWire}

pub(super) fn companies<'de,D:serde::Deserializer<'de>>(d:D)->Result<Vec<ListedCompany>,D::Error>{
    company_rows(d,false)
}
pub(super) fn company_rows<'de,D:serde::Deserializer<'de>>(d:D,reserve:bool)->Result<Vec<ListedCompany>,D::Error>{
    struct Visitor(bool);
    impl<'de> serde::de::Visitor<'de> for Visitor{
        type Value=Vec<ListedCompany>;
        fn expecting(&self,f:&mut std::fmt::Formatter)->std::fmt::Result{f.write_str("company rows")}
        fn visit_seq<A:serde::de::SeqAccess<'de>>(self,mut seq:A)->Result<Self::Value,A::Error>{
            let mut output=if self.0{verification_rows(seq.size_hint())}else{Vec::new()};
            while let Some(row)=seq.next_element::<CompanyRow>()?{
                output.push(ListedCompany{ticker:row.ticker,asset:finish_company(row.asset).map_err(A::Error::custom)?});
            }
            if std::env::var_os("KM_CHECKPOINT_PROFILE").is_some(){eprintln!("{}",serde_json::json!({"row_reader":"companies","rows":output.len(),"fallbacks":0}));}
            Ok(output)
        }
    }
    d.deserialize_seq(Visitor(reserve))
}
pub(super) fn countries<'de,D:serde::Deserializer<'de>>(d:D)->Result<Vec<CountryOpening>,D::Error>{
    country_rows(d,false)
}
pub(super) fn country_rows<'de,D:serde::Deserializer<'de>>(d:D,reserve:bool)->Result<Vec<CountryOpening>,D::Error>{
    struct Visitor(bool);
    impl<'de> serde::de::Visitor<'de> for Visitor{
        type Value=Vec<CountryOpening>;
        fn expecting(&self,f:&mut std::fmt::Formatter)->std::fmt::Result{f.write_str("country rows")}
        fn visit_seq<A:serde::de::SeqAccess<'de>>(self,mut seq:A)->Result<Self::Value,A::Error>{
            let mut output=if self.0{verification_rows(seq.size_hint())}else{Vec::new()};
            while let Some(row)=seq.next_element::<CountryRow>()?{
                output.push(CountryOpening{country:row.country,values:finish_country(row.values).map_err(A::Error::custom)?});
            }
            if std::env::var_os("KM_CHECKPOINT_PROFILE").is_some(){eprintln!("{}",serde_json::json!({"row_reader":"countries","rows":output.len(),"fallbacks":0}));}
            Ok(output)
        }
    }
    d.deserialize_seq(Visitor(reserve))
}
fn verification_rows<T>(hint:Option<usize>)->Vec<T>{
    // At most1MiB initial reservation per reader, irrespective of an untrusted
    // sequence hint. A power-of-two bound preserves normal later growth.
    let limit=(1024*1024/std::mem::size_of::<T>().max(1)).max(1);
    let power=limit.next_power_of_two();let limit=if power>limit{power/2}else{power};
    Vec::with_capacity(hint.unwrap_or(0).min(limit))
}
#[cfg(test)]
#[test]
fn w89_verification_reservation_bounds_untrusted_sequence_hints(){
    for hint in [None,Some(0),Some(170),Some(usize::MAX)]{
        let v=verification_rows::<[u8;4096]>(hint);
        assert!(v.capacity()*std::mem::size_of::<[u8;4096]>()<=1024*1024);
        assert!(v.is_empty());
    }
}
