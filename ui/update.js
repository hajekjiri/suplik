// When to ask for a new version and when to show it. Download, signature check and swap are done by the core (update.rs).
const DAY = 24 * 3600 * 1000, WEEK = 7 * DAY

const parts = v => /^(\d{1,4})\.(\d{1,4})\.(\d{1,4})$/.exec(v)?.slice(1).map(Number)
/** Is version `a` newer than `b`? Malformed input never is. */
export function newer(a, b) {
  const x = parts(a), y = parts(b)
  if (!x || !y) return false
  const i = x.findIndex((n, k) => n !== y[k])
  return i >= 0 && x[i] > y[i]
}
/** Takes only what is shown, and only in the expected shape. */
export function read(e) {
  if (!parts(e?.version)) throw new Error('Unexpected shape of the version manifest.')
  return { version: e.version, notes: (Array.isArray(e.notes) ? e.notes : []).filter(n => typeof n === 'string').slice(0, 8).map(n => n.slice(0, 200)) }
}

const load = () => { try { return JSON.parse(localStorage.update ?? '{}') } catch { return {} } }
const save = change => { localStorage.update = JSON.stringify({ ...load(), ...change }) }

export const enabled = () => !load().off
export const setEnabled = on => save({ off: !on })
export const snooze = () => save({ quiet: Date.now() + WEEK, quietFor: load().version })
/** A newer version we already know of. A snoozed one stays hidden for a week, an even newer one does not. */
export function known(current, ignoreSnooze = false) {
  const u = load()
  if (!newer(u.version, current)) return null
  if (!ignoreSnooze && (u.off || (u.quietFor === u.version && u.quiet > Date.now()))) return null
  return { version: u.version, notes: u.notes ?? [] }
}
export const due = () => enabled() && !(Math.abs(Date.now() - (load().checked ?? 0)) < DAY)
export async function check(call) { save({ ...read(await call('update_check')), checked: Date.now() }) }
