"""Makes dist/update.json (version, news from CHANGELOG.md, file hashes) and dist/notes.md for the release page."""
import hashlib, json, re, sys
from pathlib import Path

root = Path(__file__).parent.parent
version = re.search(r'^version = "(.+)"', (root / 'src-tauri/Cargo.toml').read_text('utf-8'), re.M)[1]
assert json.loads((root / 'src-tauri/tauri.conf.json').read_text('utf-8'))['version'] == version, 'version in tauri.conf.json differs'
section = re.search(rf'^## \[{re.escape(version)}\].*?\n(.*?)(?=^## \[|^\[|\Z)', (root / 'CHANGELOG.md').read_text('utf-8'), re.M | re.S)
if not section:
    sys.exit(f'CHANGELOG.md has no version {version}.')
files = {}
for os, name in {'windows': 'Suplik.exe', 'mac': 'Suplik-Mac.dmg', 'linux': 'Suplik-Linux.AppImage'}.items():
    data = (root / 'dist' / name).read_bytes()
    files[os] = {'name': name, 'size': len(data), 'sha256': hashlib.sha256(data).hexdigest()}
def short(n):
    """The program shows 200 characters of a note, so whole sentences are left out rather than cut."""
    while len(n) > 200 and '. ' in n: n = n[:n.rindex('. ') + 1]
    return n
notes = [short(re.sub(r'[*`]|\[(.*?)\]\(.*?\)', r'\1', n)) for n in re.findall(r'^- (.+)$', section[1], re.M)]
(root / 'dist/update.json').write_text(json.dumps({'version': version, 'notes': notes, 'files': files}, ensure_ascii=False, indent=1), 'utf-8')
(root / 'dist/notes.md').write_text(section[1].strip() + '\n', 'utf-8')
print(version)
