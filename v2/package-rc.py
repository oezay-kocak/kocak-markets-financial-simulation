from pathlib import Path
import zipfile, hashlib, shutil, json, struct, re
root=Path.cwd()
release=root/'target/release'
names=['kocak-desktop.exe','duckdb.dll','WebView2Loader.dll']
files={name:release/name for name in names}
files['QUICK-START.txt']=root/'QUICK-START.txt'
for f in (root/'rc-notices').rglob('*'):
    if f.is_file(): files['notices/'+f.relative_to(root/'rc-notices').as_posix()]=f
for name in names:
    data=files[name].read_bytes()
    pe=struct.unpack_from('<I',data,60)[0]
    assert data[pe:pe+4]==b'PE\0\0' and struct.unpack_from('<H',data,pe+4)[0]==0x8664,name
    profile=str(Path.home()).casefold()
    assert all(p not in data.lower() for x in (profile,profile.replace(chr(92),'/')) for p in (x.encode(),x.encode('utf-16le'))), name+' contains a private build path'
assert hashlib.sha256(files['duckdb.dll'].read_bytes()).hexdigest()=='bc68fcd80f618374fa6f2b4fb7215fdde2977b620a8d2324713c68e26b2f54f0'
folder=root/'private-candidate'
folder.mkdir(exist_ok=True)
archive=folder/'Kocak-Markets-2-Windows-x64-RC2-verified.zip'
with zipfile.ZipFile(archive,'w',zipfile.ZIP_DEFLATED,compresslevel=5) as z:
    for name,p in sorted(files.items()):z.write(p,name)
unpacked=root/'fresh-unpack-rc2-verified'
unpacked.mkdir(exist_ok=False)
with zipfile.ZipFile(archive) as z:
    assert z.testzip() is None and set(z.namelist())==set(files)
    z.extractall(unpacked)
for name,p in files.items():
    assert hashlib.sha256((unpacked/name).read_bytes()).digest()==hashlib.sha256(p.read_bytes()).digest()
digest=hashlib.sha256(archive.read_bytes()).hexdigest()
archive.with_suffix('.zip.sha256').write_text(f'{digest}  {archive.name}\n',encoding='ascii')
print(json.dumps(dict(bytes=archive.stat().st_size,sha256=digest,files=len(files))))

