//! Scoped borrowed save projection. Ordinary world/DTO serialization stays full.
use crate::real_state::{MetricHistory, QuantityHistory, Series};
use serde::{Serialize, Serializer, ser::SerializeMap};
use std::{cell::Cell, collections::BTreeMap};

thread_local! { static DISPLAY_TAIL: Cell<bool> = const { Cell::new(false) }; }
struct Restore(bool);
impl Drop for Restore { fn drop(&mut self) { DISPLAY_TAIL.with(|mode|mode.set(self.0)); } }

pub(crate) fn to_vec<T: Serialize>(value: &T) -> Result<Vec<u8>,serde_json::Error> {
    with_save_view(||serde_json::to_vec(value))
}
pub(crate) fn with_save_view<T>(run:impl FnOnce()->T)->T {
    // Synchronous and per-thread: no process-global serialization mode, await,
    // live-world mutation, or surviving mode after errors/unwinding.
    let previous=DISPLAY_TAIL.with(|mode|mode.replace(true));let _restore=Restore(previous);
    run()
}
struct Tail<'a>(&'a Series);
impl Serialize for Tail<'_> {
    fn serialize<S: Serializer>(&self,s:S)->Result<S::Ok,S::Error>{
        self.0.serialize_tail(s,2)
    }
}
#[derive(Serialize)]
struct QuantityTail<'a>{history:Tail<'a>}

pub(crate) fn company<S: Serializer>(histories:&BTreeMap<String,QuantityHistory>,s:S)->Result<S::Ok,S::Error>{
    if !DISPLAY_TAIL.with(Cell::get){return histories.serialize(s);}
    let mut map=s.serialize_map(Some(histories.len()))?;
    for (code,history) in histories {map.serialize_entry(code,&QuantityTail{history:Tail(&history.history)})?;}
    map.end()
}
struct MetricTail<'a>(&'a MetricHistory);
impl Serialize for MetricTail<'_>{
    fn serialize<S:Serializer>(&self,s:S)->Result<S::Ok,S::Error>{
        let mut map=s.serialize_map(Some(self.0.len()))?;
        for (metric,history) in self.0 {map.serialize_entry(metric,&Tail(history))?;}
        map.end()
    }
}
pub(crate) fn regional<S:Serializer>(histories:&BTreeMap<String,MetricHistory>,s:S)->Result<S::Ok,S::Error>{
    if !DISPLAY_TAIL.with(Cell::get){return histories.serialize(s);}
    let mut map=s.serialize_map(Some(histories.len()))?;
    for (code,metrics) in histories {map.serialize_entry(code,&MetricTail(metrics))?;}
    map.end()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc,Barrier};
    #[test]
    fn p20_save_view_is_thread_local_and_restored_after_serializer_failure() {
        let mut activity=crate::real_state::CompanyActivity::default();
        let history=&mut activity.company_input_history.entry("CL".into()).or_default().history;
        for i in 0..8 {crate::real_state::append_at(history,i as f64,"01.01.1990");}
        let activity=Arc::new(activity);let barrier=Arc::new(Barrier::new(2));
        struct Delayed<'a>(&'a crate::real_state::CompanyActivity,&'a Barrier);
        impl Serialize for Delayed<'_> {
            fn serialize<S:Serializer>(&self,s:S)->Result<S::Ok,S::Error>{self.1.wait();self.1.wait();self.0.serialize(s)}
        }
        let other=activity.clone();let sync=barrier.clone();
        let thread=std::thread::spawn(move||to_vec(&Delayed(&other,&sync)).unwrap());
        barrier.wait();let normal=serde_json::to_value(&*activity).unwrap();barrier.wait();
        let saved:serde_json::Value=serde_json::from_slice(&thread.join().unwrap()).unwrap();
        assert_eq!(normal["company_input_history"]["CL"]["history"].as_array().unwrap().len(),8);
        assert_eq!(saved["company_input_history"]["CL"]["history"].as_array().unwrap().len(),2);
        struct Fail;
        impl Serialize for Fail {fn serialize<S:Serializer>(&self,_:S)->Result<S::Ok,S::Error>{Err(serde::ser::Error::custom("test serialization failure"))}}
        assert!(to_vec(&Fail).is_err());
        assert_eq!(serde_json::to_value(&*activity).unwrap(),normal);
    }
}
