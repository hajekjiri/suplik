// node --test tools/test_update.mjs
import assert from 'node:assert/strict'
import { test } from 'node:test'

const store = {}
globalThis.localStorage = store
const u = await import('../ui/update.js')
const says = body => async () => body

test('compares numbers, not text', () => {
  assert.ok(u.newer('0.10.0', '0.9.9'))
  assert.ok(u.newer('1.0.0', '0.99.99'))
  assert.ok(!u.newer('0.3.0', '0.3.0'))
  assert.ok(!u.newer('0.2.9', '0.3.0'))
  for (const bad of ['', undefined, '1', 'v1.0.0', '1.0.0-beta', '<b>9.9.9</b>']) assert.ok(!u.newer(bad, '0.1.0'))
})
test('offers a new version, snoozes it and speaks up for an even newer one', async () => {
  assert.ok(u.due())
  await u.check(says({ version: '0.4.0', notes: ['New thing', 5, 'x'.repeat(500)] }))
  assert.ok(!u.due())
  assert.deepEqual(u.known('0.3.0'), { version: '0.4.0', notes: ['New thing', 'x'.repeat(200)] })
  assert.equal(u.known('0.4.0'), null)
  u.snooze()
  assert.equal(u.known('0.3.0'), null)
  assert.equal(u.known('0.3.0', true).version, '0.4.0')
  await u.check(says({ version: '0.5.0' }))
  assert.equal(u.known('0.3.0').version, '0.5.0')
  await assert.rejects(u.check(says({ version: 'nonsense' })))
})
test('stays silent when disabled and survives a network failure', async () => {
  u.setEnabled(false)
  assert.ok(!u.due())
  assert.equal(u.known('0.3.0'), null)
  u.setEnabled(true)
  await assert.rejects(u.check(async () => { throw new Error('offline') }))
  assert.equal(u.known('0.3.0').version, '0.5.0')
  store.update = 'broken'
  assert.equal(u.known('0.3.0'), null)
})
