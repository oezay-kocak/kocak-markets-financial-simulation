use super::*;
use serde_json::json;
fn lab()->std::path::PathBuf{
    let plan=std::env::var("KM_STORAGE_PLAN").unwrap();assert!(plan.contains("w86-manual-save"));
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join(plan).parent().unwrap().to_owned()
}
// Exact pre-W86 writer, scoped to tests; shares only the original save view.
fn original<T:Serialize>(v:&T,binary:bool,level:Compression,limit:usize)->Result<(Vec<u8>,usize),String>{
    let mut w=Count{inner:GzEncoder::new(Vec::new(),level),n:0,limit};
    crate::checkpoint_view::with_save_view(||{
        if binary{v.serialize(&mut rmp_serde::Serializer::new(&mut w).with_struct_map().with_human_readable()).map_err(data_error)}
        else{serde_json::to_writer(&mut w,v).map_err(data_error)}
    })?;
    let n=w.n;Ok((w.inner.finish().map_err(data_error)?,n))
}
#[test]
fn w86_buffered_streams_preserve_full_checkpoint_and_continuation(){
    let lab=lab();let(w,_)=inspect_readonly(&lab.join("native-01/session/current-world.sqlite")).unwrap();
    let start=Instant::now();let old=[
        original(&Envelope{version:VERSION,world:Rest(&w),runtime:RuntimeRef::capture(&w)},false,Compression::fast(),MAX_EXPANDED as usize).unwrap(),
        original(&w.finance.market.companies,true,Compression::fast(),MAX_EXPANDED as usize).unwrap(),
        original(&w.finance.opening.countries,true,Compression::fast(),MAX_EXPANDED as usize).unwrap(),
    ];let original_ms=start.elapsed().as_secs_f64()*1000.;
    let before=super::tests::fingerprint(&w);let start=Instant::now();let payload=encode(&w).unwrap();let buffered_with_readback_ms=start.elapsed().as_secs_f64()*1000.;
    assert_eq!(before,super::tests::fingerprint(&w),"Saving must not modify the live world");
    let new=expand(&payload).unwrap();let mut old_raw=Vec::new();let mut gzip_equal=true;
    for(i,(p,n))in old.iter().enumerate(){let raw=inflate_save_exact(p,*n).unwrap();assert_eq!(raw,new[i],"All serialized bytes, numeric bits and ordering must be identical in block {i}");old_raw.push(raw);let (_,_,new_p)=block(&payload,i);gzip_equal&=p.as_slice()==new_p;}
    let old_raw:[Vec<u8>;3]=old_raw.try_into().unwrap();let mut a=decode(&old_raw).unwrap();let mut b=decode(&new).unwrap();drop(w);drop(old_raw);drop(new);drop(old);drop(payload);
    let initial=super::tests::fingerprint(&a);assert_eq!(initial,super::tests::fingerprint(&b));
    for _ in 0..24{crate::world_clock::hour(&mut a).unwrap();crate::world_clock::hour(&mut b).unwrap();}
    let continued=super::tests::fingerprint(&a);assert_eq!(continued,super::tests::fingerprint(&b));
    std::fs::write(lab.join("EXACTNESS.json"),serde_json::to_vec_pretty(&json!({"passed":true,"three_uncompressed_blocks_byte_equal":true,"gzip_byte_equal":gzip_equal,"full_runtime_rng_order_initial":initial,"after24_hours":continued,"live_world_unchanged":true,"original_encoding_ms":original_ms,"buffered_encoding_with_readback_ms":buffered_with_readback_ms})).unwrap()).unwrap();
}
fn block(payload:&[u8],i:usize)->(usize,usize,&[u8]){
    let at=12+i*20;let raw=u64::from_le_bytes(payload[at+4..at+12].try_into().unwrap())as usize;
    let n=u64::from_le_bytes(payload[at+12..at+20].try_into().unwrap())as usize;
    let start=HEADER+(0..i).map(|j|u64::from_le_bytes(payload[24+j*20..32+j*20].try_into().unwrap())as usize).sum::<usize>();
    (raw,n,&payload[start..start+n])
}
#[test]
fn w86_buffer_limits_flush_failures_and_exact_numbers(){
    for binary in [false,true]{for level in [Compression::fast(),Compression::default()]{
        let v=vec![("Unicode Ω 日本",-0.0f64,f64::from_bits(1),1e200);100];
        let(a,n)=original(&v,binary,level,MAX_EXPANDED as usize).unwrap();let(b,m)=packed(&v,binary,level,MAX_EXPANDED as usize).unwrap();
        assert_eq!(n,m);assert_eq!(inflate_save_exact(&a,n).unwrap(),inflate_save_exact(&b,m).unwrap());
        assert!(packed(&v,binary,level,n-1).is_err());assert!(packed(&v,binary,level,0).is_err());
        assert!(packed(&v,binary,level,n).is_ok());
    }}
    struct Fail;impl Write for Fail{fn write(&mut self,_:&[u8])->std::io::Result<usize>{Err(std::io::Error::other("write failed"))}fn flush(&mut self)->std::io::Result<()>{Err(std::io::Error::other("flush failed"))}}
    let mut writer=Count{inner:BufWriter::with_capacity(64*1024,Fail),n:0,limit:3};writer.write_all(b"abc").unwrap();assert!(writer.write_all(b"d").is_err());assert_eq!(writer.n,3);assert!(writer.inner.into_inner().is_err());
    struct Invalid;impl Serialize for Invalid{fn serialize<S:serde::Serializer>(&self,_:S)->Result<S::Ok,S::Error>{Err(serde::ser::Error::custom("invalid state"))}}
    assert!(packed(&Invalid,false,Compression::fast(),100).is_err());
}
