// Connection to the core and small helpers.
const core = window.__TAURI__?.core
export async function call(cmd, args = {}) {
  if (core) return core.invoke('call', { cmd, args })
  const r = await fetch('/call/' + cmd, { method: 'POST', body: JSON.stringify(args) })
  if (!r.ok) throw await r.text()
  return r.json()
}
/** Bytes of one tile of the close-up map. */
export async function tile(at) {
  if (core) return core.invoke('tile', { at })
  const r = await fetch('/call/tile', { method: 'POST', body: JSON.stringify({ at }) })
  if (!r.ok) throw await r.text()
  return r.arrayBuffer()
}
/** The next piece of a converted video, empty at its end. */
export async function hevcNext(session) {
  if (core) return core.invoke('hevc_next', { session })
  const r = await fetch('/call/hevc_next', { method: 'POST', body: JSON.stringify({ session }) })
  if (!r.ok) throw await r.text()
  return r.arrayBuffer()
}
const base = !core ? '/foto' : navigator.userAgent.includes('Windows') ? 'http://foto.localhost' : 'foto://localhost'
/** The third part of the version says by how many quarters the photo is turned. */
export const foto = (kind, id, v) => `${base}/${kind}/${id}/${v.split('-')[2] ?? 0}?v=${v}`
/** On Linux the player cannot use our own protocol, so the core tells it (a promise) where the file is. */
export const video = id => core && /Linux/.test(navigator.userAgent) ? call('video_address', { id }) : `${base}/play/${id}`

const ICONS = {
  copies: '<rect x="8" y="8" width="13" height="13" rx="2"/><path d="M16 8V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h3"/>', broom: '<path d="M20 4l-8 8M9 10l5 5M9 10c-3 0-5 2-6 8l3 2 6 1c2-2 3-4 2-6M7 20l2-3"/>', down: '<path d="m5 9 7 7 7-7"/>', up: '<path d="m5 15 7-7 7 7"/>',
  search: '<circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/>', folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  help: '<circle cx="12" cy="12" r="9"/><path d="M9.5 9a2.5 2.5 0 1 1 3.5 2.4c-.7.3-1 .8-1 1.6M12 17h.01"/>', small: '<rect x="8" y="8" width="8" height="8" rx="2"/>', big: '<rect x="4" y="4" width="16" height="16" rx="3"/>',
  tag: '<path d="M3 12V4a1 1 0 0 1 1-1h8l9 9-9 9z"/><path d="M8 8h.01"/>', check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>', x: '<path d="M6 6l12 12M18 6 6 18"/>', plus: '<path d="M12 5v14M5 12h14"/>',
  turn: '<path d="M20 4v5h-5"/><path d="M19.400 9A8 8 0 1 0 20 13"/>', lens: '<circle cx="11" cy="11" r="7"/><path d="m20 20-4-4M11 8v6M8 11h6"/>', left: '<path d="m15 5-7 7 7 7"/>', right: '<path d="m9 5 7 7-7 7"/>', back: '<path d="M20 12H4M10 6l-6 6 6 6"/>', photos: '<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="9" cy="10" r="1.6"/><path d="m4 18 5-5 4 4 3-3 5 5"/>',
  calendar: '<rect x="4" y="5" width="16" height="16" rx="2"/><path d="M4 10h16M8 3v4M16 3v4"/>', pin: '<path d="M12 21s7-6.2 7-11a7 7 0 1 0-14 0c0 4.800 7 11 7 11z"/><circle cx="12" cy="10" r="2.500"/>',
  cloud: '<path d="M7 18a4.500 4.500 0 0 1-.5-9A6 6 0 0 1 18 10.500a3.800 3.800 0 0 1-.5 7.500z"/>', shield: '<path d="M12 3 5 6v5c0 5 3 8 7 10 4-2 7-5 7-10V6z"/><path d="m9 12 2 2 4-4"/>',
  film: '<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M8 5v14M16 5v14M3 9.500h5M3 14.500h5M16 9.500h5M16 14.500h5"/>', pause: '<path d="M8 5v14M16 5v14"/>', open: '<path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>',
  sound: '<path d="M4 9.500v5h3.500L12 19V5L7.500 9.500zM15.500 9a4.200 4.200 0 0 1 0 6M18 6.500a8 8 0 0 1 0 11"/>', mute: '<path d="M4 9.500v5h3.500L12 19V5L7.500 9.500zM16 9.500l5 5M21 9.500l-5 5"/>', live: '<circle cx="12" cy="12" r="3"/><circle cx="12" cy="12" r="6.500"/><path d="M12 2.500h.01M16.800 3.800h.01M20.200 7.200h.01M21.500 12h.01M20.200 16.800h.01M16.800 20.200h.01M12 21.500h.01M7.200 20.200h.01M3.800 16.800h.01M2.500 12h.01M3.800 7.200h.01M7.200 3.800h.01"/>',
  computer: '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>', hide: '<path d="M4 4l16 16M9.500 5.500A9 9 0 0 1 21 12a14 14 0 0 1-2.500 3M6 7.500A14 14 0 0 0 3 12a9.500 9.500 0 0 0 12 6"/>', map: '<path d="M9 4 3 6.500v13.500l6-2.500 6 2.500 6-2.500V4l-6 2.500zM9 4v13.500M15 6.500V20"/>', globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18"/>', minus: '<path d="M5 12h14"/>', play: '<path d="M7 4v16l13-8z"/>', gift: '<path d="M4 11h16v9H4zM3 7h18v4H3zM12 7v13M12 7c-2-5-7-4-5.500-1.500C7.500 7 12 7 12 7zM12 7c2-5 7-4 5.500-1.500C16.500 7 12 7 12 7z"/>', trash: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6"/>', empty: '<path d="M3 12h5l2 3h4l2-3h5M5 5h14l2 7v7H3v-7z"/>'
}
export function icon(name) {
  const t = document.createElement('template')
  t.innerHTML = `<svg class="i" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`
  return t.content.firstChild
}
/** h('button.primary', { onclick }, 'text', element…): text is always inserted as text, never as HTML. */
export function h(sel, props, ...kids) {
  const [tag, ...cls] = sel.split('.')
  const e = document.createElement(tag)
  if (cls.length) e.className = cls.join(' ')
  if (props instanceof Node || typeof props === 'string' || Array.isArray(props)) kids.unshift(props)
  else for (const [k, v] of Object.entries(props ?? {})) {
    if (k === 'css') for (const [n, x] of Object.entries(v)) e.style.setProperty(n, x)
    else if (k in e && !k.startsWith('data-')) e[k] = v
    else e.setAttribute(k, v)
  }
  e.append(...kids.flat().filter(k => k != null && k !== false))
  return e
}
export const $ = id => document.getElementById(id)
export const num = n => n.toLocaleString('cs')
export const plural = (n, one, few, many) => `${num(n)} ${n === 1 ? one : n >= 2 && n <= 4 ? few : many}`
export const photosN = n => plural(n, 'fotka', 'fotky', 'fotek')
export const fold = s => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().trim()
const MONTHS = ['Leden', 'Únor', 'Březen', 'Duben', 'Květen', 'Červen', 'Červenec', 'Srpen', 'Září', 'Říjen', 'Listopad', 'Prosinec']
export const monthName = ym => `${MONTHS[ym % 100 - 1]} ${Math.floor(ym / 100)}`

export function toast(text, undo) {
  const t = h('div.toast', h('span', text), undo && h('button', { onclick: () => { t.remove(); undo() } }, 'Vrátit zpět'))
  $('toasts').replaceChildren(t)
  setTimeout(() => t.remove(), undo ? 7000 : 4000)
}
export function openDialog(...kids) {
  const d = $('dialog')
  d.replaceChildren(...kids.flat().filter(Boolean))
  if (!d.open) d.showModal()
  return d
}
export const closeDialog = () => $('dialog').close()
