// Map maths without the DOM, so that node can test it: projection, grouping of photos, heat and shapes of the base map.
// World coordinates are Web Mercator scaled to 0–1, x grows to the east and y to the south.
const clamp = (v, a, b) => Math.max(a, Math.min(b, v))
export const mod1 = x => x - Math.floor(x)
export const lonToX = lon => (lon + 180) / 360
export const latToY = lat => { const s = Math.sin(lat * Math.PI / 180); return clamp(.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI), 0, 1) }
export const xToLon = x => x * 360 - 180
export const yToLat = y => Math.atan(Math.sinh(Math.PI * (1 - 2 * y))) * 180 / Math.PI
/** Box [west, south, east, north] for the core. The world ends at 85° on the map, but photos from the poles belong to its edge. */
const box = (x0, y0, x1, y1) => [xToLon(x0), y1 >= 1 ? -91 : yToLat(y1), xToLon(x1), y0 <= 0 ? 91 : yToLat(y0)]
export function viewBox(cx, cy, w, h) {
  if (w >= 1) return box(0, cy - h / 2, 1, cy + h / 2)
  return box(mod1(cx - w / 2), cy - h / 2, mod1(cx + w / 2), cy + h / 2)
}

// ---------- photos ----------
const DEEP = 22, SIDE = 2 ** DEEP
const spread = v => { v = (v | v << 8) & 0xff00ff; v = (v | v << 4) & 0xf0f0f0f; v = (v | v << 2) & 0x33333333; return (v | v << 1) & 0x55555555 }
const zorder = (c, r) => (spread(c >> 11) + 2 * spread(r >> 11)) * 2 ** 22 + spread(c & 2047) + 2 * spread(r & 2047)

/**
 * Photos sorted along the Z-order curve: every grid cell of every level is then one continuous range,
 * so a level is computed by a single pass and only once.
 */
export class Photos {
  constructor({ places = [], photos = [] } = {}) {
    const n = this.n = photos.length, key = new Float64Array(n), order = new Uint32Array(n)
    photos.forEach((p, i) => {
      order[i] = i
      key[i] = zorder(Math.min(SIDE - 1, Math.floor(lonToX(p[2]) * SIDE)), Math.min(SIDE - 1, Math.floor(latToY(p[1]) * SIDE)))
    })
    order.sort((a, b) => key[a] - key[b] || a - b)
    this.places = places; this.photos = photos; this.order = order
    this.key = Float64Array.from(order, i => key[i])
    this.sx = new Float64Array(n + 1); this.sy = new Float64Array(n + 1)
    for (let i = 0; i < n; i++) {
      const p = photos[order[i]]
      this.sx[i + 1] = this.sx[i] + lonToX(p[2]); this.sy[i + 1] = this.sy[i] + latToY(p[1])
    }
    this.cellCache = []; this.groupCache = []
  }
  /** Occupied cells of a grid with 2^level columns: where each starts in the order, and the average position of its photos. */
  cells(level) {
    if (this.cellCache[level]) return this.cellCache[level]
    const { n, key, sx, sy } = this, step = 4 ** (DEEP - level), from = []
    let last = -1
    for (let i = 0; i < n; i++) { const k = Math.floor(key[i] / step); if (k !== last) { from.push(i); last = k } }
    from.push(n)
    const count = from.length - 1, x = new Float64Array(count), y = new Float64Array(count)
    let most = 0
    for (let c = 0; c < count; c++) {
      const a = from[c], b = from[c + 1]
      x[c] = (sx[b] - sx[a]) / (b - a); y[c] = (sy[b] - sy[a]) / (b - a)
      if (b - a > most) most = b - a
    }
    return this.cellCache[level] = { count, from: Uint32Array.from(from), x, y, most }
  }
  /**
   * Groups for one level: cells, joined with neighbours whose centre is closer than one cell. A group is a set of whole cells,
   * so the core finds exactly the photos that were counted here. Moving the map does not change it.
   */
  groups(level) {
    if (this.groupCache[level]) return this.groupCache[level]
    const { count, from, x, y } = this.cells(level), side = 2 ** level
    const col = new Uint32Array(count), row = new Uint32Array(count), at = new Map(), size = c => from[c + 1] - from[c]
    for (let c = 0; c < count; c++) {
      const p = this.photos[this.order[from[c]]]
      col[c] = Math.min(side - 1, Math.floor(lonToX(p[2]) * side)); row[c] = Math.min(side - 1, Math.floor(latToY(p[1]) * side))
      at.set(col[c] * side + row[c], c)
    }
    const taken = new Uint8Array(count), out = []
    for (const c of Uint32Array.from({ length: count }, (_, i) => i).sort((a, b) => size(b) - size(a) || a - b)) {
      if (taken[c]) continue
      taken[c] = 1
      const g = { n: size(c), x: x[c] * size(c), y: y[c] * size(c), cells: [c], cols: [col[c]], rows: [row[c]] }
      for (let dc = -1; dc <= 1; dc++) for (let dr = -1; dr <= 1; dr++) {
        const r = row[c] + dr, o = r < 0 || r >= side ? undefined : at.get((col[c] + dc + side) % side * side + r)
        if (o === undefined || taken[o]) continue
        let dx = x[o] - x[c]
        dx -= Math.round(dx) // the neighbour may be on the other side of the 180° meridian
        if (Math.hypot(dx, y[o] - y[c]) * side >= 1) continue
        taken[o] = 1
        g.n += size(o); g.x += (x[c] + dx) * size(o); g.y += y[o] * size(o)
        g.cells.push(o); g.cols.push(col[o]); g.rows.push(row[o])
      }
      g.x = mod1(g.x / g.n); g.y /= g.n
      let first = Infinity
      for (const o of g.cells) for (let i = from[o]; i < from[o + 1]; i++) if (this.order[i] < first) first = this.order[i]
      g.id = this.photos[first][0] // the newest photo stands for the group
      g.level = level
      out.push(g)
    }
    return this.groupCache[level] = out
  }
  boxes(g) { const s = 2 ** g.level; return g.cols.map((c, i) => box(c / s, g.rows[i] / s, (c + 1) / s, (g.rows[i] + 1) / s)) }
  /** Photos of a group, as indexes into `photos`. */
  members(g) { const { from } = this.cells(g.level); return g.cells.flatMap(c => [...this.order.subarray(from[c], from[c + 1])]) }
  inside([w, s, e, n]) {
    const out = []
    this.photos.forEach(([, lat, lon], i) => { if (lat >= s && lat < n && (w <= e ? lon >= w && lon < e : lon >= w || lon < e)) out.push(i) })
    return out
  }
  /** Name for a set of photos: the most common place, and how many others there are when it does not prevail. */
  near(members) {
    const count = new Map()
    let named = 0
    for (const i of members) { const p = this.photos[i][3]; if (this.places[p]) { named++; count.set(p, (count.get(p) ?? 0) + 1) } }
    if (!named) return { name: '', others: 0 }
    const [place, n] = [...count].reduce((a, b) => b[1] > a[1] ? b : a)
    return { name: this.places[place], others: n > named * .6 ? 0 : count.size - 1 }
  }
  /** Centre and size of the smallest piece of the world with all photos; it may cross the 180° meridian. */
  bounds() {
    if (!this.n) return { cx: .5, cy: .4, w: 1, h: .6 }
    let y0 = 1, y1 = 0
    const xs = Float64Array.from(this.photos, p => { const y = latToY(p[1]); y0 = Math.min(y0, y); y1 = Math.max(y1, y); return lonToX(p[2]) }).sort()
    let gap = xs[0] + 1 - xs.at(-1), start = xs[0]
    for (let i = 1; i < xs.length; i++) if (xs[i] - xs[i - 1] > gap) { gap = xs[i] - xs[i - 1]; start = xs[i] }
    // Photos from all over the world: rather the whole map as people know it, with Europe in the middle.
    const wide = gap < .5
    return { cx: wide ? .53 : mod1(start + (1 - gap) / 2), cy: (y0 + y1) / 2, w: wide ? 1 : 1 - gap, h: y1 - y0 }
  }
}

// ---------- heat ----------
/**
 * Density of photos on a coarse grid of `w` × `h` points, where one lonely photo has the value 1 in its middle.
 * `left`, `top` and `size` place the world on the grid. Photos go in as cells and then the whole grid is blurred,
 * so the price does not grow with their number.
 */
export function heat({ count, from, x, y }, { left, top, size }, w, h, sigma, buf) {
  const r = Math.ceil(sigma * 4), W = w + 2 * r, H = h + 2 * r
  if (buf.length !== W * H * 2) buf = new Float32Array(W * H * 2)
  const a = buf.subarray(0, W * H), b = buf.subarray(W * H)
  a.fill(0)
  for (let c = 0; c < count; c++) {
    const py = y[c] * size - top + r - .5
    if (py < 0 || py >= H - 1) continue
    for (let k = -1; k <= 1; k++) {
      const px = (x[c] + k) * size - left + r - .5
      if (px < 0 || px >= W - 1) continue
      const ix = px | 0, iy = py | 0, fx = px - ix, fy = py - iy, n = from[c + 1] - from[c], i = iy * W + ix
      a[i] += n * (1 - fx) * (1 - fy); a[i + 1] += n * fx * (1 - fy); a[i + W] += n * (1 - fx) * fy; a[i + W + 1] += n * fx * fy
    }
  }
  const kernel = Float32Array.from({ length: r + 1 }, (_, i) => Math.exp(-i * i / (2 * sigma * sigma)))
  for (let j = 0; j < H; j++) for (let i = r; i < W - r; i++) {
    const o = j * W + i
    let s = a[o]
    for (let k = 1; k <= r; k++) s += kernel[k] * (a[o - k] + a[o + k])
    b[o] = s
  }
  for (let j = r; j < H - r; j++) for (let i = r; i < W - r; i++) {
    const o = j * W + i
    let s = b[o]
    for (let k = 1; k <= r; k++) s += kernel[k] * (b[o - k * W] + b[o + k * W])
    a[o] = s
  }
  return { buf, a, W, r }
}

// ---------- base map ----------
/** Reads map.bin, its format is described in tools/make_map.py. */
export function readBase(buffer) {
  const bytes = new Uint8Array(buffer), start = 4 + new DataView(buffer).getUint32(0, true)
  const head = JSON.parse(new TextDecoder().decode(bytes.subarray(4, start))), layers = {}
  let at = start
  const next = () => { let n = 0, shift = 0, b; do { b = bytes[at++]; n |= (b & 127) << shift; shift += 7 } while (b > 127); return n }
  const step = () => { const n = next(); return n & 1 ? -(n + 1) / 2 : n / 2 }
  for (const name of head.layers) layers[name] = Array.from({ length: next() }, () => {
    const n = next(), xs = new Float32Array(n), ys = new Float32Array(n)
    let lon = 0, lat = 0, x0 = 1, x1 = 0, y0 = 1, y1 = 0
    for (let i = 0; i < n; i++) {
      lon += step(); lat += step()
      const x = xs[i] = lonToX(lon / 1000), y = ys[i] = latToY(lat / 1000)
      if (x < x0) x0 = x; if (x > x1) x1 = x; if (y < y0) y0 = y; if (y > y1) y1 = y
    }
    return { xs, ys, x0, x1, y0, y1 }
  })
  return { layers, countries: head.countries }
}
/** Cuts a line or a ring by one side of the view; `axis` is 0 for x and 1 for y, `sign` tells which side stays. */
function cut(pts, axis, limit, sign, closed) {
  const out = [], n = pts.length
  for (let i = closed ? 0 : 2; i < n; i += 2) {
    const j = (i + n - 2) % n, a = (pts[j + axis] - limit) * sign, b = (pts[i + axis] - limit) * sign
    if (!closed && i === 2 && a >= 0) out.push(pts[0], pts[1])
    if (a >= 0 !== b >= 0) {
      const t = a / (a - b), other = pts[j + 1 - axis] + (pts[i + 1 - axis] - pts[j + 1 - axis]) * t
      axis ? out.push(other, limit) : out.push(limit, other)
    }
    if (b >= 0) out.push(pts[i], pts[i + 1])
  }
  return out
}
const MARGIN = 20
/**
 * Adds shapes to a path. `v` places the world on the canvas: left, top, size, and the canvas w and h.
 * Points nobody would see are left out, which makes a detailed map as quick to draw as a simple one.
 * Rings end where they start, so there is no need for the surprisingly slow closePath. `edge` gets the outline of filled shapes without the cut along the 180° meridian.
 */
export function trace(shapes, v, path, closed, edge) {
  const { left, top, size, w, h } = v, R = w + MARGIN, B = h + MARGIN
  for (let k = Math.floor(left / size); k * size - left < R; k++) {
    const x0 = k * size - left, west = Math.round(x0), east = Math.round(x0 + size)
    for (const s of shapes) {
      const l = s.x0 * size + x0, r = s.x1 * size + x0, t = s.y0 * size - top, b = s.y1 * size - top
      if (l > R || r < -MARGIN || t > B || b < -MARGIN || closed && r - l < 1.5 && b - t < 1.5) continue
      let pts = [], held = false, hx = 0, hy = 0, hc = 0, shared = 0, lx = Infinity, ly = 0
      const { xs, ys } = s, n = xs.length
      for (let i = 0; i < n; i++) {
        const x = xs[i] === 0 ? west : xs[i] === 1 ? east : xs[i] * size + x0, y = ys[i] * size - top
        const c = (x < -MARGIN ? 1 : x > R ? 2 : 0) | (y < -MARGIN ? 4 : y > B ? 8 : 0)
        // A run of points beyond the same side of the view cannot come back inside, its ends are enough.
        if (i && shared & c) { shared &= c; held = true; hx = x; hy = y; hc = c; continue }
        if (held) { pts.push(hx, hy); held = false; if (hc & c) { shared = hc & c; held = true; hx = x; hy = y; hc = c; continue } }
        shared = c
        if (!c && i < n - 1 && Math.abs(x - lx) + Math.abs(y - ly) < 1.5) continue
        pts.push(x, y); lx = x; ly = y
      }
      if (held) pts.push(hx, hy)
      if (l < -MARGIN) pts = cut(pts, 0, -MARGIN, 1, closed)
      if (r > R) pts = cut(pts, 0, R, -1, closed)
      if (t < -MARGIN) pts = cut(pts, 1, -MARGIN, 1, closed)
      if (b > B) pts = cut(pts, 1, B, -1, closed)
      if (pts.length < 4) continue
      path.moveTo(pts[0], pts[1]); edge?.moveTo(pts[0], pts[1])
      for (let i = 2; i < pts.length; i += 2) {
        path.lineTo(pts[i], pts[i + 1])
        if (edge) pts[i] === pts[i - 2] && (pts[i] === west || pts[i] === east) ? edge.moveTo(pts[i], pts[i + 1]) : edge.lineTo(pts[i], pts[i + 1])
      }
    }
  }
}
