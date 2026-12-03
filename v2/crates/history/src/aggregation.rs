//! Shared scans for the existing per-field V1 calendar aggregates.
use crate::duck::literal;
use std::collections::BTreeMap;
type Spec = (String, String, String, String);
fn ident(s: &str) -> String { format!("\"{}\"",s.replace('"',"\"\"")) }

pub(crate) fn delta_query(specs: &[Spec], materialized: &BTreeMap<(&str,&str),String>, resolution: &str, since: &str, completed: &str) -> String {
    let mut groups=BTreeMap::<(&str,&str),Vec<(&str,&str)>>::new();
    for (table,entity,field,semantic) in specs {
        groups.entry((table,entity)).or_default().push((field,semantic));
    }
    let start=if resolution=="monthly"{"date_trunc('month',date)::DATE"}else{"make_date(year(date),1,1)"};
    let end=if resolution=="monthly"{"last_day(date)"}else{"make_date(year(date),12,31)"};
    groups.into_iter().map(|((table,entity),fields)| {
        let (source,entity)=materialized.get(&(table,entity)).map_or((table,entity),|name|(name.as_str(),"source_entity"));
        // Narrow groups have little shared work and retain the cheaper original
        // plan. Wide report tables share one scan and one entity/calendar group.
        if fields.len()<4 {
            return fields.into_iter().map(|(field,semantic)| {
                let f=ident(field);let sum=if semantic=="flow"{format!("sum({f})")}else{"0.0".into()};
                format!("SELECT {} source_table,CAST({entity} AS VARCHAR) entity,{} field,{} semantic_type,{} resolution,{start} bucket_start,{end} bucket_end,arg_min({f},date) open_value,max({f}) high_value,min({f}) low_value,arg_max({f},date) close_value,avg({f}) mean_value,{sum} sum_value,count({f}) observation_count FROM {} WHERE date>DATE {} AND date<=DATE {} AND {f} IS NOT NULL GROUP BY entity,bucket_start,bucket_end",literal(table),literal(field),literal(semantic),literal(resolution),ident(source),literal(since),literal(completed))
            }).collect::<Vec<_>>().join(" UNION ALL ");
        }
        let mut aggregates=Vec::with_capacity(fields.len());
        let mut rows=Vec::with_capacity(fields.len());
        let mut names=Vec::with_capacity(fields.len());
        let mut semantics=Vec::with_capacity(fields.len());
        for (i,(field,semantic)) in fields.into_iter().enumerate() {
            let f=ident(field);
            let sum=if semantic=="flow"{format!("sum({f})")}else{"0.0".into()};
            aggregates.push(format!("arg_min({f},date) o{i},max({f}) h{i},min({f}) l{i},arg_max({f},date) c{i},avg({f}) m{i},{sum} s{i},count({f}) n{i}"));
            rows.push(format!("(o{i},h{i},l{i},c{i},m{i},s{i},n{i}) AS {}",literal(&i.to_string())));
            names.push(format!("WHEN {} THEN {}",literal(&i.to_string()),literal(field)));
            semantics.push(format!("WHEN {} THEN {}",literal(&i.to_string()),literal(semantic)));
        }
        // Aggregate NULLs independently, then omit the field-specific empty
        // groups. No shared WHERE field IS NOT NULL may suppress other fields.
        format!("SELECT {} source_table,entity,CASE metric {} END field,CASE metric {} END semantic_type,{} resolution,bucket_start,bucket_end,open_value,high_value,low_value,close_value,mean_value,sum_value,observation_count FROM (UNPIVOT (SELECT CAST({entity} AS VARCHAR) entity,{start} bucket_start,{end} bucket_end,{} FROM {} WHERE date>DATE {} AND date<=DATE {} GROUP BY entity,bucket_start,bucket_end) ON {} INTO NAME metric VALUES open_value,high_value,low_value,close_value,mean_value,sum_value,observation_count) WHERE observation_count>0",literal(table),names.join(" "),semantics.join(" "),literal(resolution),aggregates.join(","),ident(source),literal(since),literal(completed),rows.join(","))
    }).collect::<Vec<_>>().join(" UNION ALL ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duck::Duck;
    use serde_json::{Value,json};
    #[test]
    fn p39_shared_aggregate_scan_preserves_nulls_ties_flows_and_float_bits_at_scale() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let db=Duck::open(&root.join(".cache/duckdb/1.4.4/duckdb.dll")).unwrap();
        db.exec("SET threads=2; CREATE TABLE source(date DATE, code VARCHAR, a DOUBLE, b DOUBLE, empty DOUBLE)").unwrap();
        let specs:Vec<Spec>=vec![("source".into(),"code".into(),"a".into(),"flow".into()),("source".into(),"code".into(),"b".into(),"rate".into()),("source".into(),"code".into(),"empty".into(),"level".into()),("source".into(),"code".into(),"b".into(),"level".into())];
        for factor in [1,2,4] {
            db.exec("DELETE FROM source").unwrap();
            let rows:Vec<_>=(0..8192*factor).map(|i|vec![json!(format!("2040-{:02}-{:02}",1+(i/28)%2,1+i%28)),if i%11==0{Value::Null}else{json!(format!("Ω\0'{}",i%(129*factor)))},if i%5==0{Value::Null}else{json!([1e16,1.,-1e16,0.010000000000000002][i%4])},if i%7==0{Value::Null}else{json!(i as f64/31.)},Value::Null]).collect();
            db.append("source",&["DATE".into(),"VARCHAR".into(),"DOUBLE".into(),"DOUBLE".into(),"DOUBLE".into()],&rows).unwrap();
            for resolution in ["monthly","yearly"] {
                let start=if resolution=="monthly"{"date_trunc('month',date)::DATE"}else{"make_date(year(date),1,1)"};
                let end=if resolution=="monthly"{"last_day(date)"}else{"make_date(year(date),12,31)"};
                let legacy=specs.iter().map(|(_,_,f,s)|{
                    let sum=if s=="flow"{format!("sum({})",ident(f))}else{"0.0".into()};
                    format!("SELECT 'source' source_table,CAST(code AS VARCHAR) entity,{} field,{} semantic_type,{} resolution,{start} bucket_start,{end} bucket_end,arg_min({f},date) open_value,max({f}) high_value,min({f}) low_value,arg_max({f},date) close_value,avg({f}) mean_value,{sum} sum_value,count({f}) observation_count FROM source WHERE date>DATE '2039-12-31' AND date<=DATE '2040-02-29' AND {f} IS NOT NULL GROUP BY entity,bucket_start,bucket_end",literal(f),literal(s),literal(resolution))
                }).collect::<Vec<_>>().join(" UNION ALL ");
                let timer=std::time::Instant::now();let expected=db.query(&format!("SELECT * FROM ({legacy}) ORDER BY ALL")).unwrap();let old=timer.elapsed().as_secs_f64()*1000.;
                let query=delta_query(&specs,&BTreeMap::new(),resolution,"2039-12-31","2040-02-29");
                let timer=std::time::Instant::now();let actual=db.query(&format!("SELECT * FROM ({query}) ORDER BY ALL")).unwrap();let new=timer.elapsed().as_secs_f64()*1000.;
                assert_eq!(serde_json::to_vec(&actual).unwrap(),serde_json::to_vec(&expected).unwrap(),"factor={factor}, resolution={resolution}");
                println!("{}",json!({"p39_aggregate_factor":factor,"resolution":resolution,"rows":rows.len(),"legacy_ms":old,"shared_ms":new,"exact":true}));
            }
        }
    }
}
