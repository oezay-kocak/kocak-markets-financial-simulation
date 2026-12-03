//! Temporary save verification only. Every field is reconstructed and checked;
//! the normal load reader and the wire format remain unchanged.
use super::*;
pub(super) fn rebuild(b:&[Vec<u8>;3],parallel:bool)->Result<GenesisWorld,String>{
    let started=Instant::now();
    let left=||company_rows(&b[1],true);let right=||country_rows(&b[2],true);
    let (rest,co,ct)=std::thread::scope(|scope|{
        let a=if parallel{std::thread::Builder::new().name("verify-companies".into()).spawn_scoped(scope,&left).ok()}else{None};
        let c=if parallel{std::thread::Builder::new().name("verify-countries".into()).spawn_scoped(scope,&right).ok()}else{None};
        let rest={let _clock=ClockReadScope::new();serde_json::from_slice::<OwnedCheckpoint>(&b[0]).map_err(data_error)};
        let co=match a{Some(h)=>h.join().map_err(|_|"Save verification reader failed.".to_owned()).and_then(|r|r),None=>left()};
        let ct=match c{Some(h)=>h.join().map_err(|_|"Save verification reader failed.".to_owned()).and_then(|r|r),None=>right()};
        (rest,co,ct)
    });
    let mut p=rest?;
    if p.version!=VERSION||!p.world.finance.market.companies.is_empty()||!p.world.finance.opening.countries.is_empty(){return Err("Widersprüchliche Speicherblöcke".into());}
    p.world.finance.market.companies=co?;p.world.finance.opening.countries=ct?;
    profile("save_verify_rebuild",started);
    let started=Instant::now();p.runtime.restore(&mut p.world)?;validate(&mut p.world)?;profile("save_verify_models",started);Ok(p.world)
}
pub(super) fn dispose(mut world:GenesisWorld,parallel:bool)->Result<(),String>{
    let started=Instant::now();
    let co=std::mem::take(&mut world.finance.market.companies);
    let ct=std::mem::take(&mut world.finance.opening.countries);
    let result=drop_parts(co,ct,world,parallel);profile("save_verify_dispose",started);result
}
fn drop_parts<A:Send,B:Send,R>(a:A,b:B,rest:R,parallel:bool)->Result<(),String>{
    let mut co=Some(a);let mut ct=Some(b);
    let result=std::thread::scope(|scope|{
        let a=if parallel{std::thread::Builder::new().name("verify-drop-companies".into()).spawn_scoped(scope,||drop(co.take())).ok()}else{None};
        let c=if parallel{std::thread::Builder::new().name("verify-drop-countries".into()).spawn_scoped(scope,||drop(ct.take())).ok()}else{None};
        drop(rest);
        let a=a.map(|h|h.join());let c=c.map(|h|h.join());
        if a.is_some_and(|r|r.is_err())||c.is_some_and(|r|r.is_err()){return Err("Save verification cleanup failed.".into());}Ok(())
    });
    // Unstarted jobs still own their vectors here: synchronous cleanup, not a
    // leaked or detached remainder. The validated live world was never touched.
    drop(co);drop(ct);result
}
#[cfg(test)]
#[path="checkpoint_readback_tests.rs"]
mod tests;
