// node --test tools/test_map.mjs
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { Photos, heat, latToY, lonToX, readBase, trace, viewBox, xToLon, yToLat } from '../ui/geo.js'

const close = (a, b, d = 1e-9) => assert.ok(Math.abs(a - b) < d, `${a} is not ${b}`)
let seed = 7
const random = () => (seed = seed * 16807 % 2147483647) / 2147483647
const cloud = (n, lat, lon, spread) => Array.from({ length: n }, () => [Math.round((lat + (random() - .5) * spread) * 1e6) / 1e6, Math.round((lon + (random() - .5) * spread) * 1e6) / 1e6])
const make = at => new Photos({ places: ['', 'Praha', 'Brno', 'Zlín'], photos: at.map(([lat, lon, place = 0], i) => [i + 100, lat, lon, place]) })

test('projection goes there and back, poles stay on the map', () => {
  for (const v of [-179.5, 0, 14.42]) close(xToLon(lonToX(v)), v)
  for (const v of [-80, 0, 50.08]) close(yToLat(latToY(v)), v)
  assert.equal(latToY(90), 0)
  assert.equal(latToY(-90), 1)
})
test('every photo is in exactly one group and the boxes select exactly its photos', () => {
  const p = make([...cloud(4000, 50, 15, 12), ...cloud(300, -17, 179.99, 0), ...cloud(300, -17, -179.99, 0), [90, 0], [-90, 10], [50, -180], ...cloud(500, 0, 0, 160)])
  for (const level of [1, 2, 3, 5, 8, 12, 19]) {
    const groups = p.groups(level)
    assert.equal(groups.reduce((s, g) => s + g.n, 0), p.n)
    for (const g of groups) {
      const found = new Set(p.boxes(g).flatMap(b => p.inside(b)))
      assert.equal(found.size, g.n)
      assert.deepEqual([...found].sort((a, b) => a - b), p.members(g).sort((a, b) => a - b))
      assert.equal(g.id, 100 + Math.min(...found))
    }
  }
})
test('groups and bounds cross the 180° meridian', () => {
  const p = make([[-17, 179.9], [-17, -179.9], [-17, -179.8]])
  const [g, ...rest] = p.groups(4)
  assert.equal(rest.length, 0)
  assert.ok(g.x < .01 || g.x > .99)
  const b = p.bounds()
  close(b.w, .3 / 360, 1e-6)
  assert.equal(p.inside(viewBox(b.cx, b.cy, .01, .01)).length, 3)
  assert.equal(p.inside(viewBox(.5, .5, .01, .01)).length, 0)
  assert.equal(p.inside(viewBox(.3, .5, 1, .6)).length, 3)
})
test('names an area by its prevailing place', () => {
  const p = make([[50, 14, 1], [50, 14, 1], [49, 16, 2], [48, 17, 3], [0, -40]])
  assert.deepEqual(p.near([0, 1, 2]), { name: 'Praha', others: 0 })
  assert.deepEqual(p.near([0, 1, 2, 3]), { name: 'Praha', others: 2 })
  assert.deepEqual(p.near([4]), { name: '', others: 0 })
})
test('works without photos', () => {
  const p = new Photos()
  assert.equal(p.groups(4).length, 0)
  assert.ok(p.bounds().w > 0)
})
test('heat keeps its height between levels', () => {
  const one = make([[50, 15]]), many = make(cloud(900, 50, 15, .001)), size = 2 ** 5 * 256 / 6
  const v = { size, left: lonToX(15) * size - 50, top: latToY(50) * size - 40 }
  const peak = (p, level) => { const { a, W, r } = heat(p.cells(level), v, 100, 80, 4, new Float32Array(0)); let m = 0; for (let j = 0; j < 80; j++) for (let i = 0; i < 100; i++) m = Math.max(m, a[(j + r) * W + i + r]); return m }
  close(peak(one, 8), 1, .05)
  for (const level of [8, 9, 14]) close(peak(many, level) / 900, 1, .05)
})
test('base map covers the world and draws only inside the view', () => {
  const file = readFileSync(new URL('../ui/map.bin', import.meta.url)), base = readBase(file.buffer.slice(file.byteOffset, file.byteOffset + file.length))
  assert.deepEqual(Object.keys(base.layers), ['land', 'urban', 'lakes', 'rivers', 'borders'])
  assert.ok(base.countries.some(c => c[0] === 'CZ'))
  const draw = (lon, lat, z, w = 1000, h = 700) => {
    const size = 256 * 2 ** z, rings = [], out = { moveTo: (x, y) => rings.push([[x, y]]), lineTo: (x, y) => rings.at(-1).push([x, y]) }
    trace(base.layers.land, { size, left: lonToX(lon) * size - w / 2, top: latToY(lat) * size - h / 2, w, h }, out, true)
    for (const [x, y] of rings.flat()) assert.ok(x >= -21 && x <= w + 21 && y >= -21 && y <= h + 21, `${x} ${y}`)
    let winding = 0 // is the middle of the view on land?
    for (const r of rings) r.forEach(([x, y], i) => { const [a, b] = r.at(i - 1); if ((y > h / 2) !== (b > h / 2) && w / 2 < (a - x) * (h / 2 - y) / (b - y) + x) winding += y > b ? 1 : -1 })
    return winding !== 0
  }
  for (const z of [2.3, 5, 9, 14, 17]) {
    for (const [lon, lat] of [[14.42, 50.08], [2.35, 48.85], [-100, 40], [178.4, -17.8], [-179, 67]]) assert.ok(draw(lon, lat, z) || z < 3 && lat < 0, `land at ${lon} ${lat}, zoom ${z}`)
    for (const [lon, lat] of [[-40, 40], [18, 56.2], [16, 43], [180, 0], [51, 42]]) assert.ok(!draw(lon, lat, z) || lon === 51, `sea at ${lon} ${lat}, zoom ${z}`)
  }
})
