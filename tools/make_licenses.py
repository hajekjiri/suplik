"""Lists licenses of the libraries inside the program. Usage: python3 -I tools/make_licenses.py > ui/licenses.txt"""
import json, subprocess, sys
from pathlib import Path
root = Path(__file__).parent.parent
used = {}
for t in ('x86_64-pc-windows-gnu', 'aarch64-apple-darwin', 'x86_64-unknown-linux-gnu'):
    m = json.loads(subprocess.check_output(['cargo', 'metadata', '--format-version=1', '--filter-platform', t], cwd=root / 'src-tauri'))
    deps, seen, todo = {n['id']: n for n in m['resolve']['nodes']}, set(), [m['resolve']['root']]
    while todo:  # only what really ends up in the program, not build tools
        i = todo.pop()
        if i in seen: continue
        seen.add(i)
        todo += [d['pkg'] for d in deps[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
    used |= {p['id']: p for p in m['packages'] if p['id'] in seen and p['source']}
texts, missing = {}, []
# Some crates are published without the text of their license; these come from their repositories.
kept = {'rust-alloc-no-stdlib': 'dropbox', 'objc2': 'madsmtm', 'dlopen2': 'OpenByteDev', 'webview2-rs': 'wravery'}
def from_repository(p):
    if p['name'] == 'libappindicator-sys': return 'libappindicator-rs'
    return next((n for n, owner in kept.items() if (p['repository'] or '').removesuffix('.git').endswith(f'{owner}/{n}')), None)
print('Šuplík obsahuje tyto knihovny a data třetích stran.\n')
for p in sorted(used.values(), key=lambda p: p['name']):
    print(f"{p['name']} {p['version']}: {p['license'] or 'viz text licence'}, {p['repository'] or ''}")
    files = [f for f in sorted(Path(p['manifest_path']).parent.iterdir()) if f.is_file() and f.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'COPYRIGHT'))]
    if not files and (n := from_repository(p)): files = [root / f'tools/licenses/{n}.txt']
    for f in files: texts.setdefault(f.read_text('utf-8', 'replace').strip(), []).append(p['name'])
    if not files: missing.append(p)
for p in missing:  # the MPL is the same for everyone
    same = next((t for t in texts if p['license'] == 'MPL-2.0' and t.startswith('Mozilla Public License Version 2.0')), None)
    if not same: sys.exit(f"No license text for {p['name']}, add it to tools/licenses.")
    texts[same].append(p['name'])
print('SQLite: volné dílo, https://sqlite.org/copyright.html\nMicrosoft WebView2 Loader: licence BSD, text níže\nVerze pro Linux navíc obsahuje WebKitGTK, GTK a související knihovny z Ubuntu 22.04 (převážně LGPL 2.1+). Jejich licence jsou uvnitř balíčku v usr/share/doc, zdrojové kódy na https://packages.ubuntu.com/jammy/.\nVidea v Linuxu přehrává GStreamer a jeho doplňky z Ubuntu 22.04 (LGPL 2.0+ a 2.1+) a doplněk Tauri pro čtení souborů (MIT nebo Apache-2.0, https://github.com/tauri-apps/tauri-gstreamer-plugin). Dekodéry jsou z FFmpeg (LGPL 2.1+), sestaveného bez částí pod GPL skriptem tools/linux_media.sh ze zdrojových kódů na https://ffmpeg.org/releases/. Text licence je uvnitř balíčku v usr/share/doc/ffmpeg.\nGeoNames (názvy a poloha míst): CC BY 4.0, https://www.geonames.org\nNatural Earth (podklad mapy): volné dílo, https://www.naturalearthdata.com\nOpenStreetMap (ulice na mapě, stahují se při přiblížení): © přispěvatelé OpenStreetMap, ODbL, https://www.openstreetmap.org/copyright\nOpenMapTiles (podoba dat s ulicemi): © OpenMapTiles, CC BY 4.0, https://openmaptiles.org')
print('\n' + '=' * 72 + '\nMicrosoft WebView2 Loader\n\n' + (root / 'src-tauri/vendor/WebView2-LICENSE.txt').read_text('utf-8').strip())
for t, names in texts.items(): print('\n' + '=' * 72 + '\n' + ', '.join(sorted(set(names))) + '\n\n' + t)
