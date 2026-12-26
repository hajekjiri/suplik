// node --test tools/test_turn.mjs
import assert from 'node:assert/strict'
import { test } from 'node:test'

globalThis.window = {}
const { quarters, turned } = await import('../ui/turn.js')
const { foto } = await import('../ui/lib.js')

test('the version carries the turn and the address follows it', () => {
  let v = '18a-3c'
  const seen = [1, 2, 3, 4, 5].map(() => { v = turned(v, 1); return v })
  assert.deepEqual(seen, ['18a-3c-1', '18a-3c-2', '18a-3c-3', '18a-3c', '18a-3c-1'])
  assert.equal(turned('18a-3c', -1), '18a-3c-3')
  assert.deepEqual(['18a-3c', '18a-3c-2'].map(quarters), [0, 2])
  assert.equal(foto('full', 7, '18a-3c-2'), '/foto/full/7/2?v=18a-3c-2')
  assert.equal(foto('thumb', 7, '18a-3c'), '/foto/thumb/7/0?v=18a-3c')
})
