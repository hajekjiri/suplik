// Kontrola nových verzí. Stáhne jeden veřejný soubor a porovná čísla; nic o člověku ani o fotkách neposílá.
const URL_VERSIONS = 'https://suplik.jirihajek.eu/verze.json'
const DAY = 24 * 3600 * 1000, WEEK = 7 * DAY

const parts = v => /^(\d{1,4})\.(\d{1,4})\.(\d{1,4})$/.exec(v)?.slice(1).map(Number)
/** Je verze `a` novější než `b`? Nesmyslný zápis novější není nikdy. */
export function newer(a, b) {
  const x = parts(a), y = parts(b)
  if (!x || !y) return false
  const i = x.findIndex((n, k) => n !== y[k])
  return i >= 0 && x[i] > y[i]
}
/** Vezme ze souboru jen to, co se ukazuje, a jen v očekávané podobě. */
export function read(json, os) {
  const e = json?.[os]
  if (!e || !parts(e.version)) throw new Error('Soubor s verzemi nemá očekávanou podobu.')
  return { version: e.version, notes: (Array.isArray(e.notes) ? e.notes : []).filter(n => typeof n === 'string').slice(0, 8).map(n => n.slice(0, 200)) }
}

const load = () => { try { return JSON.parse(localStorage.update ?? '{}') } catch { return {} } }
const save = change => { localStorage.update = JSON.stringify({ ...load(), ...change }) }

export const enabled = () => !load().off
export const setEnabled = on => save({ off: !on })
export const snooze = () => save({ quiet: Date.now() + WEEK, quietFor: load().version })
/** Novější verze, o které už víme. Odložená se týden neukazuje, ještě novější ale ano. */
export function known(current, ignoreSnooze = false) {
  const u = load()
  if (!newer(u.version, current)) return null
  if (!ignoreSnooze && (u.off || (u.quietFor === u.version && u.quiet > Date.now()))) return null
  return { version: u.version, notes: u.notes ?? [] }
}
export const due = () => enabled() && !(Math.abs(Date.now() - (load().checked ?? 0)) < DAY)
export async function check(os) {
  const r = await fetch(URL_VERSIONS, { cache: 'no-store', credentials: 'omit', referrerPolicy: 'no-referrer', signal: AbortSignal.timeout(10000) })
  if (!r.ok) throw new Error(`Server odpověděl ${r.status}.`)
  save({ ...read(await r.json(), os), checked: Date.now() })
}
