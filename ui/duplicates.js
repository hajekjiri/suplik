// Duplicate photos: a page of its own where copies are looked through and cleaned up, and a note next to a large photo.
import { $, call, closeDialog, foto, h, icon, num, openDialog, plural, toast } from './lib.js'
import { mediaN, someOf } from './video.js'

const PAGE = 30
const copiesN = n => plural(n, 'kopie', 'kopie', 'kopií')
const bytes = n => n < 1e6 ? `${num(Math.max(1, Math.round(n / 1e3)))} kB` : n < 1e9 ? `${num(Math.round(n / 1e6))} MB` : `${(n / 1e9).toLocaleString('cs', { maximumFractionDigits: 1 })} GB`
const guard = f => async (...a) => { try { return await f(...a) } catch (e) { console.error(e); toast('Tohle se nepovedlo. Zkuste to prosím znovu.') } }
const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches
const wait = ms => new Promise(r => setTimeout(r, ms))

let groups = [], turn = 0, on = false, onChange = () => {}
let choice = new Map() // group key → ids to delete, only where the person changed the suggestion
let cards = new Map(), shown = PAGE, focus = null, cleaning = false
const open = new Set() // which of the folded sections are open
const drops = g => choice.get(g.key) ?? new Set(g.copies.filter(c => c.drop).map(c => c.id))

/** Shows or hides the page and loads the groups again when they have changed. */
export async function showDuplicates(visible, counts, changed) {
  onChange = changed
  if (visible !== on) { on = visible; $('duplicates').hidden = !on; $('wall').hidden = on; if (!on) { focus = null; $('duplicates').replaceChildren(); cards = new Map(); turn = 0 } else { shown = PAGE; $('duplicates').scrollTop = 0 } }
  if (!on || cleaning || turn === counts.turn) return
  groups = await call('copies'); turn = counts.turn
  // A choice holds only while the group has the same copies.
  const ids = new Map(groups.map(g => [g.key, new Set(g.copies.map(c => c.id))]))
  for (const [k, d] of choice) if (![...d].every(id => ids.get(k)?.has(id)) || !ids.get(k) || d.size >= ids.get(k).size) choice.delete(k)
}
export function focusDuplicate(key) { focus = key }

const kinds = list => { const v = list.filter(g => g.video).length; return [list.length - v, v] }
function plan(list) {
  const out = list.map(g => { const d = drops(g); return { g, keep: g.copies.filter(c => !d.has(c.id)).map(c => c.id), drop: g.copies.filter(c => d.has(c.id)).map(c => c.id) } }).filter(p => p.drop.length)
  const cloud = out.flatMap(p => p.g.copies.filter(c => c.cloud && p.drop.includes(c.id)).map(c => c.cloud))
  return { cloud, groups: out.map(({ keep, drop }) => ({ keep, drop })), photos: out.length, n: out.reduce((s, p) => s + p.drop.length, 0), size: out.reduce((s, p) => s + p.drop.length * p.g.size, 0), first: out.slice(0, 5).map(p => p.g), live: out.some(p => p.g.copies.some(c => p.drop.includes(c.id) && c.live)), tagged: out.some(p => p.g.copies.some(c => p.drop.includes(c.id) && c.tags.length)) }
}
/** What the big button cleans: everything suggested plus whatever the person marked elsewhere. */
const wanted = () => groups.filter(g => g.kind !== 'left' || choice.has(g.key))

export function drawDuplicates(busy) {
  const p = plan(wanted())
  $('heading').replaceChildren(h('h2', 'Duplicitní fotky'),
    h('span.count', p.n ? `${copiesN(p.n)} navíc, ${bytes(p.size)}` : busy ? 'Ještě hledám…' : ''),
    ...(p.n ? [h('button.primary', { onclick: () => ask(p) }, icon('broom'), `Pročistit vše (${num(p.n)})`)] : []))
  const of = kind => groups.filter(g => g.kind === kind && g.key !== focus)
  const [clean, backup, left] = [of('clean'), of('backup'), of('left')], first = groups.find(g => g.key === focus)
  const old = cards; cards = new Map()
  const card = g => {
    // A card that has not changed stays in place, so nothing flickers under the mouse.
    const look = JSON.stringify([g, [...drops(g)]]), was = old.get(g.key)
    const e = was?.look === look ? was : Object.assign(makeCard(g), { look })
    cards.set(g.key, e)
    return e
  }
  let room = shown
  const some = list => { const part = list.slice(0, Math.max(0, room)); room -= part.length; return part.map(card) }
  const folded = (kind, list, title, text, ...extra) => list.length ? [h('section.fold', h('button.foldhead', { 'aria-expanded': String(open.has(kind)), onclick: () => { open.has(kind) ? open.delete(kind) : open.add(kind); drawDuplicates(busy) } }, icon(kind === 'backup' ? 'shield' : 'check'), h('span', h('b', title), h('small', text)), icon(open.has(kind) ? 'up' : 'down')),
    open.has(kind) ? [...extra, ...some(list)] : [])] : []
  const kids = []
  if (first) kids.push(card(first), groups.length > 1 ? h('h3.rest', 'Další duplicitní fotky') : null)
  if (clean.length || first?.kind === 'clean') { if (!first) kids.push(h('p.lead', (clean.some(g => g.video) ? 'Tyhle fotky a videa máte v počítači víckrát a jsou úplně stejné. ' : 'Tyhle fotky máte v počítači víckrát a jsou úplně stejné. ') + 'Pokaždé jsem vybral, která kopie zůstane. Můžete to změnit, nebo rovnou pročistit všechno.')); kids.push(...some(clean)) }
  else if (!first) kids.push(h('div.done', h('img', { src: 'logo.svg', alt: '' }), h('h3', busy ? 'Hledám duplicitní fotky…' : 'Máte uklizeno'), h('p', busy ? 'Porovnávám soubory mezi sebou. Můžete zatím dělat cokoli jiného.' : 'Nic tu není zbytečně dvakrát. Kdyby se něco objevilo, dám vědět vlevo.')))
  kids.push(...folded('backup', backup, `${mediaN(...kinds(backup))} i na jiném disku nebo v cloudu`, 'To bývá záloha, proto je nechávám být.'),
    ...folded('left', left, `${someOf(...kinds(left))} necháváte víckrát`, 'Rozhodli jste se nechat si všechny kopie.', h('button.second', { onclick: guard(async () => { await call('leave_copies', { ids: [], n: 0 }); await onChange() }) }, 'Znovu nabízet všechny')))
  if (room < 0 || room === 0 && [clean, open.has('backup') ? backup : [], open.has('left') ? left : []].reduce((s, l) => s + l.length, 0) > shown) {
    const end = h('div.sentinel')
    new IntersectionObserver((e, o) => { if (e.some(x => x.isIntersecting)) { o.disconnect(); if (end.isConnected) { shown += PAGE; drawDuplicates(busy) } } }, { root: $('duplicates'), rootMargin: '800px' }).observe(end)
    kids.push(end)
  }
  const top = $('duplicates').scrollTop
  $('duplicates').replaceChildren(...kids.filter(Boolean))
  $('duplicates').scrollTop = top
  redraw = () => drawDuplicates(busy)
}
let redraw = () => {}

function makeCard(g) {
  const d = drops(g), n = g.copies.length
  const set = (c, away) => {
    const next = new Set(drops(g))
    away ? next.add(c.id) : next.delete(c.id)
    // One always stays: when the last one is to go, the best of the others takes its place.
    if (next.size === n) next.delete(g.copies.find(x => x !== c).id)
    choice.set(g.key, next)
    const id = document.activeElement?.dataset?.act
    redraw()
    if (id) document.querySelector(`[data-act="${id}"]`)?.focus({ preventScroll: true })
  }
  const pick = (c, away) => h('button' + (away ? '.go' : '.stay') + (d.has(c.id) === away ? '.on' : ''), { 'data-act': `${c.id}-${away}`, 'aria-pressed': String(d.has(c.id) === away), onclick: () => { if (drops(g).has(c.id) !== away) set(c, away) } }, icon(away ? 'trash' : 'check'), away ? 'Do Koše' : 'Nechat')
  const best = g.copies.find(c => !d.has(c.id)) ?? g.copies[0]
  const img = h('img', { alt: best.name, loading: 'lazy', src: foto('thumb', best.id, best.v) })
  img.onerror = () => img.replaceWith(h('div.noimg', icon(g.video ? 'film' : 'photos')))
  return h('article.dup' + (g.key === focus ? '.focus' : ''), { 'aria-label': best.name },
    h('div.shot', img, g.video && h('div.len', icon('play'), 'video'), h('b', `${num(n)}×`)),
    h('div.copies', g.copies.map(c => h('div.copy' + (d.has(c.id) ? '.drop' : ''),
      h('div.where', { title: c.path }, h('b', c.place), h('small', c.name), c.away && h('small.away', icon(c.cloud ? 'cloud' : 'shield'), c.cloud ? 'V cloudu, nejspíš záloha' : 'Jiný disk, nejspíš záloha'),
        c.tags.length > 0 && h('div.tags', c.tags.slice(0, 3).map(t => h('span.mini', t)), c.tags.length > 3 && h('span.mini', `+${c.tags.length - 3}`))),
      h('button.plain.show', { title: 'Ukázat ve složce', 'aria-label': `Ukázat ve složce ${c.place}`, onclick: guard(() => call('reveal', { id: c.id })) }, icon('folder')),
      h('div.pick', { role: 'group', 'aria-label': `${c.place}, ${c.name}` }, pick(c, false), pick(c, true)))),
      h('div.acts', h('small', d.size ? `Uvolní se ${bytes(d.size * g.size)}` : 'Nic se nesmaže'),
        g.kind !== 'left' && h('button.plain', { onclick: guard(() => leave(g)) }, n === 2 ? 'Nechat obě, už nenabízet' : 'Nechat všechny, už nenabízet'),
        d.size > 0 && h('button.plain', { onclick: () => ask(plan([g])) }, 'Pročistit jen tuhle'))))
}
async function leave(g) {
  const ids = g.copies.map(c => c.id)
  choice.delete(g.key)
  await vanish([g.key])
  await call('leave_copies', { ids, n: 1 })
  if (focus === g.key) focus = null
  toast('Dobře, všechny kopie zůstanou.', guard(async () => { await call('leave_copies', { ids, n: 0 }); await onChange() }))
  await onChange()
}
async function vanish(keys) {
  const list = keys.map(k => cards.get(k)).filter(e => e?.isConnected).slice(0, 12)
  if (!list.length || still() || document.hidden) return
  list.forEach((e, i) => { e.style.height = e.offsetHeight + 'px'; e.style.transitionDelay = i * 40 + 'ms'; void e.offsetHeight; e.classList.add('away'); e.style.height = '0px' })
  await wait(380 + list.length * 40)
}

// ---------- cleaning ----------
function ask(p) {
  const one = p.n === 1
  openDialog(h('h2', `Dát do Koše ${one ? 'jednu kopii' : copiesN(p.n)}?`),
    h('div.preview', p.first.map(g => { const img = h('img', { alt: '', src: foto('thumb', g.copies[0].id, g.copies[0].v) }); img.onerror = () => img.replaceWith(h('div.noimg', icon(g.video ? 'film' : 'photos'))); return img }), p.photos > 5 && h('b', `+${num(p.photos - 5)}`)),
    h('p', 'O nic nepřijdete, zmizí jen to, co je navíc.', p.tagged && ' Štítky ze smazaných kopií převezme ta, která zůstane.'),
    p.cloud.length > 0 && h('p.warn', icon('cloud'), h('span', h('b', p.cloud.length === p.n ? (one ? 'Kopie je v cloudu' : 'Kopie jsou v cloudu') : `V cloudu: ${copiesN(p.cloud.length)}`), ` (${[...new Set(p.cloud)].join(', ')}). Zmizí i odtamtud a z vašich ostatních zařízení.`)),
    p.live && h('p.note', icon('live'), h('span', 'U živých fotek půjde do Koše i kopie krátkého videa, které k nim patří.')),
    h('p', `${one ? 'Kopie zabírá' : 'Kopie zabírají'} ${bytes(p.size)}. Místo se uvolní, až vysypete Koš. Do té doby ${one ? 'ji' : 'je'} z něj můžete vrátit.`),
    h('div.foot', h('button.second', { onclick: closeDialog, autofocus: true }, 'Zpět'), h('button.primary', { onclick: guard(() => clean(p.groups)) }, icon('broom'), one ? 'Dát do Koše' : 'Pročistit')))
}
async function clean(plans, forever = false) {
  if (cleaning) return
  cleaning = true
  let result
  const bar = h('progress', { max: 100, value: 0, 'aria-label': 'Průběh čištění' }), text = h('p', 'Před smazáním každou kopii ještě jednou porovnám s tou, která zůstane.')
  const stop = h('button.second', { onclick: () => { stop.disabled = true; stop.textContent = 'Zastavuji…'; call('clean_stop') } }, 'Zastavit')
  const d = openDialog(h('h2', 'Pročišťuji…'), bar, text, h('div.foot', stop))
  // Neither Esc nor a click next to the dialog may hide the only way to stop it.
  const hold = e => { if (e.type === 'cancel') e.preventDefault(); else if (e.target === d) e.stopImmediatePropagation() }
  d.addEventListener('cancel', hold); d.addEventListener('click', hold, true)
  const timer = setInterval(async () => { const { done, all } = await call('clean_progress').catch(() => ({})); if (all) { bar.value = done / all * 100; if (done) text.textContent = `${num(done)} z ${num(all)}` } }, 300)
  try { result = await call('clean_copies', { groups: plans, n: forever ? 1 : 0 }) }
  finally { clearInterval(timer); d.removeEventListener('cancel', hold); d.removeEventListener('click', hold, true); cleaning = false; closeDialog(); if (!result) await onChange() }
  const gone = new Set(result.removed)
  const keys = groups.filter(g => { const left = g.copies.filter(c => !gone.has(c.id)).length; return left < 2 && left < g.copies.length }).map(g => g.key)
  for (const g of groups) if (g.copies.some(c => gone.has(c.id))) choice.delete(g.key)
  if (keys.includes(focus)) focus = null
  await vanish(keys)
  await onChange()
  report(result, plans, forever)
}
const WHY = {
  alone: 'Kopie, která měla zůstat, na svém místě není.', changed: 'Soubory už nejsou stejné, některý se mezitím změnil.', same: 'Je to jeden soubor, ke kterému jen vedou dvě cesty.',
  cloud: 'Kopie je jen v cloudu.', unreadable: 'Kopii se nepodařilo přečíst.', stopped: 'Čištění jste zastavili.'
}
function report(r, plans, forever) {
  const n = r.removed.length, ok = h('div.foot', h('button.primary', { onclick: closeDialog }, 'Rozumím'))
  const done = n ? `${copiesN(n)} ${forever ? (n > 1 && n < 5 ? 'jsou smazané' : 'je smazáno') : 'v Koši'}, ${bytes(r.bytes)}.` : ''
  if (r.lost.length) return void openDialog(h('h2', 'Pozor, zkontrolujte Koš'), h('p', 'Spolu s kopií zmizela i ta, která měla zůstat. Nejspíš jde o jeden disk připojený dvakrát. Dál už jsem nic nemazal. Podívejte se prosím do Koše a vraťte z něj:'), h('ul', r.lost.map(p => h('li', p))), ok)
  if (r.left.length) {
    const left = new Set(r.left), again = plans.map(p => ({ keep: p.keep, drop: p.drop.filter(id => left.has(id)) })).filter(p => p.drop.length), m = left.size
    if (forever) return void openDialog(h('h2', 'Smazat se nepovedlo'), h('p', `Na disku zůstává ${copiesN(m)}. Možná je používá jiný program, nebo je disk jen pro čtení.`), ok)
    return void openDialog(h('h2', 'Do Koše to nejde'), done && h('p', done), h('p', `Zbývá ${copiesN(m)}, nejspíš na disku, který Koš nemá, třeba na flešce. Smazat jde jen natrvalo a vrátit to nepůjde. Jedna kopie zůstane pokaždé i tak.`),
      h('div.foot', h('button.second', { onclick: closeDialog, autofocus: true }, 'Nechat'), h('button.primary.red', { onclick: guard(() => clean(again, true)) }, 'Smazat natrvalo')))
  }
  const why = Object.entries(Object.groupBy?.(r.skipped, s => s[1]) ?? r.skipped.reduce((o, s) => ((o[s[1]] ??= []).push(s), o), {}))
  if (why.length && !(why.length === 1 && why[0][0] === 'stopped')) return void openDialog(h('h2', n ? 'Skoro hotovo' : 'Nic jsem nesmazal'), done && h('p', done), h('p', `Pro jistotu jsem nechal být ${copiesN(r.skipped.length)}:`), h('ul', why.map(([k, l]) => h('li', `${WHY[k]} (${num(l.length)})`))), ok)
  toast(done || 'Zastaveno, nic se nesmazalo.')
}

// ---------- next to a large photo ----------
/** Tells that the open photo has identical copies and where they are. */
export async function copiesNote(id, go) {
  const g = await call('copies_of', { id })
  if (!g) return null
  const others = g.copies.filter(c => c.id !== id), n = others.length
  return h('div.twin', h('b', icon('copies'), `${g.video ? 'Tohle video' : 'Tuhle fotku'} máte ještě ${n === 1 ? 'jednou' : `${num(n)}×`}`),
    others.slice(0, 3).map(c => h('span', { title: c.path }, c.place)), others.length > 3 && h('span', `a jinde (${num(others.length - 3)})`),
    h('button.second', { onclick: () => go(g.key) }, 'Ukázat duplicitní fotky'))
}
