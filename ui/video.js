// Videos: how they are counted in words, and the player in the large view.
import { call, h, icon, num, photosN, plural, video as address } from './lib.js'
import { convert } from './hevc.js'
import { pose } from './turn.js'

// ---------- words ----------
const videos = new Set()
/** Ids of videos seen so far; an id never changes its kind while the program runs. */
export const learn = ids => { for (const id of ids) videos.add(id) }
export const isVideo = id => videos.has(id)
export const videosN = n => plural(n, 'video', 'videa', 'videí')
export const mediaN = (photos, vids) => !vids ? photosN(photos) : !photos ? videosN(vids) : `${photosN(photos)} a ${videosN(vids)}`
/** The same in the accusative: “1 fotku a 2 videa” */
export const someOf = (photos, vids) => [photos && plural(photos, 'fotku', 'fotky', 'fotek'), vids && videosN(vids)].filter(Boolean).join(' a ')
const count = ids => { const v = ids.filter(isVideo).length; return [ids.length - v, v] }
/** “3 fotky a 2 videa” */
export const idsN = ids => mediaN(...count(ids))
/** Says what `n` of these ids are; when only some of a mix were meant, it is not known which. */
export function someN(n, ids) {
  const [p, v] = count(ids)
  return n === ids.length ? mediaN(p, v) : !v ? photosN(n) : !p ? videosN(n) : plural(n, 'položka', 'položky', 'položek')
}
/** “z jedné fotky”, “z 5 fotek a 1 videa” */
export function fromN(ids) {
  const [p, v] = count(ids), some = (n, one, many) => n && (n === 1 ? one : num(n) + ' ' + many)
  return [some(p, 'jedné fotky', 'fotek'), some(v, 'jednoho videa', 'videí')].filter(Boolean).join(' a ')
}
export function length(ms) {
  const s = Math.max(1, Math.round(ms / 1000)), two = n => String(n).padStart(2, '0'), hours = Math.floor(s / 3600)
  return `${hours ? hours + ':' + two(Math.floor(s / 60) % 60) : Math.floor(s / 60)}:${two(s % 60)}`
}

// ---------- player ----------
/**
 * Plays video `id` over what is already on the stage. Own controls, so they are large, Czech and the same on every system.
 * `name` of the file, `ms` known length, `auto` start right away, `cloud` downloads first,
 * `live` the short video of a live photo: no controls, plays once and disappears, then calls `onend(failed)`,
 * `turn` quarters by which that photo is turned
 */
export function player(stage, id, { ms = 0, auto = false, live = false, turn = 0, cloud = false, name = '', onend } = {}) {
  const v = h('video', { preload: 'metadata', playsInline: true, disablePictureInPicture: true, muted: localStorage.muted === '1' })
  const big = h('button.bigplay', { 'aria-label': 'Přehrát video', onclick: () => toggle() }, icon('play'))
  const small = h('button', { onclick: () => toggle() }), sound = h('button', { onclick: () => { v.muted = !v.muted; localStorage.muted = v.muted ? '1' : '0' } })
  const seek = h('input', { type: 'range', min: 0, max: 1000, step: 1, value: 0, 'aria-label': 'Místo ve videu' }), now = h('span', '0:00'), all = h('span', ms ? length(ms) : '')
  const bar = h('div.bar', small, now, seek, all, sound)
  const box = h('div.player.paused', v, h('div.spin'), !live && big, !live && bar)
  let over = false, idle, slow, want = auto, dragging = false, own
  const show = (e, name, label) => { if (e.shows !== name) { e.shows = name; e.replaceChildren(icon(name)); e.title = label; e.setAttribute('aria-label', label) } }
  const draw = () => {
    if (over) return
    const t = v.currentTime, d = Number.isFinite(v.duration) ? v.duration : ms / 1000
    box.classList.toggle('paused', v.paused)
    show(small, v.paused ? 'play' : 'pause', v.paused ? 'Přehrát' : 'Pozastavit')
    show(sound, v.muted ? 'mute' : 'sound', v.muted ? 'Zapnout zvuk' : 'Ztlumit')
    now.textContent = t < .5 ? '0:00' : length(t * 1000)
    if (d) { all.textContent = length(d * 1000); if (!dragging) seek.value = t / d * 1000 }
    seek.style.setProperty('--done', seek.value / 10 + '%'); seek.setAttribute('aria-valuetext', now.textContent)
  }
  const wake = () => { box.classList.remove('idle'); clearTimeout(idle); idle = setTimeout(() => { if (!v.paused && !dragging && !bar.contains(document.activeElement)) box.classList.add('idle') }, 2500) }
  const toggle = () => {
    if (over) return
    if (v.paused) { want = true; busy(); v.play().catch(e => { if (e.name === 'NotAllowedError') { want = false; busy(); draw() } }) } else { want = false; v.pause() }
    wake()
  }
  const busy = () => box.classList.toggle('busy', !over && want && v.readyState < 3)
  function stop() {
    if (over) return
    over = true
    clearTimeout(idle); clearTimeout(slow); own?.stop()
    v.pause(); v.removeAttribute('src'); v.load() // lets go of the file and of the memory
    box.remove()
  }
  const outside = text => h('div.msg.outside', h('p', text), h('button.primary', { onclick: async e => {
    const b = e.currentTarget
    v.pause()
    try { await call('open_video', { id }) } catch (x) { console.error(x); b.previousSibling.textContent = 'V počítači se nenašel program, který by tohle video otevřel.' }
  } }, icon('open'), 'Otevřít v přehrávači'))
  /** The window cannot play it; the core may still know a way. */
  function fail(tooSlow) {
    if (over) return
    if (!own) {
      clearTimeout(slow)
      const from = v.currentTime || 0
      v.pause(); v.removeAttribute('src'); v.load() // it could play the sound alone
      own = convert(v, id, from, () => want, fail, cloud)
      return busy()
    }
    stop()
    if (live) return onend?.(true)
    stage.querySelector('.outside')?.remove()
    stage.classList.add('dim'); stage.append(outside(tooSlow === true ? 'Tohle video je na tenhle počítač moc náročné. Zkuste ho v přehrávači, který máte v počítači.' : 'Tenhle druh videa tu přehrát neumím. Zkuste to v přehrávači, který máte v počítači.'))
  }
  v.onerror = () => fail()
  v.onloadedmetadata = () => {
    clearTimeout(slow); stage.querySelector('.outside')?.remove(); stage.classList.remove('dim')
    if (!v.videoWidth) return fail() // sound without a picture: the system lacks the codec
    if (turn) pose(v, turn, false)
    draw()
  }
  // No still from the system: at least the first picture of the video itself.
  v.onloadeddata = () => { if (![...stage.querySelectorAll(':scope > img')].some(i => i.naturalWidth)) box.classList.add('started') }
  v.onplay = v.onpause = v.onvolumechange = v.ontimeupdate = v.ondurationchange = v.onseeked = () => { draw(); busy() }
  // Edge may play just the sound of a video it has no decoder for.
  v.addEventListener('timeupdate', () => { if (!own && !over && v.currentTime > 1.5 && !document.hidden && navigator.userAgent.includes('Windows') && v.getVideoPlaybackQuality().totalVideoFrames === 0) fail() })
  v.onwaiting = v.oncanplay = busy
  v.onplaying = () => { box.classList.add('started'); busy() }
  v.onended = () => { want = false; if (live) { stop(); onend?.() } else { box.classList.remove('idle'); draw() } }
  v.onclick = toggle
  box.onpointermove = wake
  seek.oninput = () => { dragging = true; const d = v.duration || ms / 1000; if (d) { v.currentTime = seek.value / 1000 * d; now.textContent = length(v.currentTime * 1000); box.classList.add('started') } seek.style.setProperty('--done', seek.value / 10 + '%') }
  seek.onchange = () => { dragging = false; wake() }
  // After a click the arrows belong to the photos again; only someone who tabs here moves the video with them.
  bar.onpointerup = () => setTimeout(() => { dragging = false; document.activeElement?.blur() })
  seek.onkeydown = e => {
    const by = { ArrowLeft: -5, ArrowRight: 5 }[e.key]
    if (by) { e.preventDefault(); e.stopPropagation(); v.currentTime = Math.max(0, Math.min(v.duration || 0, v.currentTime + by)); box.classList.add('started') }
  }
  stage.classList.remove('dim')
  stage.append(box)
  slow = setTimeout(() => { if (over || v.readyState > 0) return; if (live) return fail(); stage.append(outside(cloud ? 'Video se ještě stahuje z cloudu, u delšího to chvíli trvá. Můžete ho zkusit i v jiném přehrávači.' : 'Video se nedaří načíst. Zkuste ho v přehrávači, který máte v počítači.')) }, cloud ? 15000 : 4000)
  // WebKit gets stuck on MPEG streams (camcorders, DVDs), and then plays nothing else until the program restarts.
  if (/\.(m2?ts|mpe?g)$/i.test(name)) { fail(); return { stop, toggle, video: v } }
  const start = src => { if (over) return; v.src = src; draw(); if (want && v.paused) toggle() }
  const src = address(id)
  if (src.then) src.then(start, fail); else start(src)
  return { stop, toggle, video: v }
}
