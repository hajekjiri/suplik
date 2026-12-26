// Zooming of the large photo: a magnifier with a small map of the photo, wheel, trackpad pinch, two fingers, double click and keys.
import { h, icon } from './lib.js'

const STEP = 1.6, LENS = 2, DOUBLE = 2.5, LEAST = 3
export const WHOLE = { z: 1, x: 0, y: 0 }
const clamp = (v, min, max) => Math.min(max, Math.max(min, v))

// ---------- arithmetic: points and shifts are in CSS pixels from the middle of the view ----------
/** Size of the whole photo as it fits into the view. */
export function fitted(view, pic) {
  const k = Math.min(view.w / pic.w, view.h / pic.h)
  return { w: pic.w * k, h: pic.h * k }
}
/** Up to two screen pixels per pixel of the photo; even a tiny photo can be enlarged a little. */
export const most = (view, pic, ratio) => Math.max(LEAST, 2 * pic.w / (fitted(view, pic).w * ratio))
/** Keeps the zoom in range and the photo over the view; a side shorter than the view stays in the middle. */
export function inside(s, view, pic, ratio) {
  const fit = fitted(view, pic), z = clamp(s.z, 1, most(view, pic, ratio))
  const shift = (v, side, room) => { const max = Math.max(0, (side * z - room) / 2); return max && clamp(v, -max, max) }
  return { z, x: shift(s.x, fit.w, view.w), y: shift(s.y, fit.h, view.h) }
}
/** Changes the zoom so that the place under the point stays under it. At the end of the range nothing moves. */
export function around(s, z, at, max = Infinity) {
  z = clamp(z, 1, max)
  return { z, x: at.x - (at.x - s.x) * z / s.z, y: at.y - (at.y - s.y) * z / s.z }
}

/** The visible part of the photo as fractions of its sides. */
export function seen(s, view, pic) {
  const fit = fitted(view, pic)
  const part = (shift, side, room) => { const from = clamp(.5 - (room / 2 + shift) / (side * s.z), 0, 1); return [from, clamp(.5 + (room / 2 - shift) / (side * s.z), 0, 1) - from] }
  const [left, width] = part(s.x, fit.w, view.w), [top, height] = part(s.y, fit.h, view.h)
  return { left, top, width, height }
}

/** What a key press means: 1 closer, -1 further, 0 whole photo, null nothing. Czech keyboards have + and 0 elsewhere, so the character decides. */
export function keyMeans(e, typing) {
  const mod = e.ctrlKey || e.metaKey
  if (e.altKey || typing && !mod) return null // AltGr arrives as Ctrl+Alt and types characters
  if (e.key === '+' || e.code === 'NumpadAdd') return 1
  if (e.key === '-' || e.code === 'NumpadSubtract') return -1
  if (e.key === '0' || e.code === 'Numpad0') return 0
  // With Ctrl or Cmd people do not press Shift: plus is then “=” on an English keyboard and zero is “é” on a Czech one.
  if (mod && e.code === 'Equal' && e.key === '=') return 1
  return mod && e.code === 'Digit0' ? 0 : null
}

// ---------- the photo on the stage ----------
/**
 * Zooms whichever photo lies directly on the stage, so replacing the thumbnail with the full photo changes nothing.
 * Without the controls on the stage (say for a video) it does nothing. The small window is open whenever the photo is enlarged.
 */
export function zoomable(stage) {
  let s = WHOLE, open = false, width = 0, presses = 0, pinch = 1, small = ''
  const fingers = new Map(), OFF = 'button, .msg, #loupe'
  const button = (ic, label, onclick) => h('button', { 'aria-label': label, title: label, onclick }, icon(ic))
  const lens = h('button.round', { id: 'lens', onclick: () => { if (!reset()) step(LENS) } }, icon('lens'))
  const minus = button('minus', 'Oddálit', () => step(1 / STEP)), plus = button('plus', 'Přiblížit', () => step(STEP)), shut = button('x', 'Zavřít a zobrazit celou fotku', () => reset())
  const slider = h('input', { type: 'range', min: 0, max: 1, step: .001, value: 0, 'aria-label': 'Přiblížení fotky', oninput: () => { const size = sizes(); if (size) zoomTo(most(...size) ** slider.value) } })
  const frame = h('div.frame'), image = h('img', { alt: '', onerror: () => { small = ''; draw() } }), mini = h('div.plan', { title: 'Kliknutím nebo tažením vyberte, co chcete vidět' }, image, frame), room = h('div.room', mini)
  shut.className = 'shut'
  const loupe = h('div', { id: 'loupe', role: 'group', 'aria-label': 'Přiblížení fotky', hidden: true }, room, shut, h('div.row', minus, slider, plus))
  const controls = [lens, loupe]

  const photo = () => stage.querySelector(':scope > img')
  function sizes() {
    const img = photo(), view = { w: stage.clientWidth, h: stage.clientHeight }
    return lens.isConnected && img?.naturalWidth && view.w && view.h ? [view, { w: img.naturalWidth, h: img.naturalHeight }, devicePixelRatio] : null
  }
  function point(e) {
    const r = stage.getBoundingClientRect()
    return { x: e.clientX - r.left - r.width / 2, y: e.clientY - r.top - r.height / 2 }
  }
  function set(next, glide) {
    const size = sizes()
    if (!size) return
    const before = s.z
    s = inside(next, ...size); width = fitted(...size).w
    if (s.z < 1.01 && s.z < before) s = WHOLE // not on the way in, a slow pinch starts with tiny steps
    if (s.z > 1) open = true
    draw(glide)
  }
  function draw(glide) {
    const on = s.z > 1, size = sizes(), focused = document.activeElement
    stage.classList.toggle('glide', !!glide); stage.classList.toggle('zoomed', on)
    stage.style.setProperty('--zoom', on ? `translate(${s.x}px, ${s.y}px) scale(${s.z})` : 'none')
    const label = open ? 'Zobrazit celou fotku' : 'Přiblížit'
    lens.title = label; lens.setAttribute('aria-label', label); lens.setAttribute('aria-expanded', String(open))
    if (!open && loupe.contains(focused)) lens.focus()
    loupe.hidden = !open
    if (!open || !size) return
    const max = most(...size), src = small || photo().src
    if (image.src !== src) image.src = src
    const box = fitted({ w: room.clientWidth, h: room.clientHeight }, size[1]), part = seen(s, ...size)
    image.style.width = `${box.w}px`; image.style.height = `${box.h}px`
    for (const [k, v] of Object.entries(part)) frame.style[k] = `${v * 100}%`
    slider.value = Math.log(s.z) / Math.log(max)
    slider.setAttribute('aria-valuetext', `${Math.round(s.z * 100)} %`)
    minus.disabled = !on; plus.disabled = s.z > max - .001
    // A button that has just switched off would take the keyboard focus with it.
    if (minus.disabled && focused === minus) plus.focus()
    else if (plus.disabled && focused === plus) minus.focus()
  }
  const zoomTo = (z, at = { x: 0, y: 0 }, glide) => { const size = sizes(); if (size) set(around(s, z, at, most(...size)), glide) }
  const step = by => zoomTo(s.z * by, undefined, true)
  /** Back to the whole photo without the small window; says whether there was anything to do. */
  function reset() {
    const was = open
    s = WHOLE; open = false; draw(was)
    return was
  }

  stage.addEventListener('wheel', e => {
    if (lens.isConnected || e.ctrlKey) e.preventDefault() // a pinch in WebView2 is a wheel with ctrlKey and would zoom the whole window
    if (!lens.isConnected) return
    const px = e.deltaY * (e.deltaMode ? 33 : 1)
    if (px) zoomTo(s.z * Math.exp(clamp(-px * (e.ctrlKey ? .01 : .002), -.25, .25)), loupe.contains(e.target) ? undefined : point(e), Math.abs(px) >= 40)
  }, { passive: false })
  // WKWebView reports a trackpad pinch only through these events.
  stage.addEventListener('gesturestart', e => { e.preventDefault(); pinch = s.z })
  stage.addEventListener('gesturechange', e => { e.preventDefault(); zoomTo(pinch * e.scale, point(e)) })
  stage.addEventListener('gestureend', e => e.preventDefault())

  // The small window: a click moves the view there, the frame can be dragged.
  let hold = null
  const spot = e => { const r = mini.getBoundingClientRect(); return { x: (e.clientX - r.left) / r.width, y: (e.clientY - r.top) / r.height } }
  function look(at, glide) {
    const size = sizes()
    if (!size) return
    const fit = fitted(...size)
    set({ z: s.z, x: (.5 - at.x) * fit.w * s.z, y: (.5 - at.y) * fit.h * s.z }, glide)
  }
  mini.addEventListener('pointerdown', e => {
    const size = sizes()
    if (e.button || !size) return
    const p = spot(e), f = seen(s, ...size), on = e.target === frame
    hold = on ? { x: f.left + f.width / 2 - p.x, y: f.top + f.height / 2 - p.y } : { x: 0, y: 0 }
    mini.setPointerCapture(e.pointerId)
    if (!on) look(p, true)
  })
  mini.addEventListener('pointermove', e => { if (hold) { const p = spot(e); look({ x: p.x + hold.x, y: p.y + hold.y }) } })
  mini.addEventListener('lostpointercapture', () => { hold = null })

  stage.addEventListener('dragstart', e => e.preventDefault())
  stage.addEventListener('pointerdown', e => {
    if (e.target.closest(OFF) || !lens.isConnected) { presses = 0; return }
    presses++
    if (e.button || fingers.size > 1) return
    fingers.set(e.pointerId, point(e)); stage.setPointerCapture(e.pointerId)
    stage.classList.add('held')
  })
  stage.addEventListener('pointermove', e => {
    const old = fingers.get(e.pointerId), now = point(e)
    if (!old) return
    const other = [...fingers].find(([id]) => id !== e.pointerId)?.[1]
    fingers.set(e.pointerId, now)
    if (!other) { if (s.z > 1) set({ ...s, x: s.x + now.x - old.x, y: s.y + now.y - old.y }); return }
    const gap = p => Math.max(20, Math.hypot(p.x - other.x, p.y - other.y)), mid = p => ({ x: (p.x + other.x) / 2, y: (p.y + other.y) / 2 })
    const size = sizes()
    if (!size) return
    const next = around(s, s.z * gap(now) / gap(old), mid(old), most(...size))
    set({ z: next.z, x: next.x + mid(now).x - mid(old).x, y: next.y + mid(now).y - mid(old).y })
  })
  const lift = e => { fingers.delete(e.pointerId); if (!fingers.size) stage.classList.remove('held') }
  stage.addEventListener('pointerup', lift); stage.addEventListener('pointercancel', lift); stage.addEventListener('lostpointercapture', lift)
  stage.addEventListener('dblclick', e => {
    // Both clicks must be on this photo: the first one often opened it or pressed Next.
    if (presses < 2 || e.target.closest(OFF)) return
    presses = 0
    if (!reset()) zoomTo(DOUBLE, point(e), true)
  })
  /** The photo or the window has a different size: keep showing the same place. `thumb` is a small version for the small window. */
  function update(thumb) {
    if (thumb) small = new URL(thumb, location).href
    const size = sizes()
    if (!size) return
    const k = width ? fitted(...size).w / width : 1
    set({ z: s.z, x: s.x * k, y: s.y * k })
  }
  new ResizeObserver(() => update()).observe(stage)
  /** Keys of the focused slider; its own steps would be too fine. */
  function slide(e) {
    const by = { ArrowRight: 1.25, ArrowUp: 1.25, ArrowLeft: .8, ArrowDown: .8, PageUp: 2, PageDown: .5, Home: 0, End: Infinity }[e.key]
    if (by === undefined || e.altKey || e.ctrlKey || e.metaKey) return false
    const size = sizes()
    if (size) zoomTo(clamp(s.z * by, 1, most(...size)), undefined, true)
    return true
  }

  return {
    controls, reset, update,
    /** For every new photo: it starts whole. */
    start() { s = WHOLE; open = false; width = presses = 0; small = ''; hold = null; fingers.clear(); stage.classList.remove('held'); draw() },
    /** True when the key was meant for the zoom. */
    key(e, typing) {
      if (!lens.isConnected) return false
      if (e.target === slider && slide(e)) return true
      const by = keyMeans(e, typing)
      if (by) step(STEP ** by); else if (by === 0) reset()
      return by !== null
    },
    /** True while the photo on screen is larger than whole, even halfway through the way back. */
    enlarged() { const img = photo(), t = img && getComputedStyle(img).transform; return !!t && t !== 'none' && new DOMMatrix(t).a > 1.001 },
  }
}
