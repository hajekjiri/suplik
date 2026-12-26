// The close-up map: streets, buildings and names. The core downloads them, here they are turned into pictures of squares.
import { trace } from './geo.js'
import { anchors, cover, decode, inTile, sourceOf } from './tiles.js'

export const FROM = 5 // zoom from which motorways are drawn over the bundled map, in Europe where the scale shows 200 km
/** Tiles from this level on replace the bundled map, in Europe where the scale shows 50 km. The rougher ones have no forests and few rivers, so only their main roads are used. */
const DETAIL = 7
const RETRY = 15000
const key = t => t.join('/'), square = s => `${s.z}/${s.x}/${s.y}`
/** Line widths at zoom 10, 13, 16 and 19, from the least important road; further away they get thinner still. */
const ROADS = {
  path: [0, .5, 1.4, 3], track: [0, .6, 1.6, 4], service: [0, .4, 3, 11], minor: [.2, 1, 5.5, 19], tertiary: [.6, 1.8, 7.5, 23], secondary: [.8, 2.3, 8.5, 25],
  primary: [1.1, 2.9, 9.5, 27], trunk: [1.4, 3.3, 10.5, 29], motorway: [1.7, 3.8, 11.5, 32]
}
const ORDER = Object.keys(ROADS), MAIN = ['primary', 'trunk', 'motorway']
/** Zoom from which the names of roads and places are shown. */
const NAMED = { path: 16.5, track: 16.5, service: 16.5, minor: 14.6, tertiary: 13.6, secondary: 13, primary: 12.4, trunk: 12, motorway: 11.5 }
const PLACES = { city: [0, 15.5], town: [0, 16.5], village: [10, 17], suburb: [11.5, 17], hamlet: [12.5, 18], quarter: [13, 17.5], neighbourhood: [14, 18] }
const GREEN = ['park', 'cemetery', 'pitch', 'grass', 'wetland', 'garden', 'zoo', 'playground', 'track', 'golf_course']
function width(w, z) {
  const t = Math.max(0, Math.min(2.999, (z - 10) / 3)), i = Math.floor(t), a = Math.max(.1, w[i]), b = w[i + 1]
  return a * (b / a) ** (t - i) * Math.min(1, 1.19 ** (z - 10))
}
function take(layer, t, type) {
  const c = t.class
  if (type === 3) switch (layer) {
    case 'water': return 'water'
    case 'building': return 'building'
    case 'park': return 'green'
    case 'landcover': return c === 'wood' ? 'wood' : c === 'ice' ? 'ice' : c === 'sand' ? 'sand' : GREEN.includes(c) ? 'green' : null
    case 'landuse': return GREEN.includes(c) ? 'green' : ['residential', 'suburb', 'commercial', 'industrial', 'retail', 'school', 'hospital', 'university'].includes(c) ? 'town' : null
    case 'transportation': return c === 'pier' ? 'land' : 'square'
    case 'aeroway': return 'square'
  } else if (type === 2) switch (layer) {
    case 'waterway': return c === 'river' || c === 'canal' ? 'river' : 'stream'
    case 'boundary': return t.admin_level === 2 && !t.maritime && !t.disputed ? 'border' : null
    case 'transportation': return c === 'rail' || c === 'transit' ? (t.brunnel === 'tunnel' ? null : 'rail') : c === 'busway' || c === 'raceway' ? 'service' : ROADS[c] ? c : null
    case 'aeroway': return c === 'runway' ? 'runway' : null
    case 'transportation_name': return 'names'
  } else if (type === 1) return layer === 'place' && PLACES[c] ? 'place' : layer === 'mountain_peak' && c === 'peak' ? 'peak' : null
}
const nameOf = t => t['name:cs'] || (/^[\p{Script=Latin}\P{L}]+$/u.test(t.name ?? '') ? t.name : t.name_int || t.name)
const takeRoads = (layer, t, type) => layer === 'transportation' && type === 2 && (t.class === 'motorway' || t.class === 'trunk') ? t.class : null
const GAP = 1.6, SCRAP = 8 // in hundredths of a tile
/** Far away the source leaves out short pieces, so main roads fall apart. Ends close to each other are joined again, and scraps that lead nowhere are left out. */
function mend({ at, groups }) {
  const n = 100 * 2 ** at[0], lines = Object.values(groups).flat(), names = Object.entries(groups).flatMap(([g, l]) => l.map(() => g)), root = lines.map((_, i) => i), grid = new Map(), pairs = []
  const find = i => { while (root[i] !== i) i = root[i] = root[root[i]]; return i }
  lines.forEach(({ xs, ys }, i) => { for (const e of [0, xs.length - 1]) {
    const x = xs[e] * n, y = ys[e] * n, c = Math.floor(x / GAP), r = Math.floor(y / GAP), end = { i, x, y }
    for (let dc = -1; dc <= 1; dc++) for (let dr = -1; dr <= 1; dr++) for (const o of grid.get(`${c + dc}/${r + dr}`) ?? []) { const d = Math.hypot(o.x - x, o.y - y); if (o.i !== i && d < GAP) pairs.push([d, o, end]) }
    const k = `${c}/${r}`; grid.has(k) ? grid.get(k).push(end) : grid.set(k, [end])
  } })
  // The closest first, and never two ways between the same roads.
  const joints = []
  for (const [d, p, q] of pairs.sort((a, b) => a[0] - b[0])) {
    if (find(p.i) === find(q.i)) continue
    root[find(p.i)] = find(q.i)
    if (d > 0) joints.push({ i: p.i, xs: [p.x / n, q.x / n], ys: [p.y / n, q.y / n], x0: Math.min(p.x, q.x) / n, x1: Math.max(p.x, q.x) / n, y0: Math.min(p.y, q.y) / n, y1: Math.max(p.y, q.y) / n })
  }
  const total = lines.map(() => 0), [left, top] = [at[1] * 100, at[2] * 100]
  lines.forEach((l, i) => {
    for (let k = 1; k < l.xs.length; k++) total[find(i)] += Math.hypot(l.xs[k] - l.xs[k - 1], l.ys[k] - l.ys[k - 1]) * n
    if (l.x0 * n <= left || l.x1 * n >= left + 100 || l.y0 * n <= top || l.y1 * n >= top + 100) total[find(i)] = Infinity // it goes on in the next tile
  })
  const kept = new Set(lines.filter((_, i) => total[find(i)] > SCRAP))
  for (const g in groups) groups[g] = groups[g].filter(l => kept.has(l))
  for (const { i, ...l } of joints) if (kept.has(lines[i])) groups[names[i]].push(l)
}
export function read(bytes, at, rough = at[0] < DETAIL) {
  const tile = { at, rough, groups: {}, names: [], places: [] }
  decode(bytes, at, rough ? takeRoads : take, (group, shapes, t) => {
    if (group === 'names') {
      const name = nameOf(t) || t.ref, road = ROADS[t.class] ? t.class : 'minor'
      if (name) for (const s of shapes) tile.names.push({ name, road, line: s })
    } else if (group === 'place' || group === 'peak') {
      const name = nameOf(t), [x, y] = [shapes[0].xs[0], shapes[0].ys[0]]
      if (!name || !inTile(at, x, y)) return // the same point also comes at the edge of the next tile
      const [from, to] = group === 'peak' ? [t.ele > 500 ? 11.5 + Math.min(3, (t.rank ?? 9) / 3) : 14.5, 20] : PLACES[t.class]
      const order = group === 'peak' ? 2.5 : Object.keys(PLACES).indexOf(t.class)
      tile.places.push({ id: group + name + x, name: group === 'peak' ? `▲ ${name}${t.ele ? ` ${Math.round(t.ele)} m` : ''}` : name, x, y, from, to, order: order * 100 + (t.rank ?? 50), big: order < 1, dot: group === 'place' && order < 3 })
    } else (tile.groups[group] ??= []).push(...shapes)
  })
  if (rough) mend(tile)
  return tile
}
function paint(g, tile, z, v, colors) {
  const { groups } = tile, path = (name, closed) => { const p = new Path2D(); trace(groups[name], v, p, closed); return p }
  const fill = (name, color) => { if (groups[name]) { g.fillStyle = color; g.fill(path(name, true)) } }
  const line = (p, color, w, dash = []) => { g.strokeStyle = color; g.lineWidth = w; g.setLineDash(dash); g.stroke(p) }
  if (!tile.rough) { g.fillStyle = colors.land; g.fillRect(0, 0, v.w, v.h) }
  g.lineJoin = g.lineCap = 'round'
  fill('town', colors.urban); fill('ice', colors.ice); fill('sand', colors.sand); fill('wood', colors.wood); fill('green', colors.green)
  if (groups.stream && z > 12) line(path('stream'), colors.sea, width([.4, .8, 2, 5], z))
  if (groups.river) line(path('river'), colors.sea, width([1, 1.8, 5, 14], z))
  fill('water', colors.sea); fill('land', colors.land)
  if (z > 13.5) fill('building', colors.building)
  fill('square', colors.road)
  if (groups.runway) line(path('runway'), colors.building, width([1, 5, 30, 120], z))
  const roads = ORDER.filter(r => groups[r]).map(r => ({ r, w: width(ROADS[r], z), p: null })).filter(x => x.w > .35 && (z > 13.5 || !['path', 'track', 'service'].includes(x.r)))
  for (const x of roads) x.p = path(x.r)
  for (const { r, w, p } of roads) if (r !== 'path' && r !== 'track') line(p, MAIN.includes(r) ? colors.mainedge : colors.roadedge, w + (z > 13 ? 1.6 : z > 9 ? 1 : .5))
  for (const { r, w, p } of roads) r === 'path' || r === 'track' ? line(p, colors.path, w, [w * 2 + 2, w * 2 + 1]) : line(p, MAIN.includes(r) ? colors.main : colors.road, w)
  if (groups.rail) { const p = path('rail'), w = width([.6, 1, 2.4, 4], z); line(p, colors.rail, w); if (z > 14) line(p, colors.land, w - 1, [6, 6]) }
  if (groups.border) line(path('border'), colors.border, 2)
  g.setLineDash([])
}

/** `load([z, x, y])` gives the bytes of a tile, `want(tiles)` says which are in view, `changed()` asks for a new frame. */
export function createStreets({ load, want, changed, measure }) {
  const sources = new Map(), pictures = new Map()
  let asked = '', mark = '', count = 0, names = [], places = [], drawn = false
  const has = s => { const t = sources.get(key(sourceOf(s))); return t?.tile ? t : null }
  async function fetchTiles(list) {
    const now = Date.now()
    for (const t of list) { const s = sources.get(key(t)); if (s) s.used = ++count }
    const missing = list.filter(t => { const s = sources.get(key(t)); return !s || s.failed && now - s.failed > RETRY })
    const all = list.map(key).join()
    for (const t of missing) sources.set(key(t), { used: ++count })
    try { if (asked !== all) { asked = all; await want(list) } } catch (e) { console.error(e) }
    for (const t of missing) load(t).then(b => {
      // Reading a big city takes a while, each tile gets its own turn between frames.
      sources.set(key(t), { used: ++count, tile: read(new Uint8Array(b), t) })
    }).catch(e => {
      if (e === 'LATE') sources.delete(key(t))
      else { if (e !== 'OFFLINE') console.error(e); sources.set(key(t), { used: ++count, failed: Date.now() }) }
    }).finally(changed)
    const spare = [...sources].filter(([k, s]) => (s.tile || s.failed) && !all.split(',').includes(k)).sort((a, b) => a[1].used - b[1].used)
    for (const [k] of spare.slice(0, Math.max(0, sources.size - Math.max(24, list.length + 8)))) sources.delete(k)
  }
  return {
    get drawn() { return drawn },
    names: () => names, places: () => places,
    repaint() { pictures.clear() },
    /** The view stopped: ask for what is missing and prepare names. `failed` says that something could not be loaded, `fresh` that there is something new to draw. */
    rest(cx, cy, z, w, h) {
      if (z < FROM) { if (asked) { asked = ''; want([]).catch(console.error) } names = places = []; mark = ''; return { failed: false, fresh: false } }
      const squares = cover(cx, cy, z, w, h), list = [...new Map(squares.map(s => [key(sourceOf(s)), sourceOf(s)])).values()]
      fetchTiles(list)
      const tiles = list.map(t => sources.get(key(t))?.tile).filter(Boolean), size = 256 * 2 ** z
      // Names from the detailed map replace the bundled ones only when they can do so everywhere.
      places = z > DETAIL + .8 && tiles.length === list.length ? tiles.flatMap(t => t.places).filter(p => z >= p.from && z <= p.to).sort((a, b) => a.order - b.order) : []
      const mx = w * .8 / size, my = h * .8 / size, seen = (x, y) => { let d = x - cx; d -= Math.round(d); return Math.abs(d) < mx && Math.abs(y - cy) < my }
      names = tiles.flatMap(t => t.names).filter(n => z >= NAMED[n.road]).flatMap(n => {
        let far = (n.line.x0 + n.line.x1) / 2 - cx
        far -= Math.round(far)
        if (Math.abs(far) > mx + (n.line.x1 - n.line.x0) / 2 || Math.abs((n.line.y0 + n.line.y1) / 2 - cy) > my + (n.line.y1 - n.line.y0) / 2) return []
        const wide = measure(n.name)
        return anchors(n.line, size, wide).filter(a => seen(a.x, a.y)).map(a => ({ ...a, name: n.name, wide, order: -ORDER.indexOf(n.road), id: `${n.name}/${a.x}/${a.y}` }))
      }).sort((a, b) => a.order - b.order).slice(0, 400)
      const old = mark
      mark = [cx, cy, z, tiles.length].join()
      return { failed: list.some(t => sources.get(key(t))?.failed), fresh: mark !== old }
    },
    /** Draws the squares. At most one is painted per frame, never while zooming. Returns whether another frame is needed. */
    draw(ctx, { cx, cy, z, w, h, dpr, colors, zooming, still, strength, now, calm }) {
      drawn = false
      if (strength <= 0) return false
      const squares = cover(cx, cy, z, w, h), level = squares[0]?.z, size = 256 * 2 ** z
      let more = false
      if (!zooming) {
        const next = squares.find(s => has(s) && !pictures.has(square(s))) ?? (still && squares.find(s => has(s) && pictures.get(square(s)).z !== z))
        if (next) {
          const old = pictures.get(square(next)), side = size / 2 ** next.z, c = old?.canvas ?? document.createElement('canvas')
          c.width = c.height = Math.max(1, Math.round(side * dpr))
          const { tile } = has(next), g = c.getContext('2d', { alpha: tile.rough })
          g.scale(c.width / side, c.width / side)
          paint(g, tile, z, { size, left: next.x * side, top: next.y * side, w: side, h: side }, colors)
          pictures.set(square(next), { ...next, canvas: c, born: old?.born ?? now, rough: tile.rough })
          pictures.get(square(next)).z = z
          pictures.get(square(next)).level = next.z
          more = true
        }
      }
      for (const s of squares) { const p = pictures.get(square(s)); if (p) p.used = ++count }
      // Pictures of other levels fill in until the right ones are ready, then they fade away. Main roads alone would show through each other.
      const full = squares.every(s => pictures.has(square(s)) && now - pictures.get(square(s)).born > 200)
      for (const p of pictures.values()) p.gone = p.level === level || !full ? null : p.gone ?? now
      const left = p => p.gone === null ? 1 : calm ? 0 : Math.max(0, 1 - (now - p.gone) / 200)
      const list = [...pictures.values()].filter(p => left(p) && !(p.rough && Math.abs(p.level - level) > 1)).sort((a, b) => Math.abs(b.level - level) - Math.abs(a.level - level))
      for (const p of list) {
        const n = 2 ** p.level
        let dx = (p.x + .5) / n - cx
        dx -= Math.round(dx)
        const edge = v => Math.round(v * dpr) / dpr
        const x0 = edge((dx - .5 / n) * size + w / 2), x1 = edge((dx + .5 / n) * size + w / 2), y0 = edge((p.y / n - cy) * size + h / 2), y1 = edge(((p.y + 1) / n - cy) * size + h / 2)
        if (x1 <= 0 || x0 >= w || y1 <= 0 || y0 >= h) continue
        const age = calm ? 1 : Math.min(1, (now - p.born) / 200)
        if (age < 1 || left(p) < 1) more = true
        ctx.globalAlpha = strength * Math.max(0, age) * left(p)
        ctx.imageSmoothingEnabled = p.z !== z
        ctx.drawImage(p.canvas, x0, y0, x1 - x0, y1 - y0)
        drawn = true
      }
      ctx.globalAlpha = 1
      const spare = [...pictures].sort((a, b) => (a[1].used ?? 0) - (b[1].used ?? 0))
      for (const [k] of spare.slice(0, Math.max(0, pictures.size - Math.max(16, squares.length + 8)))) pictures.delete(k)
      return more
    }
  }
}
