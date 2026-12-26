// node --test tools/test_zoom.mjs
import assert from 'node:assert/strict'
import { test } from 'node:test'

globalThis.window = {}
const { around, fitted, inside, keyMeans, most, seen, WHOLE } = await import('../ui/zoom.js')
const view = { w: 900, h: 800 }, wide = { w: 4500, h: 3000 }, tall = { w: 3000, h: 6000 }, tiny = { w: 90, h: 60 }

test('the largest zoom follows the real pixels and the display', () => {
  assert.deepEqual(fitted(view, wide), { w: 900, h: 600 })
  assert.equal(most(view, wide, 1), 10)
  assert.equal(most(view, wide, 2), 5)
  assert.equal(most(view, tiny, 1), 3)
  assert.equal(inside({ z: 99, x: 0, y: 0 }, view, wide, 1).z, 10)
  assert.deepEqual(inside({ z: .2, x: 50, y: 50 }, view, wide, 1), WHOLE)
})
test('the place under the cursor stays there', () => {
  const s = { z: 2, x: 30, y: -40 }, at = { x: 200, y: 100 }, n = around(s, 5, at)
  assert.ok(Math.abs((at.x - n.x) / n.z - (at.x - s.x) / s.z) < 1e-9)
  assert.ok(Math.abs((at.y - n.y) / n.z - (at.y - s.y) / s.z) < 1e-9)
})
test('nothing moves past the largest zoom', () => {
  const s = { z: 10, x: 30, y: -40 }
  assert.deepEqual(around(s, 14, { x: 200, y: 100 }, 10), s)
})
test('the photo cannot be dragged away', () => {
  assert.deepEqual(inside({ z: 2, x: 9999, y: -9999 }, view, wide, 1), { z: 2, x: 450, y: -200 })
  // 400 × 800 at double size is still narrower than the view, so it stays in the middle.
  assert.deepEqual(inside({ z: 2, x: 77, y: 9999 }, view, tall, 1), { z: 2, x: 0, y: 400 })
})
test('the frame in the small window shows the visible part', () => {
  assert.deepEqual(seen(WHOLE, view, wide), { left: 0, top: 0, width: 1, height: 1 })
  assert.deepEqual(seen({ z: 2, x: 450, y: 200 }, view, wide), { left: 0, top: 0, width: .5, height: 800 / 1200 })
  assert.deepEqual(seen({ z: 2, x: 0, y: -400 }, view, tall), { left: 0, top: .5, width: 1, height: .5 })
})
test('keys on an English and a Czech keyboard', () => {
  const k = (key, code, mods = {}, typing = false) => keyMeans({ key, code, ...mods }, typing), ctrl = { ctrlKey: true }, cmd = { metaKey: true }
  for (const mods of [ctrl, cmd]) for (const typing of [false, true]) {
    assert.equal(k('=', 'Equal', mods, typing), 1) // English plus without Shift
    assert.equal(k('+', 'Equal', { ...mods, shiftKey: true }, typing), 1)
    assert.equal(k('+', 'Digit1', mods, typing), 1) // Czech plus
    assert.equal(k('=', 'Minus', mods, typing), null) // Czech equals sign has its own key
    assert.equal(k('-', 'Minus', mods, typing), -1)
    assert.equal(k('-', 'Slash', mods, typing), -1)
    assert.equal(k('0', 'Digit0', mods, typing), 0)
    assert.equal(k('é', 'Digit0', mods, typing), 0)
    assert.equal(k('+', 'NumpadAdd', mods, typing), 1)
    assert.equal(k('-', 'NumpadSubtract', mods, typing), -1)
    assert.equal(k('0', 'Numpad0', mods, typing), 0)
  }
  assert.equal(k('+', 'Digit1'), 1)
  assert.equal(k('-', 'Slash'), -1)
  assert.equal(k('0', 'Digit0', { shiftKey: true }), 0)
  for (const [key, code] of [['=', 'Equal'], ['=', 'Minus'], ['é', 'Digit0'], ['1', 'Digit1'], ['ArrowLeft', 'ArrowLeft']]) assert.equal(k(key, code), null)
  for (const [key, code] of [['+', 'Digit1'], ['-', 'Slash'], ['0', 'Digit0'], ['0', 'Numpad0'], ['+', 'NumpadAdd']]) assert.equal(k(key, code, {}, true), null)
  assert.equal(k('+', 'Digit1', { ctrlKey: true, altKey: true }), null)
})
