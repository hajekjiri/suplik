// Turning the large photo by quarters: at once on the screen, then saved, then replaced by a photo that the core has turned.
import { foto, h, icon } from './lib.js'
import { fitted } from './zoom.js'

/** The third part of a version says by how many quarters the photo is turned: “1a2b-3c-1” → 1. */
export const quarters = v => Number(v.split('-')[2] ?? 0)
/** The version after `by` more quarters. */
export function turned(v, by) {
  const [time, size] = v.split('-'), n = quarters(v) + by & 3
  return `${time}-${size}` + (n ? `-${n}` : '')
}

const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches
/** Turns a photo or a video with styles only. A quarter also changes how large it can be. */
export function pose(img, angle, glide = true) {
  const box = { w: img.clientWidth, h: img.clientHeight }, pic = { w: img.naturalWidth ?? img.videoWidth, h: img.naturalHeight ?? img.videoHeight }
  img.style.transition = !glide || still() ? 'none' : ['rotate', 'scale', 'transform'].map(p => p + ' .28s var(--ease)').join()
  img.style.rotate = `${angle * 90}deg`
  img.style.scale = angle % 2 && pic.w && box.w ? fitted(box, { w: pic.h, h: pic.w }).w / fitted(box, pic).h : 1
}
// Without the limit a hidden window, where animations stand still, would wait forever.
const rest = img => Promise.race([Promise.allSettled(img.getAnimations().map(a => a.finished)), new Promise(r => setTimeout(r, 400))])

/**
 * `save(id)` stores one quarter clockwise and `now(id)` says the stored version. `begin()` comes before a turn, `version(id, v)` after it,
 * `loaded(id, v, ok, shown)` after the full photo has replaced what was on the stage; without `ok` it could not, and `shown` says whether a thumbnail is there at least.
 */
export function turnable({ save, now, begin, version, loaded, failed }) {
  // `v` is the version that should be seen, `angle` the quarters that styles add to the pixels of `img`, `n` counts turns.
  let s = null, saving = 0, last = Promise.resolve()
  const button = h('button.round', { id: 'turn', 'aria-label': 'Otočit', title: 'Otočit', disabled: true, onclick: () => turn() }, icon('turn'))

  function turn() {
    if (!s || button.disabled || !button.isConnected) return // videos go without the button
    spin(1); store(s.id)
  }
  async function spin(by) {
    const my = s, n = ++my.n
    my.v = turned(my.v, by); my.angle += by
    begin(); pose(my.img, my.angle); version(my.id, my.v)
    await rest(my.img)
    if (s === my && my.n === n) load()
  }
  async function load() {
    const my = s, { n, v } = my, img = h('img', { alt: my.name, src: foto('full', my.id, v) })
    const ok = await img.decode().then(() => true, () => false)
    if (s !== my || my.n !== n) return // another photo or another turn has its own load
    if (ok) { my.img.replaceWith(img); my.img = img; my.angle = 0 }
    else await my.img.decode().catch(() => {}) // the thumbnail may still be on its way
    if (s !== my || my.n !== n) return
    button.disabled = !my.img.naturalWidth
    loaded(my.id, v, ok, !button.disabled)
  }
  async function store(id) {
    const saved = save(id)
    saving++; last = Promise.allSettled([last, saved])
    try { await saved } catch (e) { failed(e) }
    saving--
    await sync()
  }
  /** Makes the stage agree with what is stored, after an undo or when saving failed. */
  async function sync() {
    const my = s, n = my?.n
    if (!my || saving) return
    const v = await now(my.id).catch(() => null)
    if (!v || saving || s !== my || my.n !== n) return
    const by = quarters(v) - quarters(my.v) & 3
    if (by) spin(by === 3 ? -1 : by)
  }
  return {
    button, turn, load, sync,
    saved: () => last,
    /** Leaves the previous photo. */
    stop() { s = null; button.disabled = true },
    /** `img` is what is on the stage now: a thumbnail in version `v`, or nothing yet. */
    start(id, name, v, img, ready) { s = { id, name, v, img, angle: 0, n: 0 }; button.disabled = !ready },
  }
}
