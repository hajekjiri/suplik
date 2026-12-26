"""Makes ui/map.bin, the offline base map, from Natural Earth data (public domain, naturalearthdata.com).

Usage: python3 -I tools/make_map.py DIR
DIR contains these files from https://github.com/nvkelso/natural-earth-vector/tree/v5.1.2/geojson:
ne_10m_{land,minor_islands,lakes,lakes_europe,rivers_lake_centerlines,rivers_europe,admin_0_boundary_lines_land,admin_0_countries,urban_areas}.geojson

Format: header length (4 bytes, little endian), a JSON header, then the layers. A layer is a list of shapes, a shape is
its number of points and the points in thousandths of a degree. All numbers are LEB128 varints, points are zigzag deltas.
"""
import json, math, sys
from pathlib import Path

src = Path(sys.argv[1])
def features(name): return [f for f in json.loads((src / f'ne_10m_{name}.geojson').read_text('utf-8'))['features'] if f['geometry']]
def parts(f):
    """Lines or rings of a feature; holes run the other way round, so they need no mark."""
    kind, c = f['geometry']['type'], f['geometry']['coordinates']
    return {'LineString': lambda: [c], 'MultiLineString': lambda: c, 'Polygon': lambda: c, 'MultiPolygon': lambda: [r for p in c for r in p]}[kind]()

def central(p): return 5 < p[0] < 25 and 44 < p[1] < 56
def europe(p): return -25 < p[0] < 45 and 34 < p[1] < 72
def tolerance(p): return .001 if central(p) else .0025 if europe(p) else .008

def simplify(pts):
    """Douglas-Peucker; the tolerance depends on the place, so regions join without gaps."""
    keep, todo = {0, len(pts) - 1}, [(0, len(pts) - 1)]
    while todo:
        a, b = todo.pop()
        (ax, ay), (bx, by), worst, at = pts[a][:2], pts[b][:2], 1, None
        k = math.cos(math.radians(ay))
        dx, dy = (bx - ax) * k, by - ay
        length = dx * dx + dy * dy
        for i in range(a + 1, b):
            px, py = (pts[i][0] - ax) * k, pts[i][1] - ay
            t = max(0, min(1, (px * dx + py * dy) / length)) if length else 0
            d = math.hypot(px - t * dx, py - t * dy) / tolerance(pts[i])
            if d > worst: worst, at = d, i
        if at is not None:
            keep.add(at)
            todo += [(a, at), (at, b)]
    out = []
    for i in sorted(keep):
        p = (round(pts[i][0] * 1000), round(pts[i][1] * 1000))
        if not out or p != out[-1]: out.append(p)
    return out

def join(shapes):
    """Connects pieces of lines that continue each other; borders come cut into thousands of them."""
    ends, done, out = {}, set(), []
    for i, s in enumerate(shapes):
        for p in (s[0], s[-1]): ends.setdefault(tuple(p[:2]), []).append(i)
    def grow(line):
        while len(at := ends[tuple(line[-1][:2])]) == 2:
            i = next((i for i in at if i not in done), None)
            if i is None: break
            done.add(i)
            line += (shapes[i] if tuple(shapes[i][0][:2]) == tuple(line[-1][:2]) else shapes[i][::-1])[1:]
        return line
    for i, s in enumerate(shapes):
        if i not in done:
            done.add(i)
            out.append(grow(grow(list(s))[::-1]))
    return out

def varint(n, out):
    while n > 127:
        out.append(n & 127 | 128)
        n >>= 7
    out.append(n)
def layer(name, shapes, least):
    shapes = [s for s in map(simplify, shapes) if len(s) >= least]
    data = bytearray()
    varint(len(shapes), data)
    for s in shapes:
        varint(len(s), data)
        x = y = 0
        for px, py in s:
            for d in (px - x, py - y): varint(d * 2 if d >= 0 else -d * 2 - 1, data)
            x, y = px, py
    print(f'{name}: {len(shapes)} shapes, {sum(map(len, shapes))} points, {len(data) // 1024} kB')
    return data

def border(f):
    p = f['properties']
    pair = {p['ADM0_LEFT'], p['ADM0_RIGHT']}
    if p['FEATURECLA'] in ('Overlay limit', 'Lease limit', 'Unrecognized'): return False
    # Czechia recognizes Kosovo, and Crimea as a part of Ukraine.
    if pair == {'Russia', 'Ukraine'} and p['FEATURECLA'].startswith('Disputed'): return False
    return p['FCLASS_ISO'] != 'Unrecognized' or 'Kosovo' in pair
def rank(f): return f['properties']['scalerank']
def inside(where): return lambda s: any(where(p) for p in s)

lines = lambda fs, ok=lambda s: True: [s for f in fs for s in parts(f) if ok(s)]
layers = {
    'land': (lines(features('land') + features('minor_islands')), 4),
    'urban': (lines([f for f in features('urban_areas') if f['properties']['area_sqkm'] > 4], inside(central)), 4),
    'lakes': (lines(features('lakes')) + lines(features('lakes_europe'), inside(central)), 4),
    'rivers': (lines([f for f in features('rivers_lake_centerlines') if rank(f) <= 6 or rank(f) <= 8 and any(map(europe, parts(f)[0]))]) + lines([f for f in features('rivers_europe') if rank(f) <= 10], inside(central)), 2),
    'borders': (join(lines(filter(border, features('admin_0_boundary_lines_land')))), 2),
}
# The window turns the codes into Czech names itself. Each country: code, longitude, latitude, zoom from which it is shown.
countries = {}
for f in features('admin_0_countries'):
    p = f['properties']
    if len(p['ISO_A2_EH']) == 2 and p['TYPE'] != 'Lease':
        countries.setdefault(p['ISO_A2_EH'], [p['ISO_A2_EH'], round(p['LABEL_X'], 2), round(p['LABEL_Y'], 2), p['MIN_LABEL']])
body = b''.join(bytes(layer(name, *a)) for name, a in layers.items())
head = json.dumps({'layers': list(layers), 'countries': sorted(countries.values(), key=lambda c: c[3])}, separators=(',', ':')).encode()
out = Path(__file__).parent.parent / 'ui/map.bin'
out.write_bytes(len(head).to_bytes(4, 'little') + head + body)
print(len(countries), 'countries,', out.stat().st_size // 1024, 'kB')
