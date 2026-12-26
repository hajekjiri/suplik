import test from 'node:test'
import assert from 'node:assert/strict'

globalThis.window = {}
const { length, pace, reach } = await import('../ui/hevc.js')

test('a fast computer starts right away', () => {
  assert.equal(pace(.25, .1, 60), 'wait') // a quarter of a second is too little
  assert.equal(pace(.75, .3, 3600), 'go')
})
test('a slightly slower one collects a reserve only for short videos', () => {
  assert.equal(pace(1.4, 2, 5), 'wait')
  assert.equal(pace(3.5, 5, 3), 'go')
  assert.equal(pace(1.4, 2, 600), 'slow')
})
test('the reserve is enough', () => {
  for (const speed of [.5, .7, .9, 1, 1.1]) for (const all of [3, 10, 25, 60]) {
    let got = 0, took = 0, p
    do { took += .5 / speed; got += .5; p = pace(got, took, all - got) } while (p === 'wait')
    if (p === 'go') assert.ok((all - got) / speed <= all + .01, `${speed}x, ${all} s`)
    assert.ok(took < 25)
  }
})
test('the end of the video', () => {
  assert.equal(pace(0, 9, 0), 'go')
  assert.ok(reach([[0, 5], [8, 10]], 9.98, 10))
  assert.ok(!reach([[0, 5]], 4.99, 10))
  assert.ok(!reach([[0, 5]], 7, 10))
})
test('length of a piece', () => {
  const words = [80, 0x6d6f6f66, 16, 0x6d666864, 0, 1, 80, 0x74726166, 16, 0x74666864, 0x20000, 1, 20, 0x74666474, 0x1000000, 0, 0, 44, 0x7472756e, 0x701, 2, 0, 3000, 5, 0, 6000, 5, 0]
  assert.equal(length(new Uint32Array(words.map(w => new DataView(new Uint8Array(new Uint32Array([w]).buffer).buffer).getUint32(0))).buffer), .1)
  assert.equal(length(new ArrayBuffer(8)), 0)
})
