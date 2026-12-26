// Vector tiles of the close-up map without the DOM: which ones cover the view, and how to read them.

/** The source has nothing deeper; closer views are drawn from these. */
export const DEEPEST = 14
/** Squares of the world that cover the view, from its middle. At zoom z a square is about 512 px wide. `shift` moves it to the right copy of the world. */
export function cover(cx, cy, z, w, h) {
  const level = Math.max(0, Math.round(z) - 1), n = 2 ** level, size = 256 * 2 ** z, out = []
  const x0 = Math.floor((cx - w / 2 / size) * n), x1 = Math.ceil((cx + w / 2 / size) * n)
  const y0 = Math.max(0, Math.floor((cy - h / 2 / size) * n)), y1 = Math.min(n, Math.ceil((cy + h / 2 / size) * n))
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) {
    const wrapped = (x % n + n) % n
    out.push({ z: level, x: wrapped, y, shift: (x - wrapped) / n, far: Math.hypot((x + .5) / n - cx, (y + .5) / n - cy) })
  }
  return out.sort((a, b) => a.far - b.far)
}
/** The downloaded tile a square is drawn from. */
export function sourceOf({ z, x, y }) { const d = Math.max(0, z - DEEPEST); return [z - d, Math.floor(x / 2 ** d), Math.floor(y / 2 ** d)] }

// ---------- reading (the Mapbox Vector Tile format, which is Protocol Buffers) ----------
const text = new TextDecoder()
class Reader {
  constructor(b) { this.b = b; this.i = 0; this.view = new DataView(b.buffer, b.byteOffset, b.length) }
  number() {
    let n = 0, k = 1, b
    do { if (this.i >= this.b.length) throw new Error('The tile ends too soon.'); b = this.b[this.i++]; n += (b & 127) * k; k *= 128 } while (b > 127)
    return n
  }
  bytes() { const n = this.number(), a = this.i; this.i += n; if (this.i > this.b.length) throw new Error('The tile ends too soon.'); return this.b.subarray(a, this.i) }
  /** Calls f(field) for every field; what f does not read is skipped. */
  each(f) {
    while (this.i < this.b.length) {
      const tag = this.number(), kind = tag & 7, start = this.i
      f(tag >> 3)
      if (this.i !== start) continue
      if (kind === 0) this.number(); else if (kind === 1) this.i += 8; else if (kind === 2) this.bytes(); else if (kind === 5) this.i += 4; else throw new Error('Unknown field type.')
    }
  }
}
const signed = n => n % 2 ? -(n + 1) / 2 : n / 2
function value(b) {
  const r = new Reader(b)
  let v
  r.each(f => {
    if (f === 1) v = text.decode(r.bytes())
    else if (f === 2) { v = r.view.getFloat32(r.i, true); r.i += 4 }
    else if (f === 3) { v = r.view.getFloat64(r.i, true); r.i += 8 }
    else if (f === 4 || f === 5) v = r.number()
    else if (f === 6) v = signed(r.number())
    else if (f === 7) v = !!r.number()
  })
  return v
}
/** Points in world coordinates, in the same shape as the base map has. */
function shapes(b, type, at, extent) {
  const r = new Reader(b), out = [], n = 2 ** at[0]
  let x = 0, y = 0, xs = [], ys = []
  const close = () => {
    if (xs.length > (type === 1 ? 0 : 1)) {
      let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity
      for (let i = 0; i < xs.length; i++) { const a = xs[i], c = ys[i]; if (a < x0) x0 = a; if (a > x1) x1 = a; if (c < y0) y0 = c; if (c > y1) y1 = c }
      out.push({ xs, ys, x0, x1, y0, y1 })
    }
    xs = []; ys = []
  }
  while (r.i < b.length) {
    const c = r.number(), what = c & 7
    if (what === 7) { if (xs.length) { xs.push(xs[0]); ys.push(ys[0]) } continue }
    for (let k = c >> 3; k > 0; k--) {
      if (what === 1) close()
      x += signed(r.number()); y += signed(r.number())
      xs.push((at[1] + x / extent) / n); ys.push((at[2] + y / extent) / n)
    }
  }
  close()
  return out
}
/** Reads a tile [z, x, y]. `take(layer, tags, type)` returns the group a feature belongs to, or nothing to leave it out. */
export function decode(bytes, at, take, use) {
  const tile = new Reader(bytes)
  tile.each(f => {
    if (f !== 3) return
    const layer = new Reader(tile.bytes()), keys = [], values = [], features = []
    let name = '', extent = 4096
    layer.each(f => {
      if (f === 1) name = text.decode(layer.bytes())
      else if (f === 2) features.push(layer.bytes())
      else if (f === 3) keys.push(text.decode(layer.bytes()))
      else if (f === 4) values.push(layer.bytes())
      else if (f === 5) extent = layer.number()
    })
    const read = []
    for (const b of features) {
      const r = new Reader(b), tags = {}
      let type = 0, geometry = null
      r.each(f => {
        if (f === 2) { const t = new Reader(r.bytes()); while (t.i < t.b.length) { const k = t.number(), v = t.number(); if (values[v]) tags[keys[k]] = read[v] ??= value(values[v]) } }
        else if (f === 3) type = r.number()
        else if (f === 4) geometry = r.bytes()
      })
      const group = geometry && take(name, tags, type)
      if (group) use(group, shapes(geometry, type, at, extent), tags)
    }
  })
}

// ---------- street names ----------
/** Places for a name along a line: straight pieces long enough for it, repeated on long streets. Results are in world coordinates. */
export function anchors({ xs, ys }, size, width) {
  const out = [], n = xs.length, BEND = .2
  let a = 0
  const end = b => {
    const dx = (xs[b] - xs[a]) * size, dy = (ys[b] - ys[a]) * size, length = Math.hypot(dx, dy)
    if (length < width + 10) return
    let angle = Math.atan2(dy, dx)
    if (angle > Math.PI / 2) angle -= Math.PI; else if (angle <= -Math.PI / 2) angle += Math.PI // never upside down
    const count = Math.max(1, Math.floor(length / (width + 280)))
    for (let k = 0; k < count; k++) { const t = (k + .5) / count; out.push({ x: xs[a] + (xs[b] - xs[a]) * t, y: ys[a] + (ys[b] - ys[a]) * t, angle }) }
  }
  for (let i = 1; i < n; i++) {
    const dx = (xs[i] - xs[i - 1]) * size, dy = (ys[i] - ys[i - 1]) * size
    if (i - 1 > a && Math.hypot(dx, dy) > 3) {
      const turn = Math.atan2(dy, dx) - Math.atan2(ys[i - 1] - ys[a], xs[i - 1] - xs[a])
      if (Math.abs(Math.atan2(Math.sin(turn), Math.cos(turn))) > BEND) { end(i - 1); a = i - 1 }
    }
  }
  if (n > 1) end(n - 1)
  return out
}
export const inTile = ([z, x, y], px, py) => { const n = 2 ** z; return px >= x / n && px < (x + 1) / n && py >= y / n && py < (y + 1) / n }
