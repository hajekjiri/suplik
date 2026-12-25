// node --test tools/test_update.mjs
import assert from 'node:assert/strict'
import { test } from 'node:test'

const store = {}
globalThis.localStorage = store
const u = await import('../ui/update.js')
const says = body => async () => body

test('porovnává čísla, ne text', () => {
  assert.ok(u.newer('0.10.0', '0.9.9'))
  assert.ok(u.newer('1.0.0', '0.99.99'))
  assert.ok(!u.newer('0.3.0', '0.3.0'))
  assert.ok(!u.newer('0.2.9', '0.3.0'))
  for (const bad of ['', undefined, '1', 'v1.0.0', '1.0.0-beta', '<b>9.9.9</b>']) assert.ok(!u.newer(bad, '0.1.0'))
})
test('nabídne novou verzi, odloží ji a znovu ozve ještě novější', async () => {
  assert.ok(u.due())
  await u.check(says({ version: '0.4.0', notes: ['Novinka', 5, 'x'.repeat(500)] }))
  assert.ok(!u.due())
  assert.deepEqual(u.known('0.3.0'), { version: '0.4.0', notes: ['Novinka', 'x'.repeat(200)] })
  assert.equal(u.known('0.4.0'), null)
  u.snooze()
  assert.equal(u.known('0.3.0'), null)
  assert.equal(u.known('0.3.0', true).version, '0.4.0')
  await u.check(says({ version: '0.5.0' }))
  assert.equal(u.known('0.3.0').version, '0.5.0')
  await assert.rejects(u.check(says({ version: 'nesmysl' })))
})
test('vypnutá kontrola mlčí a výpadek sítě nic nepokazí', async () => {
  u.setEnabled(false)
  assert.ok(!u.due())
  assert.equal(u.known('0.3.0'), null)
  u.setEnabled(true)
  await assert.rejects(u.check(async () => { throw new Error('bez internetu') }))
  assert.equal(u.known('0.3.0').version, '0.5.0')
  store.update = 'rozbité'
  assert.equal(u.known('0.3.0'), null)
})
