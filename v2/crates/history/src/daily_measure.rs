//! Streaming comparison of all economic state without a second world or file.
use kocak_engine::world_start::GenesisWorld;
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{self, Write};
struct HashWriter(Sha256);
impl Write for HashWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> { self.0.update(bytes); Ok(bytes.len()) }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
struct State<'a>(&'a GenesisWorld);
impl Serialize for State<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let w = self.0;
        // Handle numbers depend on HashMap iteration, not economic state. Their
        // exact preservation across save/load has a separate existing test.
        let mut daily = w.daily.clone(); daily.fund_cache = Default::default();
        let mut daily = serde_json::to_value(&daily).map_err(serde::ser::Error::custom)?;
        daily["retired_companies"].as_array_mut().unwrap().sort_by_key(|v|v.as_str().unwrap().to_owned());
        let mut s = serializer.serialize_map(None)?;
        s.serialize_entry("generation", &w.generation)?;
        s.serialize_entry("daily", &daily)?;
        s.serialize_entry("config", &w.config)?;
        s.serialize_entry("finance", &w.finance)?;
        s.serialize_entry("derivatives", &w.derivatives)?;
        s.serialize_entry("market_regime", &w.market_regime)?;
        s.serialize_entry("market_psychology", &w.market_psychology)?;
        s.serialize_entry("politics_events", &w.politics_events)?;
        s.serialize_entry("politics_calendar", &w.politics_calendar)?;
        s.serialize_entry("economic_shocks", &w.economic_shocks)?;
        s.serialize_entry("rng", &w.rng)?;
        s.serialize_entry("company_ema", &w.finance.market.companies.iter().map(|r|r.asset.live.as_ref().and_then(|v|v.ema20.as_ref())).collect::<Vec<_>>())?;
        s.serialize_entry("commodity_ema", &w.finance.opening.commodities.iter().map(|r|r.asset.live.as_ref().and_then(|v|v.ema20.as_ref())).collect::<Vec<_>>())?;
        s.serialize_entry("crypto_ema", &w.finance.market.cryptos.iter().map(|r|r.asset.live.as_ref().and_then(|v|v.ema20.as_ref())).collect::<Vec<_>>())?;
        s.serialize_entry("commodity_quantity_histories", &w.finance.opening.commodities.iter().map(|r|r.asset.quantities.as_ref().map(|q|&q.histories)).collect::<Vec<_>>())?;
        s.serialize_entry("product_quantity_histories", &w.finance.opening.products.iter().map(|r|&r.asset.quantities.histories).collect::<Vec<_>>())?;
        s.end()
    }
}
pub fn fingerprint(w: &GenesisWorld) -> String {
    let mut output = HashWriter(Sha256::new());
    serde_json::to_writer(&mut output, &State(w)).expect("finite original world");
    format!("{:x}", output.0.finalize())
}
pub fn shape(w: &GenesisWorld) -> Value {
    let mut buffers:std::collections::BTreeMap<&str,[usize;5]>=Default::default();
    macro_rules! buffer {($name:expr,$values:expr,$limit:expr,$point:ty)=>{{
        let values=&$values;let counts=buffers.entry($name).or_default();
        counts[0]+=1;counts[1]+=values.len();counts[2]+=values.capacity();
        counts[3]+=values.capacity()*std::mem::size_of::<$point>();counts[4]+=$limit;
    }};}
    for r in &w.finance.funds {buffer!("fund_aum",r.asset.aum_history,1040,(f64,String,String));}
    for r in &w.finance.bonds.bonds {buffer!("bond_prices",r.historie,520,(f64,String,String));}
    for h in w.finance.opening.macro_history.values().chain(w.finance.opening.global_macro_history.values()) {buffer!("macro",h,520,(f64,String,String));}
    for h in &w.finance.opening.forex_history {buffer!("forex",h.points,520,kocak_engine::real_state::Point);}
    for r in &w.finance.market.companies {buffer!("positioning",r.asset.open_interest_history,260,(f64,f64));}
    for r in &w.finance.market.cryptos {buffer!("positioning",r.asset.open_interest_history,260,(f64,f64));}
    for r in &w.finance.opening.commodities {buffer!("positioning",r.asset.open_interest_history,260,(f64,f64));}
    buffer!("wealth",w.finance.opening.player.wealth_history,520,(f64,String));
    buffer!("realized",w.finance.opening.player.realisierte_guv_historie,2000,(String,f64));
    buffer!("gli",w.finance.opening.gli_history,520,f64);
    let mut prices = (0usize,0usize);
    macro_rules! prices { ($rows:expr) => { for r in $rows { prices.0 += r.asset.historie.len(); prices.1 += r.asset.historie.capacity(); } }; }
    prices!(&w.finance.market.companies); prices!(&w.finance.market.cryptos);
    prices!(&w.finance.market.indices); prices!(&w.finance.opening.commodities);
    prices!(&w.finance.funds); prices!(&w.derivatives);
    let mut dense = (0usize,0usize,0usize);
    let mut add = |s: &kocak_engine::real_state::Series| { dense.0+=s.len(); dense.1+=s.capacity(); dense.2+=1; };
    for r in &w.finance.market.companies { if let Some(a)=&r.asset.activity {
        for q in a.company_input_history.values().chain(a.company_output_history.values()) { add(&q.history); }
    }}
    for c in &w.finance.opening.countries { if let Some(a)=&c.values.activity {
        for h in a.regional_history.values() { for s in h.values() { add(s); } }
        add(&a.import_dependency_history); add(&a.export_strength_history); add(&a.trade_balance_history);
    }}
    json!({"price_point_bytes":std::mem::size_of::<kocak_engine::daily_types::PricePoint>(),"price_points":prices.0,"price_capacity":prices.1,"dense_point_bytes":std::mem::size_of::<kocak_engine::real_state::Point>(),"dense_points":dense.0,"dense_capacity":dense.1,"dense_series":dense.2,"bounded_vec_histories":buffers.into_iter().map(|(name,v)|(name,json!({"buffers":v[0],"points":v[1],"capacity":v[2],"allocated_element_bytes":v[3],"combined_capacity_limit":v[4]}))).collect::<std::collections::BTreeMap<_,_>>()})
}
