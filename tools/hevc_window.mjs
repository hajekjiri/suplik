// Plays HEVC videos in the real window and checks the picture, the sound, jumps and damaged files.
// node tools/hevc_window.mjs FOLDER PROGRAM [ARGS…]   starts PROGRAM with remote debugging on port 9333.
// FOLDER needs hevc.mov (src-tauri/tests/data) and damaged.mov; other videos in it are played too, they need sound. Use a throwaway SUPLIK_DATA!
import { spawn } from 'node:child_process'
import { readdirSync } from 'node:fs'
import { resolve } from 'node:path'

const [folder, program, ...args] = process.argv.slice(2), port = 9333
if (!process.env.SUPLIK_DATA) throw new Error('Set SUPLIK_DATA to an empty folder.')
const started = spawn(program, args, { stdio: 'inherit', env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` } })
const sleep = ms => new Promise(r => setTimeout(r, ms))
async function until(what, f, seconds) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(200)) { const v = await Promise.resolve().then(f).catch(() => null); if (v) return v }
  throw new Error('Timed out: ' + what)
}

let failed = 0
try {
  const page = await until('the window', async () => (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p => p.type === 'page' && /^http/.test(p.url)), 60)
  const ws = new WebSocket(page.webSocketDebuggerUrl)
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no })
  const waiting = new Map()
  let last = 0
  ws.onmessage = m => {
    const d = JSON.parse(m.data)
    if (d.method === 'Runtime.consoleAPICalled' && d.params.type === 'error') console.log('  console:', ...d.params.args.map(a => a.value ?? a.description))
    waiting.get(d.id)?.(d); waiting.delete(d.id)
  }
  const send = (method, params) => new Promise(ok => { waiting.set(++last, ok); ws.send(JSON.stringify({ id: last, method, params })) })
  /** Runs a function in the page; it gets the arguments as JSON. */
  const run = async (f, ...a) => {
    const { result: r, error } = await send('Runtime.evaluate', { expression: `(${f})(${a.map(x => JSON.stringify(x)).join()})`, awaitPromise: true, returnByValue: true, userGesture: true })
    if (error || r.exceptionDetails) throw new Error(error?.message ?? r.exceptionDetails.exception?.description ?? r.exceptionDetails.exception?.value ?? r.exceptionDetails.text)
    return r.result.value
  }
  await send('Runtime.enable')
  await until('the page', () => run(() => document.readyState === 'complete' && /^http/.test(location.href)), 30)
  console.log('browser:', await run(() => navigator.userAgent))
  console.log('HEVC without us:', await run(async () => JSON.stringify({
    tag: document.createElement('video').canPlayType('video/mp4; codecs="hvc1.2.4.L93.B0"'), mse: MediaSource.isTypeSupported('video/mp4; codecs="hvc1.2.4.L93.B0"'),
    webcodecs: (await window.VideoDecoder?.isConfigSupported({ codec: 'hvc1.2.4.L93.B0' }))?.supported ?? null })))
  await run(async path => {
    const lib = await import(new URL('/lib.js', location)), { player } = await import(new URL('/video.js', location))
    await lib.call('onboarded'); await lib.call('add_folder', { path })
    window.hevcTest = { ...lib, player }
  }, resolve(folder))
  const videos = await until('videos in the library', async () => {
    const found = await run(async () => { const ids = (await hevcTest.call('list', { filter: {} })).flat(9).filter(Number.isInteger); const d = await hevcTest.call('details', { ids: [...new Set(ids)] }); return d.filter(d => d.video).map(d => ({ id: d.id, name: d.name, ms: d.video.ms })) })
    return found.length === readdirSync(folder).length && found
  }, 60)

  for (const v of videos.sort((a, b) => a.name.localeCompare(b.name))) {
    try { console.log(v.name + ':', await run(play, v)) } catch (e) { failed++; console.log(`FAILED ${v.name}: ${e.message}`) }
  }
  const still = await run(async id => { const i = new Image(); i.src = hevcTest.foto('thumb', id, 'x'); await i.decode(); return [i.naturalWidth, i.naturalHeight] }, videos.find(v => v.name === 'hevc.mov').id).catch(() => null)
  console.log('still:', still)
  if (still?.[1] <= still?.[0]) { failed++; console.log('FAILED: the still is not upright') }
} catch (e) { failed++; console.error('FAILED:', e.message) } finally { started.kill() }
console.log(failed ? 'FAILED' : 'OK')
process.exit(failed ? 1 : 0)

/** In the page: one video through the real player. */
async function play({ id, name, ms }) {
  const stage = document.createElement('div')
  stage.style.cssText = 'position:fixed;inset:0;z-index:9999;background:#000'
  document.body.append(stage)
  const p = hevcTest.player(stage, id, { ms, name, auto: true }), v = p.video, sleep = ms => new Promise(r => setTimeout(r, ms))
  const until = async (what, f, s) => { for (const end = performance.now() + s * 1000; performance.now() < end; await sleep(20)) { if (stage.querySelector('.outside') && what !== 'button') throw Error('gave up: ' + stage.querySelector('.outside').textContent + ' while waiting: ' + what); if (f()) return } throw Error(`timed out: ${what} (at ${v.currentTime}, ready ${v.readyState})`) }
  let stops = 0
  const slow = () => name.startsWith('4k') && /náročné/.test(stage.querySelector('.outside')?.textContent)
  v.addEventListener('waiting', () => stops++)
  const out = {}
  try {
    if (name.startsWith('damaged')) { await until('button', () => stage.querySelector('.outside') || v.currentTime > 1, 30); return stage.querySelector('.outside') ? 'offers another player' : 'plays what is left' }
    let t = performance.now()
    await until('start', () => v.currentTime > .05, 40)
    out.start = Math.round(performance.now() - t) + ' ms'
    out.converted = v.src.startsWith('blob:'); out.size = `${v.videoWidth}x${v.videoHeight}`
    stops = 0
    const before = [performance.now(), v.currentTime]
    await until('playing', () => v.currentTime > Math.min(5, v.duration * .5), 30)
    out.speed = +((v.currentTime - before[1]) / (performance.now() - before[0]) * 1000).toFixed(2)
    out.stops = stops
    if (name === 'hevc.mov') {
      const c = document.createElement('canvas'); c.width = 352; c.height = 640
      const g = c.getContext('2d', { colorSpace: 'srgb' }); g.drawImage(v, 0, 0, 352, 640)
      const want = [[80, 100, 40, 160, 60], [270, 100, 190, 190, 190], [80, 500, 200, 40, 40], [270, 500, 50, 70, 200]]
      const got = want.map(([x, y]) => [...g.getImageData(x, y, 1, 1).data.slice(0, 3)])
      out.colours = JSON.stringify(got)
      if (want.some((w, i) => got[i].some((c, k) => Math.abs(c - w[k + 2]) > 25))) throw Error('wrong colours ' + out.colours)
    }
    if (!v.webkitAudioDecodedByteCount) throw Error('no sound')
    for (const to of [.8, .3]) {
      const at = v.duration * to
      t = performance.now(); v.currentTime = at
      await until('jump', () => !v.seeking && v.currentTime > at + .05 && v.currentTime < at + 3, 30)
      ;(out.jumps ??= []).push(Math.round(performance.now() - t) + ' ms')
    }
    v.currentTime = Math.max(0, v.duration - 1)
    await until('the end', () => v.ended, 30)
    v.currentTime = .5; await sleep(400); v.currentTime = v.duration // the slider pulled all the way
    await until('the end again', () => v.ended, 30)
    const q = v.getVideoPlaybackQuality(); out.dropped = `${q.droppedVideoFrames}/${q.totalVideoFrames}`
    if (Math.abs(v.duration - ms / 1000) > .5) throw Error('wrong length ' + v.duration)
    if (stops > 3) throw Error('it stutters: ' + JSON.stringify(out))
    return JSON.stringify(out)
  } catch (e) {
    // Allowed only for 4K: a slow computer says so and offers another player.
    if (slow()) return 'too much for this computer, offers another player'
    throw e
  } finally { p.stop(); stage.remove() }
}
