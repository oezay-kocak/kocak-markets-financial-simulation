//! English presentation of existing notices. No rule-state or classification
//! inputs are modified; proper country/sector IDs remain inside the engine.
use std::{collections::BTreeMap,sync::OnceLock};
pub(crate) fn message(text:&str)->String{
    static TERMS:OnceLock<Vec<(String,String)>>=OnceLock::new();
    let terms=TERMS.get_or_init(||{
        let data:BTreeMap<String,String>=serde_json::from_str(include_str!("../data/w85-english-messages.json")).expect("Checked English messages");
        let mut terms:Vec<_>=data.into_iter().collect();terms.sort_by_key(|(k,_)|std::cmp::Reverse(k.chars().count()));terms
    });
    let mut result=text.to_owned();for(a,b)in terms{if result.contains(a){result=result.replace(a,b);}}result
}
