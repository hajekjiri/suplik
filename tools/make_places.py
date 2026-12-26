"""Makes src-tauri/data/places.tsv from free GeoNames data (CC BY 4.0, geonames.org).

Usage: python3 -I tools/make_places.py DIR
DIR contains cities500.zip, cities5000.zip and alternateNamesV2.zip
from https://download.geonames.org/export/dump/
"""
import io, sys, zipfile
from pathlib import Path

src = Path(sys.argv[1])
def rows(name, member):
    with zipfile.ZipFile(src / name) as z, z.open(member) as f:
        for line in io.TextIOWrapper(f, 'utf-8'):
            yield line.rstrip('\n').split('\t')

places = {}
# Czechia and Slovakia in detail, the rest of the world from 5,000 inhabitants. PPLX are city districts.
for file, local in (('cities5000', False), ('cities500', True)):
    for r in rows(f'{file}.zip', f'{file}.txt'):
        if r[7] in ('PPLX', 'PPLH', 'PPLQ', 'PPLW') or (local and r[8] not in ('CZ', 'SK')):
            continue
        if 'DUPLICATE OF' in r[1]:  # a note somebody left in the data
            continue
        places[r[0]] = [r[1], float(r[4]), float(r[5]), int(r[14] or 0), r[8]]

czech = {}
for r in rows('alternateNamesV2.zip', 'alternateNamesV2.txt'):
    if r[2] != 'cs' or r[1] not in places:
        continue
    r += [''] * (8 - len(r))
    if r[6] == '1' or r[7] == '1':  # skip colloquial and historical names
        continue
    score = (r[4] == '1', r[5] != '1')
    if r[1] not in czech or score > czech[r[1]][0]:
        czech[r[1]] = (score, r[3])

out = Path(__file__).parent.parent / 'src-tauri/data/places.tsv'
with out.open('w', encoding='utf-8') as f:
    for gid, (name, lat, lon, pop, _) in sorted(places.items(), key=lambda x: int(x[0])):
        f.write(f'{czech[gid][1] if gid in czech else name}\t{lat:.3f}\t{lon:.3f}\t{pop}\n')
print(len(places), 'places,', len(czech), 'Czech names,', out.stat().st_size // 1024, 'kB')
