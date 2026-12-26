// HEVC videos in a window that cannot play them (Windows without the paid extension): the core converts them
// as they are being watched and this feeds the pieces to the same <video>, so the controls and the sound stay as they are.
import { call, hevcNext } from './lib.js'

const AHEAD = 20, BEFORE_PLAY = 2, KEEP = 20 // seconds of video kept in memory
/**
 * How long to wait before playing, so that it does not stutter later.
 * `got` seconds are converted in `took` seconds of work, `rest` is missing to the end. Returns 'go', 'wait' or 'slow'.
 */
export function pace(got, took, rest) {
  if (rest <= 0 || got >= .4 && got > took * 1.15) return 'go'
  if (got < .4 || took < 2) return 'wait'
  // By this much the work would fall behind the picture before the end; that is the reserve to collect, and also how long it takes.
  const need = rest * Math.max(0, took / got - 1) * 1.15 + .5
  return got >= need ? 'go' : need - got > 10 ? 'slow' : 'wait'
}
/** Is the place already in memory? */
export function reach(ranges, t, end) {
  for (const [a, b] of ranges) if (t >= a - .05 && (t < b - .05 || b >= end - .1)) return true
  return false
}

/** Plays video `id` in `v` from second `from`. `wanted()` says if it should run, `fail(slow)` is called when it cannot. */
export function convert(v, id, from, wanted, fail, cloud) {
  const patience = cloud ? 120000 : 15000 // reading from the cloud waits for the download
  let over = false, run = 0, session = 0, source, buffer, url, seconds = 0, later, stalls = 0, target = null
  const ranges = () => Array.from({ length: buffer?.buffered.length ?? 0 }, (_, i) => [buffer.buffered.start(i), buffer.buffered.end(i)])
  const aheadOf = t => { const r = ranges().find(([a, b]) => t >= a - .1 && t <= b); return r ? r[1] - t : 0 }
  const sleep = ms => new Promise(r => setTimeout(r, ms))
  const change = f => new Promise((ok, no) => { buffer.addEventListener('updateend', ok, { once: true }); try { f() } catch (e) { no(e) } })
  const close = () => { if (session) call('hevc_close', { session }).catch(() => {}); session = 0 }
  const give = slow => { if (!over) { stop(); fail(slow) } }
  function stop() {
    if (over) return
    over = true; run++
    clearTimeout(later); close()
    v.removeEventListener('seeking', seek)
    if (url) URL.revokeObjectURL(url)
  }

  /** Nothing may leave the wheel spinning for ever, not even a call that never returns. */
  async function guarded(job, live, stuck) {
    const began = performance.now()
    const guard = setInterval(() => { if (live() && performance.now() - began > patience && stuck()) give(false) }, 500)
    try { return await job } finally { clearInterval(guard) }
  }
  /** One run converts from one place on; a jump elsewhere starts another. */
  async function start(at) {
    target = at
    const me = ++run, live = () => me === run && !over
    try {
      close()
      const r = await guarded(call('hevc_open', { id, from: at }), live, () => true)
      if (!live()) return void call('hevc_close', { session: r.session }).catch(() => {})
      session = r.session
      if (!source) {
        if (!window.MediaSource?.isTypeSupported(r.mime)) throw 'H.264 is missing'
        source = new MediaSource(); seconds = r.seconds; url = URL.createObjectURL(source)
        const open = new Promise(ok => source.addEventListener('sourceopen', ok, { once: true }))
        v.src = url
        await open
        if (!live()) return
        source.duration = seconds
        buffer = source.addSourceBuffer(r.mime)
        if (at > 0) v.currentTime = at
        if (wanted()) v.play().catch(() => {})
      }
      await feed(live, at)
    } catch (e) {
      if (!live()) return
      if (e === 'gone') return start(at) // closed during a long pause before anything came
      console.error(e); give(false)
    }
  }
  async function feed(live, at) {
    let held = [], got = 0, took = 0, going = false, reached = at
    for (;;) {
      // Before Play only the beginning is prepared, then a while ahead of the watched place.
      while (live() && going && aheadOf(v.currentTime) > (wanted() ? AHEAD : BEFORE_PLAY)) await sleep(200)
      if (!live()) return
      const began = performance.now()
      let piece
      try { piece = await guarded(hevcNext(session), live, () => !going || aheadOf(v.currentTime) < .2) } catch (e) {
        if (e !== 'gone' || !live()) throw e
        return start(Math.max(at, reached - .05)) // the core gave the memory back during a pause
      }
      if (!live()) return
      took += (performance.now() - began) / 1000
      const end = !piece.byteLength
      if (!end) { held.push(piece); got += length(piece) }
      if (!going) {
        const p = pace(got, took, end ? 0 : seconds - at - got)
        if (p === 'slow') return give(true)
        if (p === 'wait') continue
      }
      going = true; target = null
      for (const p of held) {
        while (buffer.updating) await sleep(5)
        if (!live()) return
        await change(() => buffer.appendBuffer(p))
        if (!live()) return
      }
      held = []; reached = Math.max(reached, at + got)
      const old = v.currentTime - KEEP
      if (buffer.buffered.length && buffer.buffered.start(0) < old - 10) { await change(() => buffer.remove(0, old)); if (!live()) return }
      if (end) { if (source.readyState === 'open') source.endOfStream(); session = 0; return }
      // It was fast enough at first, but no longer is: collect a reserve again, or admit it.
      if (wanted() && !v.paused && aheadOf(v.currentTime) < .2) {
        if (++stalls > 3) return give(true)
        got = took = 0; at = reached; going = false
      }
    }
  }
  /** Dragging the slider asks for many places a second, only the last one counts. */
  function seek() {
    if (target !== null && Math.abs(v.currentTime - target) < .05) return // the first place, set by us
    clearTimeout(later)
    if (over || !buffer || reach(ranges(), v.currentTime, seconds)) return
    run++; close(); target = null
    later = setTimeout(async () => {
      if (over) return
      const me = run
      while (buffer.updating) await sleep(5)
      if (over || me !== run) return
      try {
        if (source.readyState === 'open') buffer.abort()
        await change(() => buffer.remove(0, Infinity)) // also opens the source again after its end
      } catch (e) { console.error(e); return give(false) }
      if (!over && me === run) start(v.currentTime)
    }, 120)
  }
  v.addEventListener('seeking', seek)
  start(from)
  return { stop }
}

/** Seconds of pictures in a piece: the sum of their lengths in the first table, in 1/90000 s. The header has none. */
export function length(piece) {
  const d = new DataView(piece)
  if (piece.byteLength < 16 || d.getUint32(4) !== 0x6d6f6f66) return 0 // moof
  let at = 8 + d.getUint32(8) // after mfhd
  if (d.getUint32(at + 4) !== 0x74726166) return 0 // traf
  const id = d.getUint32(at + 8 + 12)
  if (id !== 1) return 0
  at += 8 + d.getUint32(at + 8) // after tfhd
  at += d.getUint32(at) // after tfdt
  const n = d.getUint32(at + 12)
  let sum = 0
  for (let i = 0; i < n; i++) sum += d.getUint32(at + 20 + i * 12)
  return sum / 90000
}
