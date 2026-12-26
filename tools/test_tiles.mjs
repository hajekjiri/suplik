// node --test tools/test_tiles.mjs
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { latToY, lonToX } from '../ui/geo.js'
import { anchors, cover, decode, sourceOf } from '../ui/tiles.js'
import { FROM, createStreets, read } from '../ui/streets.js'

// A tiny encoder, enough to make tiles for the tests.
const num = n => { const o = []; do { o.push(n % 128 + (n > 127 ? 128 : 0)); n = Math.floor(n / 128) } while (n); return o }
const field = (id, b) => typeof b === 'number' ? [...num(id * 8), ...num(b)] : [...num(id * 8 + 2), ...num(b.length), ...b]
const text = s => [...new TextEncoder().encode(s)], zig = n => num(n < 0 ? -n * 2 - 1 : n * 2)
function layer(name, features) {
  const keys = [], values = [], out = []
  for (const [type, points, tags] of features) {
    const t = Object.entries(tags).flatMap(([k, v]) => { if (!keys.includes(k)) keys.push(k); values.push(v); return [...num(keys.indexOf(k)), ...num(values.length - 1)] })
    let x = 0, y = 0
    const step = ([a, b]) => { const r = [...zig(a - x), ...zig(b - y)]; x = a; y = b; return r }
    const g = [...num(9), ...step(points[0]), ...(points.length > 1 ? [...num((points.length - 1) * 8 + 2), ...points.slice(1).flatMap(step)] : []), ...(type === 3 ? num(15) : [])]
    out.push(...field(2, [...field(2, t), ...field(3, type), ...field(4, g)]))
  }
  return field(3, [...field(15, 2), ...field(1, text(name)), ...out, ...keys.flatMap(k => field(3, text(k))), ...values.flatMap(v => field(4, typeof v === 'number' ? field(4, v) : field(1, text(v)))), ...field(5, 4096)])
}
const tile = (...layers) => new Uint8Array(layers.flat())
const size = z => 256 * 2 ** z

test('squares cover the whole view and nothing outside it', () => {
  for (const [w, h] of [[960, 640], [2560, 1300], [5120, 2700], [300, 200]]) for (const z of [FROM, 6.5, 7.49, 10, 10.49, 10.5, 13.7, 19]) for (const [lon, lat] of [[14.4, 50.1], [180, -17], [-179.99, 66], [0, 85], [20, -85]]) {
    const half = h / 2 / size(z), cx = lonToX(lon) % 1, cy = Math.max(half, Math.min(1 - half, latToY(lat))), squares = cover(cx, cy, z, w, h), n = 2 ** squares[0].z
    for (const s of squares) {
      assert.ok(s.x >= 0 && s.x < n && s.y >= 0 && s.y < n && Number.isInteger(s.x) && Number.isInteger(s.shift))
      const [sz, sx, sy] = sourceOf(s)
      assert.ok(sz <= 14 && sx >= 0 && sx < 2 ** sz && sy >= 0 && sy < 2 ** sz)
      const left = (s.x / n + s.shift - cx) * size(z) + w / 2, side = size(z) / n, top = (s.y / n - cy) * size(z) + h / 2
      assert.ok(left < w && left + side > 0 && top < h && top + side > 0, 'outside the view')
      assert.ok(side > 360 && side < 725)
    }
    const across = new Set(squares.map(s => s.x + s.shift * n)).size, down = new Set(squares.map(s => s.y)).size
    assert.equal(squares.length, across * down)
    const xs = squares.map(s => (s.x / n + s.shift - cx) * size(z) + w / 2), ys = squares.map(s => (s.y / n - cy) * size(z) + h / 2), side = size(z) / n
    assert.ok(Math.min(...xs) <= 0 && Math.max(...xs) + side >= w && Math.min(...ys) <= 1e-6 && Math.max(...ys) + side >= h - 1e-6, 'a gap')
    assert.ok(new Set(squares.map(s => sourceOf(s).join())).size <= 256) // the core takes no more
  }
})
test('both sides of the 180° meridian are asked for by their real numbers', () => {
  const xs = cover(0, .5, 12, 900, 300).map(s => s.x)
  assert.ok(xs.includes(0) && xs.includes(2 ** 11 - 1))
})
test('close views share one downloaded tile', () => {
  assert.deepEqual(sourceOf({ z: 18, x: 141571, y: 88802 }), [14, 8848, 5550])
  assert.deepEqual(sourceOf({ z: 9, x: 5, y: 6 }), [9, 5, 6])
})
test('reads lines, areas and names', () => {
  const t = read(tile(
    layer('water', [[3, [[0, 0], [4096, 0], [4096, 4096]], { class: 'lake' }]]),
    layer('transportation', [[2, [[0, 2048], [4096, 2048]], { class: 'primary' }], [2, [[0, 0], [5, 5]], { class: 'ferry' }]]),
    layer('transportation_name', [[2, [[0, 2048], [4096, 2048]], { class: 'primary', name: 'Dlouhá' }]]),
    layer('place', [[1, [[2048, 1024]], { class: 'city', name: 'Wien', 'name:cs': 'Vídeň', rank: 1 }], [1, [[4200, 10]], { class: 'town', name: 'Next door' }], [1, [[9, 9]], { class: 'town', name: '東京', name_int: 'Tokyo' }]]),
    layer('unknown', [[1, [[1, 1]], { class: 'x' }]])), [1, 1, 0], false)
  assert.deepEqual(Object.keys(t.groups).sort(), ['primary', 'water'])
  assert.deepEqual(t.groups.water[0].xs, [.5, 1, 1, .5])
  assert.deepEqual(t.groups.primary[0].ys, [.25, .25])
  assert.deepEqual(t.names.map(n => n.name), ['Dlouhá'])
  assert.deepEqual(t.places.map(p => [p.name, p.x, p.y]), [['Vídeň', .75, .125], ['Tokyo', .5 + 9 / 8192, 9 / 8192]])
  assert.deepEqual(read(new Uint8Array(), [1, 0, 0]).groups, {})
})
test('from afar only main roads are read, mended and without scraps', () => {
  const road = (...points) => [2, points, { class: 'trunk' }]
  const t = read(tile(
    layer('water', [[3, [[0, 0], [4096, 0], [4096, 4096]], { class: 'lake' }]]),
    layer('transportation', [road([1000, 1000], [1300, 1000]), road([1340, 1000], [1700, 1000]), road([2000, 2000], [2100, 2000]), road([4000, 3000], [4100, 3000]), [2, [[0, 0], [4000, 9]], { class: 'primary' }]])), [5, 3, 4])
  assert.deepEqual(Object.keys(t.groups), ['trunk'])
  const xs = t.groups.trunk.map(l => l.xs.map(x => Math.round((x * 32 - 3) * 4096)))
  assert.deepEqual(xs, [[1000, 1300], [1340, 1700], [4000, 4100], [1300, 1340]]) // two pieces, one leading to the next tile, and the mended gap
})
test('a damaged tile is an error, not an endless loop', () => {
  const good = tile(layer('water', [[3, [[0, 0], [4096, 0], [4096, 4096]], { class: 'lake' }]]))
  for (let n = 1; n < good.length; n++) assert.throws(() => decode(good.subarray(0, n), [0, 0, 0], () => 'a', () => {}), undefined, `${n}`)
})
test('names run along straight streets and are never upside down', () => {
  const line = (...p) => ({ xs: p.map(q => q[0]), ys: p.map(q => q[1]) })
  const [a, ...more] = anchors(line([.5, .5], [.4, .5]), 1000, 60)
  assert.deepEqual([a.x, a.y, Math.abs(a.angle), more.length], [.45, .5, 0, 0])
  assert.equal(anchors(line([0, 0], [.05, 0]), 1000, 60).length, 0) // too short
  assert.equal(anchors(line([0, 0], [1, 0]), 1000, 60).length, 2) // repeated on a long street
  assert.equal(anchors(line([0, 0], [.1, 0], [.1, .1]), 1000, 60).length, 2) // one on each side of the corner
  for (const p of [[-1, -1], [1, -1], [-1, 1], [0, 1], [0, -1]]) for (const b of anchors(line([0, 0], p), 200, 60)) assert.ok(b.angle > -Math.PI / 2 - 1e-9 && b.angle <= Math.PI / 2)
})
test('asks only for tiles in view and does not repeat failures', async () => {
  const log = []
  let answer = async () => { throw 'OFFLINE' }
  const s = createStreets({ load: t => { log.push(t.join('/')); return answer(t) }, want: async t => { log.push('want ' + t.length) }, changed() {}, measure: () => 50 })
  const wait = () => new Promise(r => setTimeout(r))
  assert.equal(s.rest(.54, .34, FROM - .01, 900, 600).failed, false)
  assert.deepEqual(log, []) // nothing from afar
  s.rest(.54, .34, 12, 900, 600); await wait()
  const asked = log.length
  assert.match(log[0], /^want \d/)
  for (let i = 0; i < 20; i++) { assert.equal(s.rest(.54, .34, 12, 900, 600).failed, true); await wait() }
  assert.equal(log.length, asked)
  answer = async () => { throw 'LATE' }
  s.rest(.1, .34, 12, 900, 600); await wait()
  const before = log.length
  answer = async () => new ArrayBuffer(0)
  assert.equal(s.rest(.1, .34, 12, 900, 600).failed, false); await wait()
  assert.ok(log.length > before) // what was dropped can be asked for again
  s.rest(.1, .34, FROM - 1, 900, 600)
  assert.equal(log.at(-1), 'want 0')
})
