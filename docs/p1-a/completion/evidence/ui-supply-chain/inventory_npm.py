"""Read lockfile and installed package metadata; never run package scripts."""
import collections, datetime, hashlib, json, pathlib, re, urllib.parse

ROOT = next(p for p in pathlib.Path(__file__).resolve().parents if (p/'ui/package-lock.json').is_file())
UI = ROOT / 'ui'
OUT = ROOT / '.work/completion/ui-supply-chain/npm-inventory.json'
OUT.parent.mkdir(parents=True, exist_ok=True)

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

lock = json.loads((UI/'package-lock.json').read_text(encoding='utf-8'))
project = json.loads((UI/'package.json').read_text(encoding='utf-8'))
packages = []
for key, meta in lock['packages'].items():
    if not key:
        continue
    folder = UI / key
    manifest = folder/'package.json'
    local = json.loads(manifest.read_text(encoding='utf-8')) if manifest.is_file() else None
    license_files = []
    native_files = []
    if local is not None:
        for path in folder.rglob('*'):
            if not path.is_file():
                continue
            relative = path.relative_to(folder).as_posix()
            if path.suffix.lower() in ('.node','.exe','.dll'):
                native_files.append({'path':relative,'bytes':path.stat().st_size,'sha256':sha(path)})
            if path.parent==folder and re.match(r'^(licen[cs]e|copying|notice)([.-]|$)',path.name,re.I):
                license_files.append({'path':relative,'sha256':sha(path)})
    scripts = local.get('scripts',{}) if local else {}
    lifecycle = {k:v for k,v in scripts.items() if k in ('preinstall','install','postinstall','prepare')}
    packages.append({'path':key,'name':key.rsplit('node_modules/',1)[-1],
        'version':meta['version'],'resolved':meta.get('resolved'),
        'registry_host':urllib.parse.urlparse(meta.get('resolved','')).hostname,
        'integrity':meta.get('integrity'),'license':meta.get('license'),
        'dev':meta.get('dev',False),'optional':meta.get('optional',False),
        'os':meta.get('os'),'cpu':meta.get('cpu'),
        'lock_has_install_script':meta.get('hasInstallScript',False),
        'installed':local is not None,
        'manifest_sha256':sha(manifest) if local else None,
        'installed_name':local.get('name') if local else None,
        'installed_version':local.get('version') if local else None,
        'installed_license':local.get('license') if local else None,
        'lifecycle_scripts':lifecycle if local else None,
        'other_scripts':{k:v for k,v in scripts.items() if k not in lifecycle} if local else None,
        'bin':local.get('bin') if local else meta.get('bin'),
        'license_files':license_files,'native_files':native_files})
direct = project['dependencies'] | project['devDependencies']
summary = {'lock_packages':len(packages),'installed_packages':sum(p['installed'] for p in packages),
    'uninstalled_packages':sum(not p['installed'] for p in packages),
    'registry_hosts':dict(collections.Counter(p['registry_host'] for p in packages)),
    'licenses':dict(collections.Counter(p['license'] for p in packages)),
    'native_files':sum(len(p['native_files']) for p in packages),
    'missing_integrity':[p['path'] for p in packages if not p['integrity']],
    'non_sha512_integrity':[p['path'] for p in packages if not (p['integrity'] or '').startswith('sha512-')],
    'local_version_mismatches':[p['path'] for p in packages if p['installed'] and p['installed_version']!=p['version']],
    'direct_versions_exact':all(re.fullmatch(r'\d+\.\d+\.\d+(?:[-+].+)?',v) for v in direct.values()),
    'lock_install_script_packages':[p['name'] for p in packages if p['lock_has_install_script']],
    'local_lifecycle_scripts':{p['name']:p['lifecycle_scripts'] for p in packages if p['lifecycle_scripts']}}
value={'captured_at':datetime.datetime.now(datetime.timezone.utc).isoformat(),
    'scope':'read-only lockfile and installed package metadata; no package import or lifecycle execution',
    'package_json_sha256':sha(UI/'package.json'),'package_lock_sha256':sha(UI/'package-lock.json'),
    'project_scripts':project['scripts'],'direct_dependencies':direct,'summary':summary,'packages':packages,
    'limitations':['Lock SRI values were inventoried, not independently compared with downloaded tarballs in this step.',
        'Uninstalled platform optional packages were read only from the lock; their tarball contents and scripts were not inspected.',
        'Native binary hashes identify the local candidates, not reproducible-build or signature attestations.',
        'License fields and license files are inventoried without a legal compliance determination.',
        'Known-vulnerability database scan is a separate report.']}
OUT.parent.mkdir(parents=True,exist_ok=True)
OUT.write_text(json.dumps(value,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
print(json.dumps(summary,ensure_ascii=True))
