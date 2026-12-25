"""Vyrobí dist/aktualizace.json: číslo verze, novinky z CHANGELOG.md a otisky souborů. Podepisuje ho release.sh."""
import hashlib, json, re, sys
from pathlib import Path

root = Path(__file__).parent.parent
version = re.search(r'^version = "(.+)"', (root / 'src-tauri/Cargo.toml').read_text('utf-8'), re.M)[1]
assert json.loads((root / 'src-tauri/tauri.conf.json').read_text('utf-8'))['version'] == version, 'verze v tauri.conf.json nesouhlasí'
section = re.search(rf'^## \[{re.escape(version)}\].*?\n(.*?)(?=^## \[|^\[|\Z)', (root / 'CHANGELOG.md').read_text('utf-8'), re.M | re.S)
if not section:
    sys.exit(f'V CHANGELOG.md chybí verze {version}.')
files = {}
for os, name in {'windows': 'Suplik.exe', 'mac': 'Suplik-Mac.zip', 'linux': 'Suplik-Linux.AppImage'}.items():
    data = (root / 'dist' / name).read_bytes()
    files[os] = {'name': name, 'size': len(data), 'sha256': hashlib.sha256(data).hexdigest()}
notes = [re.sub(r'[*`]|\[(.*?)\]\(.*?\)', r'\1', n) for n in re.findall(r'^- (.+)$', section[1], re.M)]
(root / 'dist/aktualizace.json').write_text(json.dumps({'version': version, 'notes': notes, 'files': files}, ensure_ascii=False, indent=1), 'utf-8')
(root / 'dist/novinky.md').write_text(section[1].strip() + '\n', 'utf-8')
print(version)
