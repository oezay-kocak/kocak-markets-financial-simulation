//! Versioned three-block payload inside the existing atomic SQLite save row.
use super::*;
use std::io::{BufWriter,Cursor};
use serde::ser::SerializeMap;
const MAGIC:&[u8;8]=b"KMS2CP01";
const HEADER:usize=8+4+3*20;
#[path="checkpoint_readback.rs"]
mod readback;

// Exhaustive patterns deliberately fail compilation when a model grows. The
// rest projection borrows all other state and keeps the original field names.
struct Rest<'a>(&'a GenesisWorld);
impl Serialize for Rest<'_>{fn serialize<S:serde::Serializer>(&self,s:S)->Result<S::Ok,S::Error>{
    let GenesisWorld{generation,daily,config,finance,derivatives,market_regime,market_psychology,politics_events,politics_calendar,economic_shocks,rng}=self.0;
    let mut m=s.serialize_map(None)?;
    if generation.is_some(){m.serialize_entry("generation",generation)?;}
    m.serialize_entry("daily",daily)?;m.serialize_entry("config",config)?;m.serialize_entry("finance",&Finance(finance))?;
    m.serialize_entry("derivatives",derivatives)?;m.serialize_entry("market_regime",market_regime)?;m.serialize_entry("market_psychology",market_psychology)?;
    m.serialize_entry("politics_events",politics_events)?;m.serialize_entry("politics_calendar",politics_calendar)?;m.serialize_entry("economic_shocks",economic_shocks)?;m.serialize_entry("rng",rng)?;m.end()
}}
struct Finance<'a>(&'a crate::finance_opening::FinanceOpening);
impl Serialize for Finance<'_>{fn serialize<S:serde::Serializer>(&self,s:S)->Result<S::Ok,S::Error>{
    let crate::finance_opening::FinanceOpening{opening,market,bonds,funds,fund_universe_complete,fund_runtime_cache_dirty}=self.0;
    let mut m=s.serialize_map(Some(6))?;m.serialize_entry("opening",&Opening(opening))?;m.serialize_entry("market",&Market(market))?;
    m.serialize_entry("bonds",bonds)?;m.serialize_entry("funds",funds)?;m.serialize_entry("fund_universe_complete",fund_universe_complete)?;m.serialize_entry("fund_runtime_cache_dirty",fund_runtime_cache_dirty)?;m.end()
}}
struct Opening<'a>(&'a crate::opening::OpeningStocks);
impl Serialize for Opening<'_>{fn serialize<S:serde::Serializer>(&self,s:S)->Result<S::Ok,S::Error>{
    let crate::opening::OpeningStocks{financial_distress,energy,resources,mergers,property,demand_planning,funded_companies,regional_trade,worldstart,datum,countries:_,commodities,products,currencies,player,waehrungen_staerke,forex_history,macro_history,gli_index,gli_history,global_macro,global_macro_history,status}=self.0;
    let mut m=s.serialize_map(None)?;
    macro_rules! optional{($($v:ident),*)=>{$(if $v.is_some(){m.serialize_entry(stringify!($v),$v)?;})*};}
    optional!(financial_distress,energy,resources,mergers,property,demand_planning,funded_companies,regional_trade,worldstart);
    m.serialize_entry("datum",datum)?;m.serialize_entry("countries",&Vec::<crate::opening::CountryOpening>::new())?;
    macro_rules! fields{($($v:ident),*)=>{$(m.serialize_entry(stringify!($v),$v)?;)*};}
    fields!(commodities,products,currencies,player,waehrungen_staerke,forex_history);
    m.serialize_entry("MAKRO_HISTORIE",macro_history)?;fields!(gli_index);m.serialize_entry("GLI_HISTORIE",gli_history)?;
    fields!(global_macro);m.serialize_entry("GLOBAL_MACRO_HISTORIE",global_macro_history)?;fields!(status);m.end()
}}
struct Market<'a>(&'a crate::market_opening::MarketOpening);
impl Serialize for Market<'_>{fn serialize<S:serde::Serializer>(&self,s:S)->Result<S::Ok,S::Error>{
    let crate::market_opening::MarketOpening{companies:_,cryptos,indices}=self.0;
    let mut m=s.serialize_map(Some(3))?;m.serialize_entry("companies",&Vec::<crate::companies::ListedCompany>::new())?;m.serialize_entry("cryptos",cryptos)?;m.serialize_entry("indices",indices)?;m.end()
}}
#[derive(Serialize)]struct Envelope<'a>{version:i32,world:Rest<'a>,runtime:RuntimeRef<'a>}
struct Count<W>{inner:W,n:usize,limit:usize}
impl<W:Write> Write for Count<W>{
    fn write(&mut self,b:&[u8])->std::io::Result<usize>{if b.len()>self.limit-self.n{return Err(std::io::Error::other("Spielstand überschreitet die unterstützte Größe."));}let n=self.inner.write(b)?;self.n+=n;Ok(n)}
    fn flush(&mut self)->std::io::Result<()>{self.inner.flush()}
}
fn packed<T:Serialize>(v:&T,binary:bool,level:Compression,limit:usize)->Result<(Vec<u8>,usize),String>{
    // Count before buffering, so the original expanded-size limit rejects an
    // oversized write before retaining it. One reusable block per sequential
    // stream; no complete uncompressed world or background writer.
    let mut w=Count{inner:BufWriter::with_capacity(64*1024,GzEncoder::new(Vec::new(),level)),n:0,limit};
    crate::checkpoint_view::with_save_view(||{
        if binary{v.serialize(&mut rmp_serde::Serializer::new(&mut w).with_struct_map().with_human_readable()).map_err(data_error)}
        else{serde_json::to_writer(&mut w,v).map_err(data_error)}
    })?;
    let n=w.n;
    // into_inner reports buffered write errors; finish still completes gzip
    // before the unchanged full readback and atomic SQLite transaction.
    let encoder=w.inner.into_inner().map_err(data_error)?;
    Ok((encoder.finish().map_err(data_error)?,n))
}
fn build(w:&GenesisWorld,level:Compression)->Result<[(Vec<u8>,usize);3],String>{
    let rest=packed(&Envelope{version:VERSION,world:Rest(w),runtime:RuntimeRef::capture(w)},false,level,MAX_EXPANDED as usize)?;
    let co=packed(&w.finance.market.companies,true,level,MAX_EXPANDED as usize-rest.1)?;
    let ct=packed(&w.finance.opening.countries,true,level,MAX_EXPANDED as usize-rest.1-co.1)?;
    Ok([rest,co,ct])
}
pub(super) fn encode(w:&GenesisWorld)->Result<Vec<u8>,String>{
    if !w.daily.player_events.is_empty(){return Err("Bitte erst die Tagesabrechnung abschließen.".into());}
    let start=Instant::now();let mut blocks=build(w,Compression::fast())?;
    let size=|b:&[(Vec<u8>,usize);3]|HEADER+b.iter().map(|v|v.0.len()).sum::<usize>();
    if size(&blocks)>MAX_COMPRESSED{drop(blocks);blocks=build(w,Compression::default())?;}
    let len=size(&blocks);if len>MAX_COMPRESSED{return Err("Der Spielstand überschreitet die unterstützte Größe.".into());}
    let mut out=Vec::with_capacity(len);out.extend_from_slice(MAGIC);out.extend_from_slice(&3u32.to_le_bytes());
    for(i,(compressed,expanded))in blocks.iter().enumerate(){out.extend_from_slice(&(i as u32+1).to_le_bytes());out.extend_from_slice(&(*expanded as u64).to_le_bytes());out.extend_from_slice(&(compressed.len()as u64).to_le_bytes());}
    for(b,_)in blocks{out.extend_from_slice(&b);}profile("save_compact_encoding",start);
    let start=Instant::now();let expanded=expand(&out)?;
    let checked=readback::rebuild(&expanded,true)?;readback::dispose(checked,true)?;
    profile("save_roundtrip_validation",start);
    Ok(out)
}
pub(super) fn expand(payload:&[u8])->Result<[Vec<u8>;3],String>{
    if payload.len()<HEADER||payload.len()>MAX_COMPRESSED||payload.get(..8)!=Some(MAGIC.as_slice())||payload[8..12]!=3u32.to_le_bytes(){return Err(data_error("Ungültiger kompakter Spielstandkopf."));}
    let(mut expanded,mut compressed)=(0usize,HEADER);let mut sizes=Vec::with_capacity(3);
    for i in 0..3{
        let at=12+i*20;let kind=u32::from_le_bytes(payload[at..at+4].try_into().unwrap());
        let raw=usize::try_from(u64::from_le_bytes(payload[at+4..at+12].try_into().unwrap())).map_err(data_error)?;
        let len=usize::try_from(u64::from_le_bytes(payload[at+12..at+20].try_into().unwrap())).map_err(data_error)?;
        if kind!=i as u32+1{return Err(data_error("Unbekannter oder doppelter Speicherblock."));}
        expanded=expanded.checked_add(raw).ok_or("Ungültige Blockgröße")?;compressed=compressed.checked_add(len).ok_or("Ungültige Blockgröße")?;
        if expanded as u64>MAX_EXPANDED||compressed>payload.len(){return Err(data_error("Unzulässige Speicherblockgröße."));}sizes.push((raw,len));
    }
    if compressed!=payload.len(){return Err(data_error("Unvollständige oder zusätzliche Speicherblöcke."));}
    let mut at=HEADER;let mut blocks=Vec::with_capacity(3);
    for(raw,len)in sizes{let b=inflate_save_exact(&payload[at..at+len],raw)?;if b.len()!=raw{return Err(data_error("Unstimmige entpackte Blockgröße."));}blocks.push(b);at+=len;}
    blocks.try_into().map_err(|_|"Unvollständiger Spielstand".into())
}

// Allocation-free token guard: constrain nesting/container counts and reject
// non-finite floats even in ignored fields before the typed decoder sees them.
fn binary_guard(bytes:&[u8])->Result<(),String>{
    fn take<'a>(b:&'a[u8],p:&mut usize,n:usize)->Result<&'a[u8],String>{let end=p.checked_add(n).ok_or("Überlauf im Binärblock")?;let v=b.get(*p..end).ok_or("Unvollständiger Binärblock")?;*p=end;Ok(v)}
    fn length(b:&[u8],p:&mut usize,n:usize)->Result<usize,String>{Ok(take(b,p,n)?.iter().fold(0usize,|a,x|(a<<8)|*x as usize))}
    fn value(b:&[u8],p:&mut usize,depth:usize)->Result<(),String>{
        if depth>128{return Err("Zu tiefer Speicherblock".into());}let tag=take(b,p,1)?[0];
        let mut items=0usize;
        match tag{
            0x00..=0x7f|0xc0|0xc2|0xc3|0xe0..=0xff=>(),
            0x80..=0x8f=>items=(tag&15)as usize*2,0x90..=0x9f=>items=(tag&15)as usize,
            0xa0..=0xbf=>{std::str::from_utf8(take(b,p,(tag&31)as usize)?).map_err(data_error)?;},
            0xc4..=0xc6=>{let n=length(b,p,1usize<<(tag-0xc4))?;take(b,p,n)?;},
            0xca=>{let f=f32::from_be_bytes(take(b,p,4)?.try_into().unwrap());if !f.is_finite(){return Err("Nicht endliche Zahl im Spielstand".into());}},
            0xcb=>{let f=f64::from_be_bytes(take(b,p,8)?.try_into().unwrap());if !f.is_finite(){return Err("Nicht endliche Zahl im Spielstand".into());}},
            0xcc..=0xcf=>{take(b,p,1usize<<(tag-0xcc))?;},0xd0..=0xd3=>{take(b,p,1usize<<(tag-0xd0))?;},
            0xd9..=0xdb=>{let n=length(b,p,1usize<<(tag-0xd9))?;std::str::from_utf8(take(b,p,n)?).map_err(data_error)?;},
            0xdc|0xdd=>items=length(b,p,if tag==0xdc{2}else{4})?,
            0xde|0xdf=>items=length(b,p,if tag==0xde{2}else{4})?.checked_mul(2).ok_or("Überlauf im Binärblock")?,
            _=>return Err("Nicht unterstützter Binärtyp im Spielstand".into()),
        }
        if items>b.len()-*p{return Err("Unvollständiger Binärblock".into());}
        for _ in 0..items{value(b,p,depth+1)?;}Ok(())
    }
    let mut p=0;value(bytes,&mut p,0)?;if p!=bytes.len(){return Err("Zusätzliche Daten im Binärblock".into());}Ok(())
}
fn companies(b:&[u8])->Result<Vec<crate::companies::ListedCompany>,String>{
    company_rows(b,false)
}
fn company_rows(b:&[u8],reserve:bool)->Result<Vec<crate::companies::ListedCompany>,String>{
    binary_guard(b)?;let mut d=rmp_serde::Deserializer::new(Cursor::new(b)).with_human_readable();d.set_max_depth(128);
    let v=rows::company_rows(&mut d,reserve).map_err(data_error)?;if d.get_ref().position()!=b.len()as u64{return Err("Zusätzliche Firmendaten".into());}Ok(v)
}
fn countries(b:&[u8])->Result<Vec<crate::opening::CountryOpening>,String>{
    country_rows(b,false)
}
fn country_rows(b:&[u8],reserve:bool)->Result<Vec<crate::opening::CountryOpening>,String>{
    binary_guard(b)?;let mut d=rmp_serde::Deserializer::new(Cursor::new(b)).with_human_readable();d.set_max_depth(128);
    let v=rows::country_rows(&mut d,reserve).map_err(data_error)?;if d.get_ref().position()!=b.len()as u64{return Err("Zusätzliche Länderdaten".into());}Ok(v)
}
pub(super) fn decode(b:&[Vec<u8>;3])->Result<GenesisWorld,String>{
    let start=Instant::now();
    let (rest,co,ct)=std::thread::scope(|scope|{
        let a=std::thread::Builder::new().name("save-companies".into()).spawn_scoped(scope,||companies(&b[1]));
        let c=std::thread::Builder::new().name("save-countries".into()).spawn_scoped(scope,||countries(&b[2]));
        let rest={let _clock=ClockReadScope::new();serde_json::from_slice::<OwnedCheckpoint>(&b[0]).map_err(data_error)};
        let co=match a{Ok(h)=>h.join().map_err(|_|"Firmenleser fehlgeschlagen".to_owned()).and_then(|v|v),Err(_)=>companies(&b[1])};
        let ct=match c{Ok(h)=>h.join().map_err(|_|"Länderleser fehlgeschlagen".to_owned()).and_then(|v|v),Err(_)=>countries(&b[2])};(rest,co,ct)
    });
    let mut p=rest?;if p.version!=VERSION||!p.world.finance.market.companies.is_empty()||!p.world.finance.opening.countries.is_empty(){return Err("Widersprüchliche Speicherblöcke".into());}
    p.world.finance.market.companies=co?;p.world.finance.opening.countries=ct?;profile("compact_deserialize",start);
    let start=Instant::now();p.runtime.restore(&mut p.world)?;validate(&mut p.world)?;profile("compact_restore_validation",start);Ok(p.world)
}

#[cfg(test)]
#[path="checkpoint_compact_tests.rs"]mod tests;

#[cfg(test)]
#[path="checkpoint_save_buffer_tests.rs"]mod save_buffer_tests;
