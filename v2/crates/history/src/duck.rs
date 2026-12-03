//! Narrow RAII wrapper around the pinned DuckDB 1.4.4 public C ABI.
//! Layout/signatures checked against the release's duckdb.h (see provenance).
use libloading::Library;
use serde_json::Value;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    path::Path,
    ptr,
};
type Handle = *mut c_void;
type State = u32;
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct ResultRaw {
    columns: u64,
    rows: u64,
    changed: u64,
    column_ptr: Handle,
    error: *mut c_char,
    internal: Handle,
}
#[repr(C)]
struct Date {
    days: i32,
}
macro_rules! api {
    ($($name:ident($($arg:ty),*) -> $ret:ty;)+) => {
        struct Api { _library:Library, $($name:unsafe extern "C" fn($($arg),*)->$ret,)+ }
        impl Api { fn load(path:&Path)->Result<Self,String>{
            // SAFETY: only the configured application resource, pinned and
            // hashed at acquisition; the library outlives all function pointers.
            unsafe {
                let library=Library::new(path).map_err(|e|format!("DuckDB-Bibliothek fehlt oder ist nicht ladbar: {e}"))?;
                $(let $name=*library.get::<unsafe extern "C" fn($($arg),*)->$ret>(concat!(stringify!($name),"\0").as_bytes()).map_err(|e|e.to_string())?;)+
                Ok(Self {_library:library,$($name,)+})
            }
        }}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p39_column_blocks_match_scalar_values_coercions_and_errors_at_scale() {
        use serde_json::json;
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let db=Duck::open(&root.join(".cache/duckdb/1.4.4/duckdb.dll")).unwrap();
        db.exec("CREATE TABLE scalar (id BIGINT, n INTEGER, value DOUBLE, day DATE, text VARCHAR); CREATE TABLE blocks AS SELECT * FROM scalar").unwrap();
        let types=vec!["BIGINT".into(),"INTEGER".into(),"DOUBLE".into(),"DATE".into(),"VARCHAR".into()];
        for factor in [1,2,4] {
            db.exec("DELETE FROM scalar; DELETE FROM blocks").unwrap();
            let rows:Vec<_>=(0..4097*factor).map(|i|vec![json!(i),if i%127==0{Value::Null}else{json!([i32::MIN,0,i32::MAX][i%3])},if i%63==0{Value::Null}else if i%11==0{json!(9007199254740993_i64)}else{json!([-0.0,0.010000000000000002,-1.25][i%3])},if i%17==0{Value::Null}else{json!((chrono::NaiveDate::from_ymd_opt(1992,2,1).unwrap()+chrono::Duration::days((i%43) as i64)).to_string())},if i%65==0{Value::Null}else{json!(format!("Ω\0'\n{}{}",i,"x".repeat(i%31)))}]).collect();
            let start=std::time::Instant::now();db.append("scalar",&types,&rows).unwrap();let old=start.elapsed().as_secs_f64()*1000.;
            let start=std::time::Instant::now();db.append_publisher_rows("blocks",&types,rows.iter().map(Vec::as_slice)).unwrap();let new=start.elapsed().as_secs_f64()*1000.;
            assert_eq!(serde_json::to_vec(&db.query("SELECT * FROM blocks ORDER BY id").unwrap()).unwrap(),serde_json::to_vec(&db.query("SELECT * FROM scalar ORDER BY id").unwrap()).unwrap());
            println!("{}",json!({"p39_append_factor":factor,"rows":rows.len(),"scalar_ms":old,"blocks_ms":new,"exact":true}));
        }
        db.exec("DELETE FROM scalar; DELETE FROM blocks").unwrap();
        let rows=vec![vec![json!(1),json!(1.6),json!("1.25"),json!("1992-02-29T00:00:00"),json!(42)];600];
        db.append("scalar",&types,&rows).unwrap();
        db.append_publisher_rows("blocks",&types,rows.iter().map(Vec::as_slice)).unwrap();
        assert_eq!(db.query("SELECT * FROM blocks").unwrap(),db.query("SELECT * FROM scalar").unwrap(),"coercible rows use the scalar fallback");
        db.exec("CREATE TABLE invalid (day DATE)").unwrap();
        let invalid=vec![vec![json!("bad")];300];
        assert!(db.append_publisher_rows("invalid",&["DATE".into()],invalid.iter().map(Vec::as_slice)).is_err());
        let incomplete=vec![vec![];300];
        assert!(db.append_publisher_rows("invalid",&["DATE".into()],incomplete.iter().map(Vec::as_slice)).unwrap_err().contains("Unvollständige"));
    }
    #[test]
    fn p35_borrowed_append_preserves_values_dates_boundaries_and_errors() {
        let library = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(".cache/duckdb/1.4.4/duckdb.dll");
        let db = Duck::open(&library).unwrap();
        db.exec("CREATE TABLE borrowed (n BIGINT, text VARCHAR, value DOUBLE, day DATE)")
            .unwrap();
        let rows: Vec<_> = (0..80)
            .map(|i| {
                vec![
                    Value::from(i),
                    Value::from("Ω\0'"),
                    Value::from(0.010000000000000002),
                    Value::from(
                        (chrono::NaiveDate::from_ymd_opt(1992, 2, 1).unwrap()
                            + chrono::Duration::days(i % 40))
                        .to_string(),
                    ),
                ]
            })
            .collect();
        db.append_rows(
            "borrowed",
            &[
                "BIGINT".into(),
                "VARCHAR".into(),
                "DOUBLE".into(),
                "DATE".into(),
            ],
            rows[..40].iter().chain(&rows[40..]).map(Vec::as_slice),
        )
        .unwrap();
        assert_eq!(
            db.query("SELECT * FROM borrowed ORDER BY n").unwrap(),
            rows,
            "borrowed batches preserve NUL, numeric bits, order and more than 32 date identities"
        );
        db.exec("CREATE TABLE invalid (day DATE)").unwrap();
        assert!(
            db.append_rows(
                "invalid",
                &["DATE".into()],
                [vec![Value::from("invalid")]].iter().map(Vec::as_slice)
            )
            .is_err()
        );
        assert!(
            db.append_rows(
                "invalid",
                &["DATE".into()],
                [vec![]].iter().map(Vec::as_slice)
            )
            .unwrap_err()
            .contains("Unvollständige")
        );
    }
    #[test]
    fn p10_c_api_preserves_null_unicode_text_and_ieee_double() {
        let library = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(".cache/duckdb/1.4.4/duckdb.dll");
        let db = Duck::open(&library).unwrap();
        db.exec("CREATE TABLE sample (text VARCHAR, number DOUBLE, day DATE, absent DOUBLE)")
            .unwrap();
        let text = "text\0Ω'\n\"\\N";
        let number = 0.010000000000000002_f64;
        db.append(
            "sample",
            &[
                "VARCHAR".into(),
                "DOUBLE".into(),
                "DATE".into(),
                "DOUBLE".into(),
            ],
            &[vec![
                Value::from(text),
                Value::from(number),
                Value::from("1992-02-29"),
                Value::Null,
            ]],
        )
        .unwrap();
        let result = db.query("SELECT * FROM sample").unwrap();
        assert_eq!(result[0][0], text);
        assert_eq!(result[0][1].as_f64().unwrap().to_bits(), number.to_bits());
        assert_eq!(result[0][2], "1992-02-29");
        assert!(result[0][3].is_null());
        assert!(db.query("SELECT missing FROM sample").is_err());
        assert_eq!(
            db.query("SELECT count(*)::BIGINT FROM sample").unwrap()[0][0],
            1
        );
    }
}
api! {
    duckdb_library_version()->*const c_char;
    duckdb_open(*const c_char,*mut Handle)->State;
    duckdb_close(*mut Handle)->();
    duckdb_connect(Handle,*mut Handle)->State;
    duckdb_disconnect(*mut Handle)->();
    duckdb_query(Handle,*const c_char,*mut ResultRaw)->State;
    duckdb_destroy_result(*mut ResultRaw)->();
    duckdb_result_error(*mut ResultRaw)->*const c_char;
    duckdb_column_count(*mut ResultRaw)->u64;
    duckdb_column_type(*mut ResultRaw,u64)->u32;
    duckdb_result_chunk_count(ResultRaw)->u64;
    duckdb_result_get_chunk(ResultRaw,u64)->Handle;
    duckdb_destroy_data_chunk(*mut Handle)->();
    duckdb_data_chunk_get_size(Handle)->u64;
    duckdb_data_chunk_get_vector(Handle,u64)->Handle;
    duckdb_vector_get_data(Handle)->Handle;
    duckdb_vector_get_validity(Handle)->*mut u64;
    duckdb_string_t_data(Handle)->*const c_char;
    duckdb_appender_create(Handle,*const c_char,*const c_char,*mut Handle)->State;
    duckdb_appender_destroy(*mut Handle)->State;
    duckdb_appender_close(Handle)->State;
    duckdb_appender_error(Handle)->*const c_char;
    duckdb_append_null(Handle)->State;
    duckdb_append_double(Handle,f64)->State;
    duckdb_append_int64(Handle,i64)->State;
    duckdb_append_date(Handle,Date)->State;
    duckdb_append_varchar_length(Handle,*const c_char,u64)->State;
    duckdb_appender_end_row(Handle)->State;
    duckdb_create_logical_type(u32)->Handle;
    duckdb_destroy_logical_type(*mut Handle)->();
    duckdb_create_data_chunk(*mut Handle,u64)->Handle;
    duckdb_data_chunk_reset(Handle)->();
    duckdb_data_chunk_set_size(Handle,u64)->();
    duckdb_vector_size()->u64;
    duckdb_vector_ensure_validity_writable(Handle)->();
    duckdb_vector_assign_string_element_len(Handle,u64,*const c_char,u64)->();
    duckdb_append_data_chunk(Handle,Handle)->State;
}
pub struct Duck {
    api: Api,
    db: Handle,
    connection: Handle,
}
impl Drop for Duck {
    fn drop(&mut self) {
        unsafe {
            (self.api.duckdb_disconnect)(&mut self.connection);
            (self.api.duckdb_close)(&mut self.db);
        }
    }
}
fn cstring(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|_| "Ungültiges Nullzeichen in einer Historienabfrage.".into())
}
unsafe fn message(p: *const c_char) -> String {
    if p.is_null() {
        "DuckDB-Vorgang fehlgeschlagen.".into()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}
pub fn literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
pub fn path_literal(p: &Path) -> Result<String, String> {
    #[cfg(windows)]
    {
        // Pass extended paths through the C API as well as through Rust/Win32.
        // The parent exists for both read_parquet and a new COPY destination.
        let p = p
            .parent()
            .ok_or("Ungültiger Historienpfad.")?
            .canonicalize()
            .map_err(|e| e.to_string())?
            .join(p.file_name().ok_or("Ungültiger Historienpfad.")?);
        return Ok(literal(p.to_str().ok_or("Ungültiger Historienpfad.")?));
    }
    #[cfg(not(windows))]
    Ok(literal(p.to_str().ok_or("Ungültiger Historienpfad.")?))
}
#[cfg(all(test, windows))]
#[test]
fn p16_windows_extended_path_reads_existing_parquet() {
    let Ok(path) = std::env::var("P16_LONG_PATH") else {
        return;
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    assert!(path.len() >= 260);
    let duck = Duck::open(&root.join(".cache/duckdb/1.4.4/duckdb.dll")).unwrap();
    let rows = duck
        .query(&format!(
            "SELECT count(*)::BIGINT FROM read_parquet({})",
            path_literal(Path::new(&path)).unwrap()
        ))
        .unwrap();
    assert!(rows[0][0].as_u64().unwrap() > 0);
}
impl Duck {
    pub fn open(library: &Path) -> Result<Self, String> {
        let api = Api::load(library)?;
        let mut db = ptr::null_mut();
        let mut connection = ptr::null_mut();
        // SAFETY: exact pinned C signatures; all outputs initialized. Handles
        // stay private, are never shared between concurrent operations, and
        // every successful allocation is released before the library unloads.
        unsafe {
            let version = CStr::from_ptr((api.duckdb_library_version)()).to_string_lossy();
            if version != "v1.4.4" {
                return Err(format!("Nicht unterstützte DuckDB-Bibliothek: {version}"));
            }
            if (api.duckdb_open)(ptr::null(), &mut db) != 0 {
                return Err("DuckDB konnte nicht geöffnet werden.".into());
            }
            if (api.duckdb_connect)(db, &mut connection) != 0 {
                (api.duckdb_close)(&mut db);
                return Err("DuckDB-Verbindung fehlgeschlagen.".into());
            }
        }
        let duck = Self {
            api,
            db,
            connection,
        };
        duck.exec("SET threads=1; SET memory_limit='128MB'; SET autoinstall_known_extensions=false; SET autoload_known_extensions=false; LOAD parquet;")?;
        Ok(duck)
    }
    fn with_result<T>(
        &self,
        sql: &str,
        read: impl FnOnce(&Api, &mut ResultRaw) -> Result<T, String>,
    ) -> Result<T, String> {
        let query = cstring(sql)?;
        let mut raw = ResultRaw::default();
        unsafe {
            let status = (self.api.duckdb_query)(self.connection, query.as_ptr(), &mut raw);
            let answer = if status != 0 {
                Err(message((self.api.duckdb_result_error)(&mut raw)))
            } else {
                read(&self.api, &mut raw)
            };
            (self.api.duckdb_destroy_result)(&mut raw);
            answer
        }
    }
    pub fn exec(&self, sql: &str) -> Result<(), String> {
        self.with_result(sql, |_, _| Ok(()))
    }
    pub fn query(&self, sql: &str) -> Result<Vec<Vec<Value>>, String> {
        self.with_result(sql, |api, raw| unsafe {
            let cols = (api.duckdb_column_count)(raw) as usize;
            let types: Vec<_> = (0..cols)
                .map(|c| (api.duckdb_column_type)(raw, c as u64))
                .collect();
            let mut result = Vec::new();
            // Fetch vectors, not deprecated scalar materialization: DuckDB
            // 1.4.4's legacy VARCHAR materialization truncates embedded NULs.
            // Chunk-owned data remain alive until every value has been copied.
            for index in 0..(api.duckdb_result_chunk_count)(*raw) {
                let mut chunk = (api.duckdb_result_get_chunk)(*raw, index);
                if chunk.is_null() {
                    return Err("DuckDB lieferte keinen Datenblock.".into());
                }
                let answer = (|| -> Result<(), String> {
                    let rows = (api.duckdb_data_chunk_get_size)(chunk) as usize;
                    if result.len() + rows > 100_000 {
                        return Err("Historienabfrage liefert zu viele Zeilen.".into());
                    }
                    let vectors: Vec<_> = (0..cols)
                        .map(|c| {
                            let vector = (api.duckdb_data_chunk_get_vector)(chunk, c as u64);
                            (
                                (api.duckdb_vector_get_data)(vector),
                                (api.duckdb_vector_get_validity)(vector),
                            )
                        })
                        .collect();
                    for r in 0..rows {
                        let mut row = Vec::with_capacity(cols);
                        for c in 0..cols {
                            let (data, valid) = vectors[c];
                            let value = if !valid.is_null()
                                && (*valid.add(r / 64) & (1u64 << (r % 64))) == 0
                            {
                                Value::Null
                            } else {
                                match types[c] {
                                    1 => Value::from(*data.cast::<bool>().add(r)),
                                    2 => Value::from(*data.cast::<i8>().add(r)),
                                    3 => Value::from(*data.cast::<i16>().add(r)),
                                    4 => Value::from(*data.cast::<i32>().add(r)),
                                    5 => Value::from(*data.cast::<i64>().add(r)),
                                    6 => Value::from(*data.cast::<u8>().add(r)),
                                    7 => Value::from(*data.cast::<u16>().add(r)),
                                    8 => Value::from(*data.cast::<u32>().add(r)),
                                    9 => Value::from(*data.cast::<u64>().add(r)),
                                    10 => Value::from(*data.cast::<f32>().add(r) as f64),
                                    11 => Value::from(*data.cast::<f64>().add(r)),
                                    13 => {
                                        let days = *data.cast::<i32>().add(r);
                                        let epoch =
                                            chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
                                        Value::from(
                                            epoch
                                                .checked_add_signed(chrono::Duration::days(
                                                    days as i64,
                                                ))
                                                .ok_or("Ungültiges Historien-Datum.")?
                                                .to_string(),
                                        )
                                    }
                                    17 => {
                                        // duckdb_string_t: 16 bytes, length is
                                        // the first u32 for inline and pointer forms.
                                        let string = data.cast::<u8>().add(r * 16);
                                        let size =
                                            std::ptr::read_unaligned(string.cast::<u32>()) as usize;
                                        let pointer = (api.duckdb_string_t_data)(string.cast());
                                        if size > 0 && pointer.is_null() {
                                            return Err("DuckDB lieferte ungültigen Text.".into());
                                        }
                                        let bytes = if size == 0 {
                                            &[]
                                        } else {
                                            std::slice::from_raw_parts(pointer.cast::<u8>(), size)
                                        };
                                        Value::String(
                                            String::from_utf8(bytes.to_vec())
                                                .map_err(|_| "DuckDB lieferte ungültiges UTF-8.")?,
                                        )
                                    }
                                    _ => {
                                        return Err(format!(
                                            "Nicht unterstützter DuckDB-Ergebnistyp: {}",
                                            types[c]
                                        ));
                                    }
                                }
                            };
                            row.push(value);
                        }
                        result.push(row);
                    }
                    Ok(())
                })();
                (api.duckdb_destroy_data_chunk)(&mut chunk);
                answer?;
            }
            Ok(result)
        })
    }
    pub fn append(&self, table: &str, types: &[String], rows: &[Vec<Value>]) -> Result<(), String> {
        self.append_rows(table, types, rows.iter().map(Vec::as_slice))
    }
    pub(crate) fn append_publisher_rows<'a>(
        &self, table: &str, types: &[String], rows: impl Iterator<Item=&'a [Value]> + Clone,
    ) -> Result<(),String> {
        let kinds:Vec<_>=types.iter().map(|s|match s.as_str(){"INTEGER"=>4,"BIGINT"=>5,"DOUBLE"=>11,"DATE"=>13,"VARCHAR"=>17,_=>0}).collect();
        // Imported/coercible values retain the original C appender conversion
        // and errors. Validate without retaining or copying the input rows.
        let mut count=0;
        let strict=!kinds.is_empty() && !kinds.contains(&0) && rows.clone().all(|row| {
            count+=1;
            row.len()==kinds.len() && row.iter().zip(&kinds).all(|(v,k)|v.is_null() || match k {
                4=>v.as_i64().is_some_and(|v|i32::try_from(v).is_ok()),
                5=>v.as_i64().is_some(),11=>v.is_number(),13|17=>v.is_string(),_=>false,
            })
        });
        if !strict || count<256 {return self.append_rows(table,types,rows);}
        let name=cstring(table)?;
        let mut appender=ptr::null_mut();
        // SAFETY: pinned duckdb.h signatures. The chunk owns all vectors/string
        // heaps; handles and pointers never escape this call or survive reset.
        // At most one <=2048-row chunk and that many borrowed row references.
        unsafe {
            let status=(self.api.duckdb_appender_create)(self.connection,ptr::null(),name.as_ptr(),&mut appender);
            if status!=0 {
                let err=message((self.api.duckdb_appender_error)(appender));
                if !appender.is_null(){(self.api.duckdb_appender_destroy)(&mut appender);}
                return Err(err);
            }
            let mut logical:Vec<_>=kinds.iter().map(|&k|(self.api.duckdb_create_logical_type)(k)).collect();
            let mut chunk=if logical.iter().any(|h|h.is_null()){ptr::null_mut()}else{(self.api.duckdb_create_data_chunk)(logical.as_mut_ptr(),logical.len() as u64)};
            for kind in &mut logical {(self.api.duckdb_destroy_logical_type)(kind);}
            if chunk.is_null(){(self.api.duckdb_appender_destroy)(&mut appender);return Err("DuckDB-Datenblock konnte nicht angelegt werden.".into());}
            let result=(|| {
                let capacity=(self.api.duckdb_vector_size)().min(2048) as usize;
                if capacity==0{return Err("Ungültige DuckDB-Blockgröße.".into());}
                let mut rows=rows;
                let mut batch=Vec::with_capacity(capacity);
                let mut dates=std::collections::HashMap::<&str,i32>::new();
                loop {
                    batch.clear();batch.extend(rows.by_ref().take(capacity));
                    if batch.is_empty(){break;}
                    (self.api.duckdb_data_chunk_reset)(chunk);
                    for (column,&kind) in kinds.iter().enumerate() {
                        let vector=(self.api.duckdb_data_chunk_get_vector)(chunk,column as u64);
                        (self.api.duckdb_vector_ensure_validity_writable)(vector);
                        let valid=(self.api.duckdb_vector_get_validity)(vector);
                        if valid.is_null(){return Err("DuckDB-Gültigkeitsmaske fehlt.".into());}
                        for word in 0..capacity.div_ceil(64){*valid.add(word)=u64::MAX;}
                        let data=(self.api.duckdb_vector_get_data)(vector);
                        if data.is_null(){return Err("DuckDB-Spaltenpuffer fehlt.".into());}
                        for (index,row) in batch.iter().enumerate() {
                            let value=&row[column];
                            if value.is_null(){*valid.add(index/64)&=!(1u64<<(index%64));continue;}
                            match kind {
                                4=>*data.cast::<i32>().add(index)=value.as_i64().unwrap() as i32,
                                5=>*data.cast::<i64>().add(index)=value.as_i64().unwrap(),
                                11=>*data.cast::<f64>().add(index)=value.as_f64().ok_or("Ungültiger Zahlenwert.")?,
                                13=>{
                                    let s=value.as_str().unwrap();
                                    let days=if let Some(&days)=dates.get(s){days}else{
                                        let day=kocak_engine::history::parse_date(s)?;
                                        let epoch=chrono::NaiveDate::from_ymd_opt(1970,1,1).unwrap();
                                        let days:i32=day.signed_duration_since(epoch).num_days().try_into().map_err(|_|"Ungültiges Datum.")?;
                                        if dates.len()<32{dates.insert(s,days);}days
                                    };
                                    *data.cast::<i32>().add(index)=days;
                                }
                                17=>{let s=value.as_str().unwrap();(self.api.duckdb_vector_assign_string_element_len)(vector,index as u64,s.as_ptr().cast(),s.len() as u64);}
                                _=>unreachable!(),
                            }
                        }
                    }
                    (self.api.duckdb_data_chunk_set_size)(chunk,batch.len() as u64);
                    if (self.api.duckdb_append_data_chunk)(appender,chunk)!=0{return Err(message((self.api.duckdb_appender_error)(appender)));}
                }
                if (self.api.duckdb_appender_close)(appender)!=0{return Err(message((self.api.duckdb_appender_error)(appender)));}
                Ok(())
            })();
            (self.api.duckdb_destroy_data_chunk)(&mut chunk);
            (self.api.duckdb_appender_destroy)(&mut appender);
            result
        }
    }
    pub(crate) fn append_rows<'a>(
        &self,
        table: &str,
        types: &[String],
        rows: impl IntoIterator<Item = &'a [Value]>,
    ) -> Result<(), String> {
        let name = cstring(table)?;
        let mut handle = ptr::null_mut();
        unsafe {
            let created = (self.api.duckdb_appender_create)(
                self.connection,
                ptr::null(),
                name.as_ptr(),
                &mut handle,
            );
            if created != 0 {
                let err = message((self.api.duckdb_appender_error)(handle));
                if !handle.is_null() {
                    (self.api.duckdb_appender_destroy)(&mut handle);
                }
                return Err(err);
            }
            let result = (|| {
                // Most publication batches repeat at most ten dated states.
                // Bound this per-appender lookup; no parsed date survives a call.
                let mut dates = std::collections::HashMap::<&str, i32>::new();
                for row in rows {
                    if row.len() != types.len() {
                        return Err("Unvollständige Historienzeile.".into());
                    }
                    for (value, kind) in row.iter().zip(types) {
                        let status = match value {
                            Value::Null => (self.api.duckdb_append_null)(handle),
                            Value::Number(n) if n.is_i64() => {
                                (self.api.duckdb_append_int64)(handle, n.as_i64().unwrap())
                            }
                            Value::Number(n) => (self.api.duckdb_append_double)(
                                handle,
                                n.as_f64().ok_or("Ungültiger Zahlenwert.")?,
                            ),
                            Value::String(s) if kind == "DATE" => {
                                let days = if let Some(days) = dates.get(s.as_str()) {
                                    *days
                                } else {
                                    let day = kocak_engine::history::parse_date(s)?;
                                    let epoch =
                                        chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
                                    let days = day
                                        .signed_duration_since(epoch)
                                        .num_days()
                                        .try_into()
                                        .map_err(|_| "Ungültiges Datum.")?;
                                    if dates.len() < 32 {
                                        dates.insert(s.as_str(), days);
                                    }
                                    days
                                };
                                (self.api.duckdb_append_date)(handle, Date { days })
                            }
                            Value::String(s) => (self.api.duckdb_append_varchar_length)(
                                handle,
                                s.as_ptr().cast(),
                                s.len() as u64,
                            ),
                            _ => return Err("Nicht unterstützter Historienwert.".into()),
                        };
                        if status != 0 {
                            return Err(message((self.api.duckdb_appender_error)(handle)));
                        }
                    }
                    if (self.api.duckdb_appender_end_row)(handle) != 0 {
                        return Err(message((self.api.duckdb_appender_error)(handle)));
                    }
                }
                if (self.api.duckdb_appender_close)(handle) != 0 {
                    return Err(message((self.api.duckdb_appender_error)(handle)));
                }
                Ok(())
            })();
            (self.api.duckdb_appender_destroy)(&mut handle);
            result
        }
    }
}
