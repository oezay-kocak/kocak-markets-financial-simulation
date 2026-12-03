//! Call-bound report rows: serialize the original ordered scalars without
//! constructing a second graph of owned JSON cells. Never sent to the publisher.
use super::*;
use kocak_engine::{companies::ListedCompany, fund_opening::ListedFund};
use serde::ser::{SerializeMap, SerializeSeq, SerializeStruct};

pub(crate) struct DailyFacts<'a> {
    pub(crate) base: Facts,
    materialized:bool,
    companies: &'a [ListedCompany],
    funds: &'a [ListedFund],
}
impl<'a> DailyFacts<'a> {
    pub(crate) fn new(world: &'a GenesisWorld) -> Result<Self, String> {
        let materialized=world.finance.opening.mergers.as_ref().is_some_and(|s|!s.past_rows.is_empty());
        Ok(Self { base: project_internal(world, false, false, !materialized)?,materialized,
            companies: &world.finance.market.companies, funds: &world.finance.funds })
    }
    pub(crate) fn materialize(&self) -> Facts {
        let mut facts=self.base.clone();
        if facts.report && !self.materialized {
            facts.tables.insert("fund_allocation_daily".into(),fund_rows(self.funds,&facts.date));
            facts.tables.extend(company_rows(self.companies,&facts.date));
        }
        facts
    }
    pub(crate) fn row_count(&self) -> usize {
        let base=self.base.tables.values().map(Vec::len).sum::<usize>();
        if !self.base.report || self.materialized { return base; }
        base+self.funds.iter().map(|f|f.asset.holdings.entries.len()).sum::<usize>()
            +self.companies.len()+self.companies.iter().map(|r| {
                let a=&r.asset;
                let total=output_total(r);
                let outputs=if total>0.0 {a.production.output_mix.0.iter().filter(|(k,v)|!k.is_empty()&&*v>0.0).count()} else {0};
                outputs+a.activity.as_ref().map_or(0,|a|a.company_input_history.values().filter(|h|h.history.back().is_some()).count())
            }).sum::<usize>()
    }
}
impl Serialize for DailyFacts<'_> {
    fn serialize<S: serde::Serializer>(&self, s:S)->Result<S::Ok,S::Error> {
        let mut out=s.serialize_struct("Facts",3)?;
        out.serialize_field("date",&self.base.date)?;
        out.serialize_field("report",&self.base.report)?;
        out.serialize_field("tables",&ReportTables(self))?;
        out.end()
    }
}
struct ReportTables<'a>(&'a DailyFacts<'a>);
impl Serialize for ReportTables<'_> {
    fn serialize<S:serde::Serializer>(&self,s:S)->Result<S::Ok,S::Error> {
        let f=self.0;let mut out=s.serialize_map(Some(f.base.tables.len()))?;
        // BTreeMap order and empty tables are part of the existing payload.
        for (name,rows) in &f.base.tables {
            match (f.base.report&&!f.materialized,name.as_str()) {
                (true,"company_daily")=>out.serialize_entry(name,&CompanyRows(f))?,
                (true,"company_output_daily")=>out.serialize_entry(name,&OutputRows(f))?,
                (true,"fund_allocation_daily")=>out.serialize_entry(name,&FundRows(f))?,
                _=>out.serialize_entry(name,rows)?,
            }
        }
        out.end()
    }
}
struct CompanyRows<'a>(&'a DailyFacts<'a>);
impl Serialize for CompanyRows<'_> {
    fn serialize<S:serde::Serializer>(&self,s:S)->Result<S::Ok,S::Error> {
        let f=self.0;let mut out=s.serialize_seq(Some(f.companies.len()))?;
        for r in f.companies {
            let a=&r.asset;let act=a.activity.as_ref();
            out.serialize_element(&(&f.base.date,&r.ticker,&a.name,&a.land,&a.branche,&a.rating,
                a.kurs,a.market_cap,a.revenue,a.free_cash_flow,a.production.production_capacity,
                a.production.capacity_utilization,act.map_or(0.0,|v|v.production_score),
                act.map_or(0.0,|v|v.input_availability),act.map_or(0.0,|v|v.supply_chain_shortage)))?;
        }
        out.end()
    }
}
fn output_total(r:&ListedCompany)->f64 {
    kocak_engine::python_numeric::sum(r.asset.production.output_mix.0.iter()
        .filter(|(k,v)|!k.is_empty()&&*v>0.0).map(|(_,v)|*v))
}
struct OutputRows<'a>(&'a DailyFacts<'a>);
impl Serialize for OutputRows<'_> {
    fn serialize<S:serde::Serializer>(&self,s:S)->Result<S::Ok,S::Error> {
        let f=self.0;let mut out=s.serialize_seq(None)?;
        for r in f.companies {
            let a=&r.asset;let total=output_total(r);
            if total>0.0 {
                for (code,share) in &a.production.output_mix.0 {
                    if !code.is_empty()&&*share>0.0 {
                        out.serialize_element(&(&f.base.date,&r.ticker,"Produces",code,
                            share/total,a.production.production_capacity.max(0.0)*share/total))?;
                    }
                }
            }
            if let Some(act)=&a.activity {
                for (code,h) in &act.company_input_history {
                    if let Some(p)=h.history.back() {
                        out.serialize_element(&(&f.base.date,&r.ticker,"Needs",code,0.0,p.0))?;
                    }
                }
            }
        }
        out.end()
    }
}
struct FundRows<'a>(&'a DailyFacts<'a>);
impl Serialize for FundRows<'_> {
    fn serialize<S:serde::Serializer>(&self,s:S)->Result<S::Ok,S::Error> {
        let f=self.0;let mut out=s.serialize_seq(None)?;
        for r in f.funds {
            for h in &r.asset.holdings.entries {
                out.serialize_element(&(&f.base.date,&r.ticker,&h.ticker,&h.asset_type,h.weight))?;
            }
        }
        out.end()
    }
}
