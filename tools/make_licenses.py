"""Lists licenses of the libraries inside the program. Usage: python3 -I tools/make_licenses.py > ui/licenses.txt"""
import json, subprocess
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
texts = {}
print('Šuplík obsahuje tyto knihovny a data třetích stran.\n')
for p in sorted(used.values(), key=lambda p: p['name']):
    print(f"{p['name']} {p['version']}: {p['license'] or 'viz text licence'}, {p['repository'] or ''}")
    for f in sorted(Path(p['manifest_path']).parent.iterdir()):
        if f.is_file() and f.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'COPYRIGHT')):
            texts.setdefault(f.read_text('utf-8', 'replace').strip(), []).append(p['name'])
print('SQLite: volné dílo, https://sqlite.org/copyright.html\nMicrosoft WebView2 Loader: licence BSD, text níže\nVerze pro Linux navíc obsahuje WebKitGTK, GTK a související knihovny z Ubuntu 22.04 (převážně LGPL 2.1+). Jejich licence jsou uvnitř balíčku v usr/share/doc, zdrojové kódy na https://packages.ubuntu.com/jammy/.\nVidea v Linuxu přehrává GStreamer a jeho doplňky z Ubuntu 22.04 (LGPL 2.0+ a 2.1+) a doplněk Tauri pro čtení souborů (MIT nebo Apache-2.0, https://github.com/tauri-apps/tauri-gstreamer-plugin). Dekodéry jsou z FFmpeg (LGPL 2.1+), sestaveného bez částí pod GPL skriptem tools/linux_media.sh ze zdrojových kódů na https://ffmpeg.org/releases/. Text licence je uvnitř balíčku v usr/share/doc/ffmpeg.\nGeoNames (názvy a poloha míst): CC BY 4.0, https://www.geonames.org\nNatural Earth (podklad mapy): volné dílo, https://www.naturalearthdata.com\nOpenStreetMap (ulice na mapě, stahují se při přiblížení): © přispěvatelé OpenStreetMap, ODbL, https://www.openstreetmap.org/copyright\nOpenMapTiles (podoba dat s ulicemi): © OpenMapTiles, CC BY 4.0, https://openmaptiles.org')
print('\n' + '=' * 72 + '\nMicrosoft WebView2 Loader\n\n' + (root / 'src-tauri/vendor/WebView2-LICENSE.txt').read_text('utf-8').strip())
for t, names in texts.items(): print('\n' + '=' * 72 + '\n' + ', '.join(sorted(set(names))) + '\n\n' + t)
