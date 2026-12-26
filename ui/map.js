// Map of the places where photos were taken. From afar it is drawn from bundled data, a detailed one is downloaded when zoomed in.
import { $, call, foto, h, icon, num, tile } from './lib.js'
import { idsN, isVideo, mediaN } from './video.js'
import { FROM, createStreets } from './streets.js'
import { Photos, heat, latToY, lonToX, mod1, readBase, trace, viewBox, xToLon, yToLat } from './geo.js'

const MAX_ZOOM = 19, MARGIN = .35, HEAT_CELL = 6
const calm = matchMedia('(prefers-reduced-motion: reduce)'), night = matchMedia('(prefers-color-scheme: dark)')
const clamp = (v, a, b) => Math.max(a, Math.min(b, v))
const smooth = (a, b, v) => { const t = clamp((v - a) / (b - a), 0, 1); return t * t * (3 - 2 * t) }
const root = $('map')
let on = {}, photos = new Photos(), base = null, countries = []
// The view: centre in world coordinates and zoom, where zoom 0 is a world 256 px wide.
let cx = .5, cy = .35, z = 2, w = 0, hh = 0, near = 6, touched = false, fitted
const size = () => 256 * 2 ** z
const minZoom = () => Math.log2(Math.max(w, hh, 256) / 256)

// ---------- parts ----------
const canvas = h('canvas', { 'aria-hidden': 'true' }), ctx = canvas.getContext('2d')
const marks = h('div', { id: 'marks' })
const stage = h('div', { id: 'mapview', tabIndex: 0, role: 'group', 'aria-label': 'Mapa fotek a videí. Šipkami ji posunete, klávesami plus a minus přiblížíte a oddálíte, klávesa Home ukáže všechno.' }, canvas, marks)
const tip = h('div', { id: 'maptip', hidden: true })
const legend = h('div', { id: 'maplegend' }, h('i'), h('span', 'Kliknutím na barevné místo ukážete, co je odtud.'))
const note = h('div', { id: 'mapnote' }), scale = h('div', { id: 'mapscale', 'aria-hidden': 'true' })
// What the colours of the heat mean, from one photo to the fullest place.
const range = h('div', { id: 'maprange', hidden: true, 'aria-hidden': 'true' }, h('b'), h('i'), h('div'))
const fail = h('div', { id: 'mapfail', hidden: true }, 'Podrobnější mapu se teď nepodařilo načíst')
const source = id => () => call('map_source', { id })
const credit = h('div', { id: 'mapcredit', hidden: true }, h('button', { onclick: source(0) }, '© přispěvatelé OpenStreetMap'), h('button', { onclick: source(1) }, '© OpenMapTiles'))
const show = h('button.primary', { id: 'mapshow', hidden: true, onclick: () => { const m = photos.inside(box()); if (m.length) on.area([box()], photos.near(m)) } })
const zoomIn = h('button', { 'aria-label': 'Přiblížit', title: 'Přiblížit', onclick: () => step(1) }, icon('plus'))
const zoomOut = h('button', { 'aria-label': 'Oddálit', title: 'Oddálit', onclick: () => step(-1) }, icon('minus'))
const all = h('button.second', { id: 'mapall', onclick: () => { touched = false; fit(true) } }, icon('globe'), 'Ukázat všechny')
const empty = h('div', { id: 'mapempty', hidden: true })
root.append(stage, tip, legend, h('div', { id: 'mapzoom' }, zoomIn, zoomOut), all, h('div', { id: 'mapfoot' }, note, fail, show, scale, range), credit, empty)
const STREET = () => `600 12px ${font}`
const streets = createStreets({ load: tile, want: tiles => call('streets', { tiles }), changed: () => redraw(), measure: name => { ctx.font = STREET(); return ctx.measureText(name).width } })

// ---------- data ----------
/** `state`: how many photos and videos match, how many of them are videos, if there are any at all, whether they are still being looked for, and a key that changes with the filter. */
export function setMap(data, state, handlers) {
  on = handlers
  photos = new Photos(data)
  covers.clear()
  if (state.key !== fitted) { touched = false; clearMarks() }
  if (!touched && w && photos.n) fit(fitted !== undefined)
  fitted = state.key
  const without = state.total - photos.n
  const noPlace = state.videos - photos.photos.filter(p => isVideo(p[0])).length, what = state.any ? 'fotky a videa' : 'fotky'
  empty.hidden = photos.n > 0
  legend.hidden = show.hidden = all.hidden = !photos.n
  if (!photos.n) range.hidden = true
  range.firstChild.textContent = `${state.any ? 'Fotek a videí' : 'Fotek'} na jednom místě`
  note.hidden = !photos.n || !without && !state.scanning
  note.textContent = state.scanning ? `Ještě zjišťuji, kde ${state.any ? 'to vzniklo' : 'fotky vznikly'}…` : `Bez polohy: ${mediaN(without - noPlace, noPlace)}`
  if (!photos.n) empty.replaceChildren(icon('pin'), ...state.scanning && state.total
    ? [h('h3', `Zjišťuji, kde ${what} vznikly…`), h('p', 'Chvilku to potrvá. Jakmile něco najdu, objeví se to tady.')]
    : [h('h3', state.total ? (state.any ? 'Tady nic nemá uloženou polohu' : 'Tyhle fotky nemají uloženou polohu') : 'Tady zatím nic není'),
      state.total ? h('p', 'Polohu k fotce ukládá hlavně telefon, když ji má zapnutou pro fotoaparát. Fotky z větších fotoaparátů a poslané přes WhatsApp ji většinou nemají.') : null,
      state.narrowed ? h('button.primary', { onclick: on.all }, 'Ukázat na mapě všechno') : h('button.primary', { onclick: on.grid }, state.any ? 'Zpět na fotky a videa' : 'Zpět na fotky')].filter(Boolean))
  // Grouping takes milliseconds per level; done ahead between frames, it never slows down zooming.
  clearTimeout(ahead)
  const prepare = level => { if (level > MAX_ZOOM + 2) return; if (!busy) photos.groups(level++); ahead = setTimeout(prepare, busy ? 300 : 5, level) }
  ahead = setTimeout(prepare, 60, 3)
  redraw()
}
let ahead, busy = false
export async function openMap() {
  resize()
  if (base) return
  base = false
  try {
    const data = readBase(await (await fetch('map.bin')).arrayBuffer()), names = new Intl.DisplayNames('cs', { type: 'region', fallback: 'none' })
    base = data.layers
    countries = data.countries.map(([code, lon, lat, from]) => ({ name: names.of(code), x: lonToX(lon), y: latToY(lat), from })).filter(c => c.name)
    plate = null; redraw()
  } catch (e) { base = null; console.error(e) } // the heat and the photos work without the base map too
}
export function focusMap() { stage.focus({ preventScroll: true }) }

// ---------- view ----------
const box = () => viewBox(cx, cy, w / size(), hh / size())
function settle() {
  z = clamp(z, minZoom(), MAX_ZOOM)
  cx = mod1(cx)
  const half = hh / 2 / size()
  cy = clamp(cy, half, 1 - half)
}
function target() {
  const b = photos.bounds(), side = Math.min(90, w * .12)
  const zoom = Math.log2(Math.min((w - 2 * side) / Math.max(b.w, 1e-9), (hh - 190) / Math.max(b.h, 1e-9)) / 256)
  return { cx: b.cx, cy: b.cy, z: clamp(zoom, minZoom(), 11.5) }
}
function fit(animate) {
  const t = target()
  // The first look is always the heat map, also when all photos are from one country; pictures come after zooming in.
  near = clamp(t.z + .8, 5, 8.6)
  animate ? fly(t) : (move = null, { cx, cy, z } = t, settle(), redraw())
}
/** Zoom so that the point under the cursor stays where it is. */
function zoomAt(to, px, py) {
  const x = cx + (px - w / 2) / size(), y = cy + (py - hh / 2) / size()
  z = clamp(to, minZoom(), MAX_ZOOM)
  cx = x - (px - w / 2) / size(); cy = y - (py - hh / 2) / size()
  settle()
}
// One movement at a time: function of the elapsed time, returns false when done.
let move = null
function fly(to, length = 650) {
  const from = { cx, cy, z }
  let dx = to.cx - cx
  dx -= Math.round(dx)
  if (calm.matches) { ({ cx, cy, z } = to); settle(); move = null; return redraw() }
  const s0 = 2 ** -from.z, s1 = 2 ** -to.z, still = Math.abs(to.z - from.z) < .01
  let time = 0
  move = Object.assign(dt => {
    time += dt
    const t = 1 - (1 - Math.min(1, time / length)) ** 3
    z = from.z + (to.z - from.z) * t
    // Tied to the scale, the centre travels in a straight line across the screen instead of swinging.
    const k = still ? t : (s0 - 2 ** -z) / (s0 - s1)
    cx = from.cx + dx * k; cy = from.cy + (to.cy - from.cy) * k
    settle()
    return time < length
  }, { to: to.z })
  redraw()
}
let aim = 0
function glide(by, px = w / 2, py = hh / 2) {
  touched = true
  aim = clamp((move?.zooming ? aim : z) + by, minZoom(), MAX_ZOOM)
  if (calm.matches) { zoomAt(aim, px, py); return redraw() }
  move = Object.assign(dt => {
    const left = aim - z
    zoomAt(Math.abs(left) < .004 ? aim : z + left * (1 - Math.exp(-dt / 75)), px, py)
    return z !== aim
  }, { zooming: true })
  redraw()
}
/** Buttons and keys draw the photos nearest to the middle closer to it, so that they do not get lost behind the edge. */
function step(by) {
  let best = null, least = Infinity
  if (by > 0) for (const { g } of shown.values()) {
    let dx = g.x - cx
    dx = (dx - Math.round(dx)) * size()
    const dy = (g.y - cy) * size(), d = Math.hypot(dx, dy)
    if (Math.abs(dx) < w / 2 && Math.abs(dy) < hh / 2 && d < least) { least = d; best = [g, dx, dy] }
  }
  if (!best) return glide(by)
  const to = clamp((move?.to ?? z) + by, minZoom(), MAX_ZOOM), s = 256 * 2 ** to * 2
  touched = true
  fly({ cx: best[0].x - best[1] / s, cy: best[0].y - best[2] / s, z: to }, 350)
}
function pan(dx, dy) { cx -= dx / size(); cy -= dy / size(); settle(); touched = true; redraw() }

// ---------- drawing ----------
let frame = null, before = 0
function redraw() { if (!root.hidden) frame ??= requestAnimationFrame(tick) }
function tick(now) {
  frame = null
  if (root.hidden || !w) return
  const dt = Math.min(50, now - before || 16)
  before = now
  if (move && !move(dt)) move = null
  busy = !!move || fingers.size > 0
  const s = size()
  drawPlate(s)
  const still = !move && !fingers.size && !pinching, zooming = pinching || fingers.size > 1 || !!move && Math.abs((move.zooming ? aim : move.to ?? z) - z) > .001
  const painting = streets.draw(ctx, { cx, cy, z, w, h: hh, dpr, colors, zooming, still, strength: smooth(FROM, FROM + 1.8, z), now, calm: calm.matches })
  if (credit.hidden === streets.drawn) { credit.hidden = !streets.drawn; root.classList.toggle('streets', streets.drawn) }
  drawHeat(s)
  const taken = placeMarks(s, dt), fading = drawLabels(s, dt, [...panels, ...taken])
  if (move || fading || sliding || painting) { before = now; redraw() } else { before = 0 }
  clearTimeout(resting)
  resting = setTimeout(atRest, 120)
}
let resting, panels = []
/** What need not follow every frame. */
function atRest() {
  if (root.hidden || !photos.n) return
  // Sharp again after zooming, and centred, so that the next drag has room on all sides.
  const off = plate && Math.max(Math.abs(mod1(plate.cx - cx + .5) - .5) * size() / w, Math.abs(plate.cy - cy) * size() / hh)
  if (!fingers.size && plate && (plate.z !== z || off > .1)) { plate = null; redraw() }
  const seen = photos.inside(box()), n = seen.length, clips = seen.filter(i => isVideo(photos.photos[i][0])).length
  show.hidden = !n
  show.textContent = `Ukázat ${clips && clips < n ? 'tyto fotky a videa' : clips ? (n === 1 ? 'toto video' : 'tato videa') : n === 1 ? 'tuto fotku' : 'tyto fotky'}${n > 1 ? ` (${num(n)})` : ''}`
  zoomIn.disabled = z >= MAX_ZOOM - .01; zoomOut.disabled = z <= minZoom() + .01
  // Metres per pixel shrink towards the poles.
  const metre = 40075017 * Math.cos(yToLat(cy) * Math.PI / 180) / size(), most = metre * 160
  const length = [5, 2, 1].map(k => k * 10 ** Math.floor(Math.log10(most))).find(v => v <= most)
  scale.textContent = length >= 1000 ? `${num(length / 1000)} km` : `${num(length)} m`
  scale.style.width = length / metre + 'px'
  drawRange()
  const { failed, fresh } = streets.rest(cx, cy, z, w, hh)
  fail.hidden = !failed
  const r = root.getBoundingClientRect(), old = String(panels)
  panels = [legend, zoomIn.parentNode, all, note, fail, show, scale, range, credit].filter(e => !e.hidden && (e !== legend || z < near)).map(e => { const b = e.getBoundingClientRect(); return [b.left - r.left - 4, b.top - r.top - 4, b.right - r.left + 4, b.bottom - r.top + 4] })
  if (fresh || String(panels) !== old) redraw()
  fetchCovers(); fetchTowns()
}

/** The base map is drawn a bit larger than the window, then only moved and stretched until it no longer suffices. */
let plate = null, colors, dpr = 1
const sheet = document.createElement('canvas')
function drawPlate(s) {
  if (!colors) {
    const css = getComputedStyle(root)
    colors = Object.fromEntries(['sea', 'land', 'coast', 'river', 'urban', 'border', 'text', 'soft', 'halo', 'green', 'wood', 'sand', 'ice', 'building', 'road', 'roadedge', 'main', 'mainedge', 'path', 'rail'].map(n => [n, css.getPropertyValue('--map-' + n).trim()]))
    font = getComputedStyle(document.body).fontFamily
  }
  const pw = w * (1 + 2 * MARGIN), ph = hh * (1 + 2 * MARGIN)
  let k = 1, dx = 0, dy = 0
  const measure = () => {
    k = 2 ** (z - plate.z)
    dx = plate.cx - cx; dx = (dx - Math.round(dx)) * s + w / 2 - pw / 2 * k; dy = (plate.cy - cy) * s + hh / 2 - ph / 2 * k
    return k > .7 && k < 1.6 && dx <= 0 && dy <= 0 && dx + pw * k >= w && dy + ph * k >= hh
  }
  if (!plate || !measure()) {
    plate = { cx, cy, z }
    sheet.width = Math.round(pw * dpr); sheet.height = Math.round(ph * dpr)
    paint(sheet.getContext('2d', { alpha: false }), { size: s, left: cx * s - pw / 2, top: cy * s - ph / 2, w: pw, h: ph })
    measure()
  }
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
  ctx.imageSmoothingEnabled = k !== 1
  ctx.drawImage(sheet, k === 1 ? Math.round(dx * dpr) / dpr : dx, k === 1 ? Math.round(dy * dpr) / dpr : dy, pw * k, ph * k)
}
function paint(g, v) {
  g.setTransform(dpr, 0, 0, dpr, 0, 0)
  g.fillStyle = colors.sea; g.fillRect(0, 0, v.w, v.h)
  if (!base) return
  g.lineJoin = g.lineCap = 'round'
  const path = (name, closed) => { const p = new Path2D(); trace(base[name], v, p, closed); return p }
  const stroke = (p, color, width) => { g.strokeStyle = color; g.lineWidth = width; g.stroke(p) }
  const land = new Path2D(), coast = new Path2D()
  trace(base.land, v, land, true, coast)
  g.fillStyle = colors.land; g.fill(land)
  if (z > 6.5 && z < 14) { g.globalAlpha = smooth(6.5, 7.5, z) * (1 - smooth(12, 14, z)); g.fillStyle = colors.urban; g.fill(path('urban', true)); g.globalAlpha = 1 }
  if (z > 4.5) { g.globalAlpha = smooth(4.5, 6, z); stroke(path('rivers', false), colors.river, clamp((z - 3) / 4, .5, 2.2)); g.globalAlpha = 1 }
  g.fillStyle = colors.sea; g.fill(path('lakes', true))
  stroke(coast, colors.coast, 1)
  stroke(path('borders', false), colors.border, clamp(z / 4.5, .7, 2))
}

// ---------- heat ----------
const glow = document.createElement('canvas')
let buffer = new Float32Array(0), palette
const STOPS = { light: [[0, 246, 183, 60, 0], [.12, 247, 190, 70, 120], [.4, 243, 146, 45, 195], [.7, 222, 84, 45, 220], [1, 170, 28, 52, 235]], dark: [[0, 246, 160, 40, 0], [.12, 224, 132, 40, 110], [.4, 246, 160, 45, 190], [.7, 255, 200, 90, 225], [1, 255, 244, 205, 245]] }
function makePalette() {
  const stops = STOPS[night.matches ? 'dark' : 'light']
  palette = new Uint32Array(256)
  const bytes = new Uint8Array(palette.buffer)
  for (let i = 0; i < 256; i++) {
    const t = i / 255, j = Math.max(1, stops.findIndex(s => s[0] >= t)), a = stops[j - 1], b = stops[j], k = (t - a[0]) / (b[0] - a[0])
    for (let c = 0; c < 4; c++) bytes[i * 4 + c] = a[c + 1] + (b[c + 1] - a[c + 1]) * k
  }
}
const strengthOfHeat = () => z < near ? 1 : 1 - .62 * smooth(near, near + 1, z) - .38 * smooth(near + 2, near + 4, z)
/** On a logarithmic scale one photo is still visible next to a place with thousands. */
const warmth = (d, top) => Math.min(1, (Math.log(1 + 4 * d) / top) ** 1.3)
/** Photos in the fullest place of the whole world, not of the view, so colours do not change while moving. Smooth between levels. */
function fullest() {
  const level = Math.floor(z), most = l => Math.log(1 + 4 * photos.cells(l).most)
  return most(level + 2) + (most(level + 3) - most(level + 2)) * (z - level)
}
function drawRange() {
  const most = fullest(), top = Math.max(3, most), count = v => (Math.exp(v) - 1) / 4, strength = strengthOfHeat()
  // Closer the pictures say the numbers, and single photos everywhere have a single colour.
  range.hidden = !photos.n || strength < .5 || count(most) < 1.5
  if (range.hidden) return
  const from = warmth(1, top), to = warmth(count(most), top), at = i => from + (to - from) * i
  const round = v => { const k = 10 ** Math.max(0, Math.floor(Math.log10(v)) - 1); return Math.round(v / k) * k }
  const end = round(count(most)), half = round(count(top * at(.5) ** (1 / 1.3)))
  const more = photos.groups(Math.floor(z) + 2)[0].n > end * 1.1 ? ' a víc' : '' // places close together shine as one
  range.lastChild.replaceChildren(...[1, half > 1 && half < end && half, end].map((v, i) => h('span', v ? num(v) + (i === 2 ? more : '') : '')))
  if (!palette) makePalette()
  const bytes = new Uint8Array(palette.buffer), color = t => { const i = (t * 255 | 0) * 4; return `rgba(${bytes[i]}, ${bytes[i + 1]}, ${bytes[i + 2]}, ${bytes[i + 3] / 255 * strength})` }
  range.children[1].style.backgroundImage = `linear-gradient(to right, ${Array.from({ length: 13 }, (_, i) => color(at(i / 12)))})`
}
function drawHeat(s) {
  const strength = strengthOfHeat()
  if (!photos.n || strength <= 0) return
  if (!palette) makePalette()
  const gw = Math.ceil(w / HEAT_CELL), gh = Math.ceil(hh / HEAT_CELL), level = Math.floor(z)
  if (glow.width !== gw || glow.height !== gh) { glow.width = gw; glow.height = gh }
  const v = { size: s / HEAT_CELL, left: (cx * s - w / 2) / HEAT_CELL, top: (cy * s - hh / 2) / HEAT_CELL }
  const { buf, a, W, r } = heat(photos.cells(level + 4), v, gw, gh, 2.7, buffer)
  buffer = buf
  const top = Math.max(3, fullest())
  const g = glow.getContext('2d'), image = g.createImageData(gw, gh), out = new Uint32Array(image.data.buffer)
  for (let j = 0, o = 0; j < gh; j++) for (let i = 0, p = (j + r) * W + r; i < gw; i++, o++, p++) {
    const d = a[p]
    if (d > .001) out[o] = palette[warmth(d, top) * 255 | 0]
  }
  g.putImageData(image, 0, 0)
  ctx.globalAlpha = strength
  ctx.imageSmoothingEnabled = true; ctx.imageSmoothingQuality = 'high'
  ctx.drawImage(glow, 0, 0, gw * HEAT_CELL, gh * HEAT_CELL)
  ctx.globalAlpha = 1
}

// ---------- groups of photos ----------
const shown = new Map(), covers = new Map()
let sliding = false
function clearMarks() { for (const m of shown.values()) m.el.remove(); shown.clear(); tip.hidden = true }
const names = new WeakMap()
function nameOf(g) { let n = names.get(g); if (!n) names.set(g, n = photos.near(photos.members(g))); return n }
/** Places buttons over the canvas: transparent ones over the heat, pictures when closer. Returns the room they take. */
function placeMarks(s, dt) {
  root.classList.toggle('far', z < near)
  const level = clamp(Math.floor(z) + 2, 3, MAX_ZOOM + 2), pad = 60, visible = []
  for (const g of photos.groups(level)) {
    let dx = g.x - cx
    dx -= Math.round(dx)
    const x = dx * s + w / 2, y = (g.y - cy) * s + hh / 2
    if (x > -pad && x < w + pad && y > -pad && y < hh + pad) visible.push([g, x, y])
    if (visible.length >= 200) break // the largest come first
  }
  const keep = new Set(), taken = []
  sliding = false
  for (const [g, x, y] of visible) {
    keep.add(g.id)
    let m = shown.get(g.id)
    if (!m) { m = { el: makeMark(), dx: 0, dy: 0 }; shown.set(g.id, m); marks.append(m.el); paintCover(m, g.id) }
    if (m.g !== g) {
      // The same newest photo now stands for a different group: slide there instead of jumping.
      if (m.g && !calm.matches) { let d = m.g.x - g.x; d -= Math.round(d); m.dx += d * s; m.dy += (m.g.y - g.y) * s }
      m.g = g; m.el.group = g; m.r = 27 + Math.min(17, Math.log2(g.n) * 2)
      m.el.style.setProperty('--r', m.r + 'px')
      m.el.lastChild.textContent = g.n > 9999 ? `${num(Math.round(g.n / 1000))} tis.` : num(g.n)
      m.el.classList.toggle('one', g.n === 1)
      m.el.label = null
    }
    if (m.dx || m.dy) {
      const k = Math.exp(-dt / 90)
      m.dx *= k; m.dy *= k
      if (Math.hypot(m.dx, m.dy) < .5 || Math.hypot(m.dx, m.dy) > 400) m.dx = m.dy = 0; else sliding = true
    }
    m.el.style.transform = `translate(${(x + m.dx).toFixed(1)}px, ${(y + m.dy).toFixed(1)}px)`
    if (z >= near) taken.push([x + m.dx - m.r, y + m.dy - m.r, x + m.dx + m.r, y + m.dy + m.r + 6])
  }
  for (const [id, m] of shown) if (!keep.has(id)) { if (m.el === hovered) hover(null); if (m.el === document.activeElement) focusMap(); m.el.remove(); shown.delete(id) }
  if (hovered) placeTip()
  return taken
}
function makeMark() {
  const el = h('button.mark', { type: 'button', onclick: () => open(el.group), onpointerenter: e => { if (e.pointerType === 'mouse') hover(el) }, onpointerleave: () => hover(null), onfocus: () => hover(el), onblur: () => hover(null) }, h('span.pic'), h('span.count'))
  return el
}
function describe(g) { const { name, others } = nameOf(g); return (name ? name + (others ? ' a další místa' : '') + ' · ' : '') + (g.label ??= idsN(photos.members(g).map(i => photos.photos[i][0]))) }
function open(g) {
  tip.hidden = true
  if (g.n === 1) return on.photo(g.id)
  on.area(photos.boxes(g), nameOf(g))
}
let hovered = null
function hover(el) {
  if (fingers.size) return
  hovered = el
  tip.hidden = !el
  if (el) { tip.textContent = describe(el.group); placeTip() }
}
function placeTip() {
  const m = shown.get(hovered.group.id)
  if (!m) return
  if (tip.textContent !== describe(m.g)) tip.textContent = describe(m.g)
  const r = m.el.getBoundingClientRect(), b = root.getBoundingClientRect(), half = tip.offsetWidth / 2 + 8, above = r.top - b.top > 60
  tip.style.transform = `translate(${clamp(r.left + r.width / 2 - b.left, half, Math.max(half, w - half))}px, ${above ? r.top - b.top - 10 : r.bottom - b.top + 46}px) translate(-50%, -100%)`
}
async function fetchCovers() {
  for (const m of shown.values()) if (!m.el.label) { m.el.label = describe(m.g); m.el.setAttribute('aria-label', `${m.el.label}, ukázat`) }
  const ids = [...shown.keys()].filter(id => !covers.has(id))
  if (!ids.length || z < near - 1) return
  ids.forEach(id => covers.set(id, null))
  try { for (const d of await call('details', { ids })) { covers.set(d.id, d); const m = shown.get(d.id); if (m) paintCover(m, d.id) } } catch (e) { ids.forEach(id => covers.delete(id)); console.error(e) }
}
function paintCover(m, id) {
  const d = covers.get(id)
  if (!d || m.v === d.v) return
  m.v = d.v
  const none = () => m.el.firstChild.replaceChildren(icon(d.offline ? 'cloud' : d.video ? 'film' : 'photos')), img = h('img', { alt: '', draggable: false })
  let tries = 0
  img.onload = () => img.classList.add('ok')
  img.onerror = () => { if (!img.isConnected) return; if (d.offline || ++tries > 2) none(); else setTimeout(() => { if (img.isConnected) img.src = foto('thumb', id, d.v) + '&r=' + tries }, 400 * tries) }
  img.src = foto('thumb', id, d.v)
  m.el.firstChild.replaceChildren(img, ...(d.video ? [h('i', icon('play'))] : []))
}

// ---------- labels ----------
let font = 'sans-serif', towns = [], townsFor = null, asking = false
const alpha = new Map(), widths = new Map()
async function fetchTowns() {
  if (asking) return
  const s = size(), ww = w / s, wh = hh / s
  if (townsFor && Math.abs(townsFor.z - z) < .6 && Math.abs(mod1(townsFor.cx - cx + .5) - .5) < ww * .4 && Math.abs(townsFor.cy - cy) < wh * .4) return
  asking = true
  try {
    const at = { cx, cy, z }, list = await call('towns', { area: viewBox(cx, cy, ww * 2, wh * 2), n: 260 })
    townsFor = at
    towns = list.map(([name, lat, lon, people]) => ({ name, x: lonToX(lon), y: latToY(lat), people, id: name + lat }))
    redraw()
  } catch (e) { console.error(e) } finally { asking = false }
}
function drawLabels(s, dt, taken) {
  const seen = new Set(), least = 10 ** (6.4 - .56 * (z - 3))
  let fading = false
  const width = (text, f) => { let v = widths.get(f + text); if (v === undefined) { if (widths.size > 3000) widths.clear(); ctx.font = f; widths.set(f + text, v = ctx.measureText(text).width) } return v }
  const free = b => b[0] > 4 && b[2] < w - 4 && taken.every(t => b[2] < t[0] || b[0] > t[2] || b[3] < t[1] || b[1] > t[3])
  const text = (id, name, f, color, x, y) => {
    seen.add(id)
    let a = alpha.get(id) ?? (calm.matches ? 1 : 0)
    if (a < 1) { a = Math.min(1, a + dt / 180); fading = true }
    alpha.set(id, a)
    ctx.globalAlpha = a; ctx.font = f; ctx.strokeStyle = colors.halo; ctx.fillStyle = color
    ctx.strokeText(name, x, y); ctx.fillText(name, x, y)
  }
  ctx.textBaseline = 'middle'; ctx.lineJoin = 'round'; ctx.lineWidth = 3.5
  const point = p => { let dx = p.x - cx; dx -= Math.round(dx); return [dx * s + w / 2, (p.y - cy) * s + hh / 2] }
  const lands = small => { if (z < 7.2) for (const c of countries) {
    if (c.from > z + .4 || c.from >= 5 !== small) continue
    const f = `650 ${z < 4 ? 13 : 15}px ${font}`, t = width(c.name, f) / 2, [x, y] = point(c), b = [x - t - 6, y - 11, x + t + 6, y + 11]
    if (y < -20 || y > hh + 20 || !free(b)) continue
    taken.push(b); text('c' + c.name, c.name, f, colors.soft, x - t, y)
  } }
  lands(false)
  const detailed = streets.places()
  for (const p of detailed.length ? detailed : towns) {
    if (p.people < least && z < 12) break
    const [x, y] = point(p)
    if (x < -50 || x > w + 50 || y < -20 || y > hh + 20) continue
    const big = p.big ?? p.people > least * 12, f = `${big ? 650 : 500} ${big ? 15 : 13}px ${font}`, t = width(p.name, f)
    // The last two places are for a town hidden below a picture of its photos.
    const spot = (p.dot === false ? [[x - t / 2, y]] : [[x + 7, y], [x - 7 - t, y], [x - t / 2, y - 14], [x - t / 2, y + 14], ...big ? [[x - t / 2, y - 58], [x - t / 2, y + 66]] : []]).find(([a, b]) => free([a - 3, b - 9, a + t + 3, b + 9]))
    if (!spot) continue
    taken.push([spot[0] - 12, spot[1] - 15, spot[0] + t + 12, spot[1] + 15], [x - 4, y - 4, x + 4, y + 4])
    text(p.id, p.name, f, colors.text, ...spot)
    if (p.dot === false || Math.abs(spot[1] - y) > 20) continue
    ctx.beginPath(); ctx.arc(x, y, big ? 3 : 2.2, 0, 7); ctx.lineWidth = 2; ctx.stroke(); ctx.fill(); ctx.lineWidth = 3.5
  }
  const same = new Map()
  for (const n of streets.names()) {
    const [x, y] = point(n), a = Math.abs(Math.cos(n.angle)), b = Math.abs(Math.sin(n.angle)), rx = a * n.wide / 2 + b * 8 + 3, ry = b * n.wide / 2 + a * 8 + 2, r = [x - rx, y - ry, x + rx, y + ry]
    if (x < 0 || x > w || y < 0 || y > hh || !free(r) || same.get(n.name)?.some(([c, d]) => Math.hypot(c - x, d - y) < 240)) continue
    same.set(n.name, [...same.get(n.name) ?? [], [x, y]]); taken.push(r)
    ctx.save(); ctx.translate(x, y); ctx.rotate(n.angle)
    text(n.id, n.name, STREET(), colors.text, -n.wide / 2, 0)
    ctx.restore()
  }
  lands(true) // the Vatican must not push out Rome
  ctx.globalAlpha = 1
  for (const id of alpha.keys()) if (!seen.has(id)) alpha.delete(id)
  return fading
}

// ---------- mouse, touch and keyboard ----------
const fingers = new Map()
let pinch = 0, pinching = false
let start = null, speed = [0, 0], dragged = false, stamp = 0
const at = e => { const r = root.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] }
function middle() { const p = [...fingers.values()], n = p.length; return { x: p.reduce((s, q) => s + q[0], 0) / n, y: p.reduce((s, q) => s + q[1], 0) / n, d: n > 1 ? Math.hypot(p[0][0] - p[1][0], p[0][1] - p[1][1]) : 0 } }
stage.addEventListener('pointerdown', e => {
  if (e.button) return
  if (!fingers.size) dragged = false
  fingers.set(e.pointerId, at(e)); move = null; start = middle(); speed = [0, 0]
})
stage.addEventListener('pointermove', e => {
  if (!fingers.has(e.pointerId)) return
  const from = middle()
  fingers.set(e.pointerId, at(e))
  const to = middle()
  if (!dragged && fingers.size === 1 && Math.hypot(to.x - start.x, to.y - start.y) < 5) { fingers.set(e.pointerId, [from.x, from.y]); return }
  // Capturing only now keeps an ordinary click on a group working.
  if (!dragged) { dragged = true; hovered = null; tip.hidden = true; root.classList.add('drag') }
  if (!stage.hasPointerCapture(e.pointerId)) stage.setPointerCapture(e.pointerId)
  const dt = Math.max(1, e.timeStamp - stamp), k = Math.min(1, dt / 40)
  stamp = e.timeStamp
  speed = [speed[0] * (1 - k) + (to.x - from.x) / dt * k, speed[1] * (1 - k) + (to.y - from.y) / dt * k]
  pan(to.x - from.x, to.y - from.y)
  if (from.d > 10 && to.d > 10) zoomAt(z + Math.log2(to.d / from.d), to.x, to.y)
})
function release(e) {
  if (!fingers.delete(e.pointerId)) return
  if (fingers.size) return
  root.classList.remove('drag')
  if (dragged && !calm.matches && e.timeStamp - stamp < 60 && Math.hypot(...speed) > .15) {
    let [vx, vy] = speed.map(v => clamp(v, -3, 3))
    move = dt => { pan(vx * dt, vy * dt); const k = Math.exp(-dt / 220); vx *= k; vy *= k; return Math.hypot(vx, vy) > .02 }
  }
  redraw()
}
stage.addEventListener('pointerup', release)
stage.addEventListener('pointercancel', release)
stage.addEventListener('click', e => { if (dragged) { e.stopPropagation(); e.preventDefault(); dragged = false } }, true)
stage.addEventListener('dblclick', e => { if (!e.target.closest('.mark')) glide(1.3, ...at(e)) })
stage.addEventListener('wheel', e => {
  e.preventDefault()
  // Pinching on a trackpad arrives as a wheel with Ctrl and much smaller steps.
  const by = -e.deltaY * (e.deltaMode === 1 ? 30 : e.deltaMode === 2 ? 300 : 1) * (e.ctrlKey ? .011 : .0035)
  glide(clamp(by, -.9, .9), ...at(e))
}, { passive: false })
// The system browser on macOS reports pinching with events of its own.
stage.addEventListener('gesturestart', e => { e.preventDefault(); pinch = z; pinching = true; move = null })
stage.addEventListener('gesturechange', e => { e.preventDefault(); touched = true; zoomAt(pinch + Math.log2(e.scale), ...at(e)); redraw() })
stage.addEventListener('gestureend', e => { e.preventDefault(); pinching = false; redraw() })
root.addEventListener('keydown', e => {
  if (e.metaKey || e.ctrlKey || e.altKey) return
  const to = { ArrowLeft: [1, 0], ArrowRight: [-1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[e.key]
  if (to) { const s = size(); touched = true; fly({ cx: cx - to[0] * w * .3 / s, cy: cy - to[1] * hh * .3 / s, z }) }
  else if (e.key === '+' || e.key === '=') step(1)
  else if (e.key === '-') step(-1)
  else if (e.key === 'Home' || e.key === '0') all.click()
  else return
  e.preventDefault(); e.stopPropagation()
})

// ---------- size and theme ----------
function resize() {
  const nw = root.clientWidth, nh = root.clientHeight, ratio = Math.min(2, devicePixelRatio || 1)
  if (!nw || !nh || nw === w && nh === hh && ratio === dpr) return
  w = nw; hh = nh; dpr = ratio
  canvas.width = Math.round(w * dpr); canvas.height = Math.round(hh * dpr)
  plate = null
  touched || !photos.n ? settle() : fit(false)
  // Setting the size wipes the canvas; drawing at once avoids a flash.
  if (frame) cancelAnimationFrame(frame)
  tick(performance.now())
}
new ResizeObserver(resize).observe(root)
night.addEventListener('change', () => { streets.repaint(); colors = palette = plate = null; redraw() })
