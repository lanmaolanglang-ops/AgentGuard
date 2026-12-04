import collections, hashlib, json, pathlib, subprocess, tomllib, datetime
ROOT=next(p for p in pathlib.Path(__file__).resolve().parents if (p/'ui/package-lock.json').is_file())
OUT=ROOT/'.work/completion/ui-supply-chain'
OUT.mkdir(parents=True,exist_ok=True)
for filename,extra in [('cargo-metadata.json',[]),('cargo-metadata-windows.json',['--filter-platform','x86_64-pc-windows-msvc'])]:
    with (OUT/filename).open('wb') as stream:
        subprocess.run(['cargo','metadata','--locked','--manifest-path',str(ROOT/'ui/src-tauri/Cargo.toml'),'--format-version','1',*extra],check=True,stdout=stream)
def read_json(path):
    raw=path.read_bytes()
    return json.loads(raw.decode('utf-16' if raw.startswith((b'\xff\xfe',b'\xfe\xff')) else 'utf-8-sig'))
def sha(path): return hashlib.sha256(path.read_bytes()).hexdigest()
metadata=read_json(OUT/'cargo-metadata.json')
win=read_json(OUT/'cargo-metadata-windows.json')
active={node['id'] for node in win['resolve']['nodes']}
lock=tomllib.loads((ROOT/'ui/src-tauri/Cargo.lock').read_text())
by={(p['name'],p['version']):p for p in metadata['packages']}
rows=[]
for package in lock['package']:
    p=by[(package['name'],package['version'])]
    manifest=pathlib.Path(p['manifest_path']); crate_root=manifest.parent
    scripts=[t['src_path'] for t in p['targets'] if 'custom-build' in t['kind']]
    cache=crate_root.parents[1].parent/'cache'/crate_root.parent.name/f"{p['name']}-{p['version']}.crate" if p['source'] else None
    license_files=[]
    for path in crate_root.iterdir():
        if path.is_file() and any(path.name.upper().startswith(prefix) for prefix in ['LICENSE','LICENCE','COPYING','NOTICE']):
            license_files.append({'file':path.name,'sha256':sha(path),'bytes':path.stat().st_size})
    rows.append({'name':p['name'],'version':p['version'],'source':p['source'],'lock_checksum':package.get('checksum'),
      'archive_sha256':sha(cache) if cache and cache.is_file() else None,
      'checksum_match':sha(cache)==package.get('checksum') if cache and cache.is_file() else None,
      'license':p['license'],'license_file':p['license_file'],'license_files':license_files,'repository':p['repository'],
      'active_windows':p['id'] in active,'links':p.get('links'),
      'build_scripts':[{'file':str(pathlib.Path(s).relative_to(crate_root)).replace('\\','/'),'sha256':sha(pathlib.Path(s))} for s in scripts],
      'proc_macro':any('proc-macro' in t['kind'] for t in p['targets']),
      'ffi_surface_indicator':bool(p.get('links') or p['name'].endswith('-sys') or p['name'].startswith(('windows','webview2','objc2','jni','ndk'))),
      'resolved_features':next((n['features'] for n in win['resolve']['nodes'] if n['id']==p['id']),[])})
external=[p for p in rows if p['source']]
report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'lock_sha256':sha(ROOT/'ui/src-tauri/Cargo.lock'),
  'manifest_sha256':sha(ROOT/'ui/src-tauri/Cargo.toml'),'counts':{'total':len(rows),'external':len(external),'active_windows_external':sum(p['active_windows'] for p in external),
  'archive_checksum_match':sum(p['checksum_match'] is True for p in external),'archive_missing':sum(p['archive_sha256'] is None for p in external),
  'build_script_external':sum(bool(p['build_scripts']) for p in external),'build_script_windows_external':sum(bool(p['build_scripts']) and p['active_windows'] for p in external),
  'proc_macros_external':sum(p['proc_macro'] for p in external),'license_missing':sum(not p['license'] and not p['license_file'] for p in external)},
  'licenses':dict(collections.Counter(p['license'] for p in external)),'packages':rows}
(OUT/'cargo-inventory.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps({k:v for k,v in report.items() if k!='packages'},ensure_ascii=False,indent=2))
print('WINDOWS BUILD SCRIPTS:',', '.join(p['name']+'@'+p['version'] for p in external if p['active_windows'] and p['build_scripts']))
print('LINKS:',[(p['name'],p['version'],p['links'],p['active_windows']) for p in external if p['links']])
