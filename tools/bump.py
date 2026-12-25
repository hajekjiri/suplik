"""Bumps the version and closes the changelog. Usage: python3 tools/bump.py patch|minor|major  Prints the new version."""
import json, re, sys
from datetime import date
from pathlib import Path

root = Path(__file__).parent.parent
cargo, conf, lock, log = (root / p for p in ('src-tauri/Cargo.toml', 'src-tauri/tauri.conf.json', 'src-tauri/Cargo.lock', 'CHANGELOG.md'))

def replace(path, pattern, new):
    text, n = re.subn(pattern, new, path.read_text('utf-8'), count=1, flags=re.M | re.S)
    assert n == 1, f'{path.name}: {pattern} not found'
    path.write_text(text, 'utf-8')

old = re.search(r'^version = "(\d+)\.(\d+)\.(\d+)"', cargo.read_text('utf-8'), re.M)
major, minor, patch = map(int, old.groups())
new = {'patch': f'{major}.{minor}.{patch + 1}', 'minor': f'{major}.{minor + 1}.0', 'major': f'{major + 1}.0.0'}[sys.argv[1]]
old = f'{major}.{minor}.{patch}'
assert json.loads(conf.read_text('utf-8'))['version'] == old, 'Versions in Cargo.toml and tauri.conf.json differ.'
section = re.search(r'^## \[Unreleased\]\n(.*?)(?=^## \[|^\[)', log.read_text('utf-8'), re.M | re.S)
if not section or not re.search(r'^- ', section[1], re.M):
    sys.exit('Nothing to release under Unreleased in CHANGELOG.md.')
replace(cargo, r'^version = "[\d.]+"', f'version = "{new}"')
replace(conf, r'"version": "[\d.]+"', f'"version": "{new}"')
replace(lock, r'(name = "suplik"\nversion = )"[\d.]+"', rf'\g<1>"{new}"')
replace(log, r'^## \[Unreleased\]\n', f'## [Unreleased]\n\n## [{new}] - {date.today().isoformat()}\n')
replace(log, r'^\[Unreleased\]: (\S+)/compare/v[\d.]+\.\.\.HEAD', rf'[Unreleased]: \g<1>/compare/v{new}...HEAD\n[{new}]: \g<1>/compare/v{old}...v{new}')
print(new)
