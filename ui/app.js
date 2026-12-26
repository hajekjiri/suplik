import { $, call, closeDialog, fold, foto, h, icon, monthName, num, openDialog, plural, toast } from './lib.js'
import { startGuide, startTour } from './guide.js'
import { focusMap, openMap, setMap } from './map.js'
import * as update from './update.js'
import { fromN, idsN, isVideo, learn, length, mediaN, player, someN } from './video.js'
import { copiesNote, drawDuplicates, focusDuplicate, showDuplicates } from './duplicates.js'
import { zoomable } from './zoom.js'
import { quarters, turnable } from './turn.js'

const KINDS = [['folder', 'Podle složek'], ['pin', 'Podle místa'], ['calendar', 'Podle data']]
const KIND_ICON = ['folder', 'pin', 'calendar']
const cmdKey = e => e.metaKey || e.ctrlKey
let state, items = [], rows = [], cols = 1, cell = 200, rev = 0, last = 0
// `area` are boxes on the map, `near` is their name for the heading.
const NOTHING = { tags: [], suggestion: '', untagged: false, videos: false, text: '', area: [], near: null, duplicates: false }
let filter = { ...NOTHING }, mode = 'grid'
const selected = new Set()
let anchor = -1, focusAt = -1
let details = new Map(), tiles = new Map(), waiting = new Set()
const openKinds = new Set()

document.querySelectorAll('[data-icon]').forEach(e => e.append(icon(e.dataset.icon)))
const guard = f => async (...a) => { try { return await f(...a) } catch (e) { console.error(e); toast('Tohle se nepovedlo. Zkuste to prosím znovu.') } }

// ---------- loading and refresh ----------
let running = null, again = false
function refresh() {
  if (running) { again = true; return running }
  running = (async () => {
    do {
      again = false
      const f = filter, inMap = mode === 'map'
      const [s, l, m] = await Promise.all([call('state'), f.duplicates ? [] : call('list', { filter }), inMap && call('map', { filter })])
      if (f !== filter || inMap !== (mode === 'map')) { again = true; continue }
      state = s; items = l; last = Date.now()
      learn(l.filter(r => r[2]).map(r => r[0]))
      if (filter.tags.some(t => !s.overview.tags.some(x => x.id === t))) { filter.tags = []; again = true; continue }
      const alive = new Set(l.map(r => r[0]))
      for (const id of selected) if (!alive.has(id)) selected.delete(id)
      details = new Map(); waiting = new Set()
      $('mode').hidden = f.duplicates // duplicates have no map
      await showDuplicates(f.duplicates, s.copies, refresh)
      layout(); drawSide(); drawHeading(); drawSelection()
      if (inMap) drawMap(m)
    } while (again)
  })().finally(() => { running = null })
  return running
}
async function poll() {
  try {
    const p = await call('poll')
    const g = p.progress
    $('status').classList.toggle('up', g.scanning && $('guide').hidden)
    if (g.scanning) $('status').replaceChildren(h('b', g.found ? `Nalezeno: ${mediaN(g.found - g.videos, g.videos)}` : 'Hledám fotky a videa…'), h('small', g.folder))
    if (scanning !== g.scanning) { scanning = g.scanning; if (mode === 'map') rev = 0 }
    if (p.rev !== rev && (!g.scanning || Date.now() - last > 1500)) { rev = p.rev; await refresh() }
  } catch (e) { console.error(e) }
  setTimeout(poll, 600)
}
function setFilter(f) {
  if (f.duplicates && mode === 'map') return setMode('grid', f)
  filter = { ...NOTHING, ...f }
  if (!filter.text) $('search').value = ''
  selected.clear(); anchor = focusAt = -1
  $('scroller').scrollTop = 0
  return refresh()
}

// ---------- photos or the map ----------
let scanning = false
function setMode(to, f = { ...filter, area: [], near: null }) {
  mode = to
  const map = to === 'map'
  $('wall').hidden = map; $('map').hidden = !map; document.body.classList.toggle('mapping', map)
  $('as-grid').setAttribute('aria-pressed', String(!map)); $('as-map').setAttribute('aria-pressed', String(map))
  if (map) openMap()
  return setFilter(f)
}
const toMap = guard(async () => { await setMode('map'); focusMap() })
function drawMap(m) {
  const { tags, suggestion, untagged, videos, text } = filter, narrowed = !!(tags.length || suggestion || untagged || videos || text)
  setMap(m, { total: items.length, videos: items.filter(r => r[2]).length, any: state.overview.videos > 0, key: JSON.stringify([tags, suggestion, untagged, videos, text]), narrowed, scanning }, {
    all: () => setFilter({}), grid: () => setMode('grid'),
    area: (area, near) => setMode('grid', { ...filter, area, near }),
    photo: id => openViewer(0, [id])
  })
}
const place = ({ name, others }) => {
  const what = state.overview.videos ? 'Fotky a videa' : 'Fotky'
  return !name ? `${what} z vybraného místa` : others ? `${what}: ${name} a další místa` : `${what} z okolí: ${name}`
}

// ---------- sidebar ----------
const everything = () => state.overview.videos ? 'Fotky a videa' : 'Všechny fotky'
function drawer(cls, ic, name, n, on, click) {
  return h('button.drawer' + cls + (on ? '.on' : ''), { onclick: click, title: name, 'aria-pressed': String(on) }, icon(ic), h('span', name), h('span.n', num(n)))
}
function drawSide() {
  const o = state.overview, top = $('side').scrollTop
  const none = !filter.area.length && !filter.tags.length && !filter.suggestion && !filter.untagged && !filter.videos && !filter.duplicates
  const kids = [
    ...updateCard(),
    drawer('', 'photos', everything(), o.total, none && !filter.text, () => setFilter({})),
    ...(o.videos || filter.videos ? [drawer('', 'film', 'Videa', o.videos, filter.videos, () => setFilter({ videos: !filter.videos }))] : []),
    drawer('', 'empty', 'Bez štítku', o.untagged, filter.untagged, () => setFilter({ untagged: true })),
    ...duplicatesDrawer(),
    h('h2', 'Štítky')
  ]
  if (!o.tags.length) kids.push(h('p', 'Zatím žádné nemáte. Otevřete fotku a napište k ní první, nebo potvrďte některý návrh níže.'))
  for (const t of o.tags) kids.push(drawer('', 'tag', t.name, t.n, filter.tags.includes(t.id), e => {
    const on = filter.tags.includes(t.id)
    setFilter({ tags: cmdKey(e) ? (on ? filter.tags.filter(x => x !== t.id) : [...filter.tags, t.id]) : on ? [] : [t.id] })
  }))
  KINDS.forEach(([ic, title], kind) => {
    const all = o.suggestions.filter(s => s.kind === kind)
    if (!all.length) return
    kids.push(h('h2', icon(ic), 'Návrhy: ' + title.toLowerCase()))
    const open = openKinds.has(kind)
    for (const s of open ? all : all.slice(0, 5)) kids.push(drawer('.hint', 'plus', s.name, s.n, filter.suggestion === s.key, () => setFilter(filter.suggestion === s.key ? {} : { suggestion: s.key })))
    if (all.length > 5) kids.push(h('button.more', { onclick: () => { open ? openKinds.delete(kind) : openKinds.add(kind); drawSide() } }, open ? 'Ukázat méně' : `Ukázat dalších ${num(all.length - 5)}`))
  })
  $('side').replaceChildren(...kids)
  $('side').scrollTop = top
}

function duplicatesDrawer() {
  const { photos, groups } = state.copies
  if (!groups && !filter.duplicates) return []
  const d = drawer('', 'copies', 'Duplicitní fotky', photos, filter.duplicates, () => setFilter({ duplicates: true }))
  if (!photos) d.lastChild.textContent = '' // only backups or copies left on purpose: nothing to nag about
  return [d]
}

// ---------- new versions ----------
function updateCard() {
  const u = update.known(state.version)
  return u ? [h('div.update', h('button', { onclick: () => updateDialog(u) }, icon('gift'), h('span', h('b', 'Je tu nová verze'), h('small', `Šuplík ${u.version}`))),
    h('button.later', { title: 'Připomenout za týden', 'aria-label': 'Připomenout novou verzi za týden', onclick: () => { update.snooze(); drawSide() } }, icon('x')))] : []
}
function updateDialog(u) {
  openDialog(h('h2', `Nová verze ${u.version}`), u.notes.length ? [h('h3', 'Co je nového'), h('ul', u.notes.map(n => h('li', n)))] : null,
    h('p', 'Šuplík se stáhne, vymění a sám znovu otevře. Štítky i nastavení zůstanou.'),
    foot(h('button.second', { onclick: closeDialog }, 'Teď ne'), h('button.primary', { onclick: () => install(u) }, 'Aktualizovat')))
}
let installing = false
async function install(u) {
  if (installing) return
  installing = true
  const bar = h('progress', { max: 100, 'aria-label': 'Průběh stahování' }), text = h('p', 'Připravuji…')
  openDialog(h('h2', `Aktualizuji na ${u.version}`), bar, text)
  const timer = setInterval(async () => {
    const { done, all } = await call('update_progress').catch(() => ({}))
    if (!done) return
    bar.value = done / all * 100
    text.textContent = done < all ? `Staženo ${Math.round(done / 1e6)} z ${Math.round(all / 1e6)} MB` : 'Hotovo, Šuplík se za chvíli znovu otevře.'
  }, 200)
  try { await call('update_install') } catch (e) {
    console.error(e)
    openDialog(h('h2', 'Aktualizace se nepovedla'),
      h('p', e === 'MOVE_APP' ? 'Přetáhněte prosím Šuplík do složky Aplikace, otevřete ho odtamtud a zkuste to znovu.' : 'Nic se nerozbilo, dál vám běží dosavadní verze. Zkuste to později, nebo si novou stáhněte sami.'),
      foot(h('button.second', { onclick: guard(() => call('download_page')) }, 'Stáhnout ručně'), h('button.primary', { onclick: closeDialog }, 'Rozumím')))
  } finally { clearInterval(timer); installing = false }
}
// Quietly in the background: without internet nothing happens, it retries in an hour.
async function autoUpdate() {
  if (!update.due()) return
  try { await update.check(call); drawSide() } catch (e) { console.info('Update check failed:', e) }
}
async function checkNow(e) {
  const b = e.currentTarget
  b.disabled = true; b.textContent = 'Zjišťuji…'
  try {
    await update.check(call)
    const u = update.known(state.version, true)
    drawSide()
    if (u) return updateDialog(u)
    b.replaceWith(h('b', 'Máte nejnovější verzi.'))
  } catch { b.disabled = false; b.textContent = 'Nepovedlo se, zkusit znovu' }
}

// ---------- heading ----------
const allIds = () => items.map(r => r[0])
function drawHeading() {
  if (filter.duplicates) { $('empty').hidden = true; return drawDuplicates(state.copies.busy) }
  const o = state.overview, kids = []
  const area = filter.area.length > 0
  // In an area the heading names the place, and what else narrows the photos goes next to their number.
  const also = area && (filter.tags.length ? ' se štítkem ' + filter.tags.map(id => o.tags.find(t => t.id === id).name).join(' + ') : filter.untagged ? ' bez štítku' : filter.videos ? ', jen videa' : filter.text ? `, hledání: ${filter.text}` : '')
  const count = h('span.count', idsN(allIds()) + (also || ''), area && filter.suggestion ? ` · ${place(filter.near)}` : null)
  const every = items.length > 0 && !filter.suggestion && mode === 'grid' && h('button.plain', { onclick: () => { allIds().forEach(i => selected.add(i)); selectionChanged() } }, 'Vybrat vše')
  if (area) kids.push(h('button.second', { onclick: toMap }, icon('back'), 'Zpět na mapu'), h('i.break'))
  if (filter.suggestion) {
    const s = o.suggestions.find(s => s.key === filter.suggestion)
    const name = s?.name ?? '', rest = { area: filter.area, near: filter.near }
    if (!s) return void setFilter(rest)
    kids.push(h('h2', `Patří sem štítek „${name}“?`), count,
      h('button.primary', { onclick: guard(async () => { const ids = allIds(); tagged(await call('accept', { ids, key: s.key }), ids); await setFilter(rest) }) }, icon('check'), items.length === 1 ? 'Ano, přidat' : `Ano, přidat všem (${num(items.length)})`),
      h('button.second', { onclick: guard(async () => { const r = await call('dismiss', { ids: allIds(), key: s.key }); toast(`Návrh „${r.name}“ už se nebude ukazovat.`, undo); await setFilter(rest) }) }, 'Ne, nenabízet'))
  } else if (area) kids.push(h('h2', place(filter.near)), count)
  else if (filter.tags.length) {
    const tags = filter.tags.map(id => o.tags.find(t => t.id === id))
    kids.push(h('h2', tags.map(t => t.name).join(' + ')), count)
    if (tags.length === 1) kids.push(h('button.plain', { onclick: () => renameTag(tags[0]) }, 'Přejmenovat'), h('button.plain.danger', { onclick: () => deleteTag(tags[0]) }, 'Smazat štítek'))
  } else kids.push(h('h2', filter.text ? `Hledání: ${filter.text}` : filter.untagged ? (o.videos ? 'Bez štítku' : 'Fotky bez štítku') : filter.videos ? 'Videa' : everything()), count)
  if (every) kids.push(every)
  $('heading').replaceChildren(...kids); $('heading').classList.toggle('area', area)

  const e = $('empty')
  e.hidden = items.length > 0
  if (items.length) return
  const logo = h('img', { src: 'logo.svg', alt: '' })
  if (area) e.replaceChildren(logo, h('h3', 'Tady už nic není'), h('button.primary', { onclick: toMap }, 'Zpět na mapu'))
  else if (o.total) e.replaceChildren(logo, h('h3', filter.untagged ? (o.videos ? 'Všechno má štítek' : 'Všechny fotky mají štítek') : 'Nic jsem nenašel'), h('p', filter.text ? 'Zkuste kratší slovo nebo jen jeho začátek.' : 'Tady zatím nic není.'), h('button.primary', { onclick: () => setFilter({}) }, 'Ukázat všechno'))
  else e.replaceChildren(logo, h('h3', 'Šuplík je zatím prázdný'), h('p', 'Vyberte, kde mám hledat fotky a videa. Najdou se samy a budou se samy doplňovat.'), h('button.primary', { onclick: settings }, icon('folder'), 'Vybrat, kde hledat'))
}

// ---------- grid (only what is visible gets drawn) ----------
const GAP = 12, HEAD = 56, PAD = 18 + 74 // left margin, and room for the timeline on the right
function layout() {
  if (mode === 'map') return
  const width = $('scroller').clientWidth - PAD, want = Number($('size').value)
  cols = Math.max(1, Math.floor((width + GAP) / (want + GAP)))
  cell = (width - GAP * (cols - 1)) / cols
  rows = []
  let y = 0
  for (let i = 0; i < items.length;) {
    const ym = items[i][1]
    rows.push({ y, h: HEAD, ym }); y += HEAD
    while (i < items.length && items[i][1] === ym) {
      const from = i
      while (i < items.length && i - from < cols && items[i][1] === ym) i++
      rows.push({ y, h: cell + GAP, from, to: i }); y += cell + GAP
    }
  }
  $('grid').style.height = y + 'px'
  drawRail()
  draw()
}

function draw() {
  const s = $('scroller'), a = s.scrollTop - 500, b = s.scrollTop + s.clientHeight + 500
  let lo = 0, hi = rows.length
  while (lo < hi) { const m = (lo + hi) >> 1; rows[m].y + rows[m].h < a ? lo = m + 1 : hi = m }
  const keep = new Set(), need = []
  for (; lo < rows.length && rows[lo].y < b; lo++) {
    const r = rows[lo]
    if (r.ym) {
      const k = 'm' + r.ym; keep.add(k)
      let e = tiles.get(k)
      if (!e) { e = h('div.month', monthName(r.ym)); tiles.set(k, e); $('grid').append(e) }
      e.style.top = r.y + 'px'
    } else for (let i = r.from; i < r.to; i++) {
      const id = items[i][0]; keep.add(id)
      let e = tiles.get(id)
      const known = details.get(id)
      if (!e) { e = makeTile(id); tiles.set(id, e); $('grid').append(e); fill(e, known) }
      e.index = i
      Object.assign(e.style, { top: r.y + 'px', left: (i - r.from) * (cell + GAP) + 'px', width: cell + 'px', height: cell + 'px' })
      e.classList.toggle('sel', selected.has(id))
      if (!known && !waiting.has(id)) need.push(id)
    }
  }
  for (const [k, e] of tiles) if (!keep.has(k)) { e.querySelector('img')?.removeAttribute('src'); e.remove(); tiles.delete(k) }
  moveRail()
  // When jumping fast through time, do not load everything that merely flashes by.
  clearTimeout(loading)
  if (need.length) loading = setTimeout(() => { need.forEach(id => waiting.add(id)); load(need) }, scrubbing ? 90 : 0)
}
let loading, scrubbing = false
async function load(ids) {
  const into = details
  for (let i = 0; i < ids.length; i += 400) {
    for (const d of await call('details', { ids: ids.slice(i, i + 400) })) { into.set(d.id, d); if (into === details) fill(tiles.get(d.id), d) }
  }
}
function makeTile(id) {
  const check = h('button.check', { 'aria-label': 'Vybrat', tabIndex: -1, onclick: e => { e.stopPropagation(); pick(t.index, e.shiftKey) } }, icon('check'))
  const t = h('div.tile', { tabIndex: 0, role: 'button', onclick: e => {
    if (e.shiftKey || cmdKey(e) || selected.size) pick(t.index, e.shiftKey)
    else openViewer(t.index)
  }, onfocus: () => { focusAt = t.index } }, h('div.pic'), check, h('div.strip'))
  return t
}
function fill(t, d) {
  if (!t || !d) return
  t.setAttribute('aria-label', d.video ? `Video ${d.name}${d.video.ms ? ', délka ' + length(d.video.ms) : ''}` : d.name); t.title = d.name
  if (t.v !== d.v + d.offline) {
    t.v = d.v + d.offline
    const img = h('img', { alt: '', draggable: false })
    let tries = 0
    img.onload = () => img.classList.add('ok')
    img.onerror = () => {
      if (!img.isConnected || !img.getAttribute('src')) return
      if (!d.offline && ++tries < (d.video ? 2 : 3)) return void setTimeout(() => { if (img.isConnected) img.src = foto('thumb', d.id, d.v) + '&r=' + tries }, 400 * tries)
      img.replaceWith(h('div.noimg', icon(d.offline ? 'cloud' : d.video ? 'film' : 'photos'), d.offline ? `${d.video ? 'Video' : 'Fotka'} je jen v cloudu` : d.name))
      if (d.video) t.classList.add('nostill')
    }
    img.src = foto('thumb', d.id, d.v)
    t.classList.remove('nostill')
    t.firstChild.replaceChildren(img, ...(d.video ? [h('div.len', icon('play'), d.video.ms ? length(d.video.ms) : 'video')] : []))
  }
  const names = d.tags.map(x => x.name)
  t.lastChild.replaceChildren(...names.slice(0, 2).map(n => h('span.mini', n)), ...(names.length > 2 ? [h('span.mini', '+' + (names.length - 2))] : []))
}

// ---------- selection ----------
let base = new Set()
function pick(i, range) {
  // With Shift the range starts at the last marked photo; the next click stretches or shrinks it.
  if (range && anchor >= 0) {
    selected.clear(); base.forEach(id => selected.add(id))
    for (let j = Math.min(i, anchor); j <= Math.max(i, anchor); j++) selected.add(items[j][0])
  } else { const id = items[i][0]; selected.has(id) ? selected.delete(id) : selected.add(id); anchor = i; base = new Set(selected) }
  selectionChanged()
}
function selectionChanged() { draw(); drawSelection() }
let selPanel
function drawSelection() {
  const n = selected.size, el = $('selection')
  el.classList.toggle('up', n > 0); document.body.classList.toggle('picking', n > 0)
  if (!n) { selPanel = null; return }
  if (!selPanel) {
    selPanel = tagPanel(() => [...selected])
    const title = h('strong')
    selPanel.title = title
    el.replaceChildren(h('div.row', title, h('button.plain.danger', { onclick: () => askTrash([...selected]) }, icon('trash'), 'Smazat'), h('button.plain', { onclick: () => { selected.clear(); selectionChanged() } }, icon('x'), 'Zrušit výběr')), h('div.row', selPanel.form, selPanel.quick), h('div.row.scroll', selPanel.tags, selPanel.hints))
  }
  const v = [...selected].filter(isVideo).length
  selPanel.title.textContent = !v ? plural(n, 'vybraná fotka', 'vybrané fotky', 'vybraných fotek') : v === n ? plural(n, 'vybrané video', 'vybraná videa', 'vybraných videí') : `Vybráno: ${idsN([...selected])}`
  selPanel.update()
}

// ---------- adding tags (same for a selection and a large photo) ----------
function tagged(r, ids) {
  if (r.n) toast(`Štítek „${r.name}“ přidán${r.n > 1 ? ` (${someN(r.n, ids)})` : ''}.`, undo)
  else if (r.name) toast(`Štítek „${r.name}“ už tu je.`)
}
const undo = guard(async () => { await viewer?.turner.saved(); const r = await call('undo'); if (r.n) toast('Vráceno zpět.'); await changed(); await viewer?.turner.sync() })
async function changed() { await refresh(); viewer?.panel.update() }

function tagPanel(ids, onAdd = () => {}) {
  const input = h('input', { placeholder: 'Třeba Babička', 'aria-label': 'Nový štítek', maxLength: 80, autocomplete: 'off', spellcheck: false })
  const add = guard(async name => {
    if (!name.trim()) return input.focus()
    const to = ids(), r = await call('add_tag', { ids: to, name })
    input.value = ''
    onAdd(r.name); tagged(r, to); await changed()
  })
  const form = h('form.tagform', { onsubmit: e => { e.preventDefault(); add(input.value) } }, input, h('button.primary', { type: 'submit' }, 'Přidat'))
  const tags = h('div.chips'), hints = h('div.chips'), quick = h('div.chips')
  const drawQuick = () => {
    const q = fold(input.value), have = new Set(panel.have)
    const list = q ? state.overview.tags.filter(t => fold(t.name).includes(q)) : state.overview.recent
    panel.quickNames = q ? [] : list.map(t => t.name)
    quick.replaceChildren(...list.slice(0, 9).map((t, i) => have.has(t.id) ? null : h('button.chip.quick', { type: 'button', onclick: () => add(t.name) }, !q && h('kbd', String(i + 1)), h('span', t.name))).filter(Boolean))
    quick.hidden = !quick.children.length
  }
  input.oninput = drawQuick
  let turn = 0
  const panel = {
    form, tags, hints, quick, input, add, have: [], quickNames: [],
    async update() {
      const my = ++turn, list = ids(), s = await call('summary', { ids: list })
      if (my !== turn) return
      const many = list.length > 1, n = x => many && x.n < list.length ? ` (${num(x.n)})` : ''
      panel.have = s.tags.filter(t => t.n === list.length).map(t => t.id)
      const key = JSON.stringify(s)
      if (key !== panel.key) {
        panel.key = key
        tags.replaceChildren(...s.tags.map(t => h('span.chip', icon('tag'), h('span', t.name + n(t)), h('button', { 'aria-label': `Odebrat štítek ${t.name}`, title: 'Odebrat', onclick: guard(async () => {
          const r = await call('remove_tag', { ids: ids(), id: t.id }); toast(`Štítek „${r.name}“ odebrán.`, undo); await changed()
        }) }, icon('x')))))
        hints.replaceChildren(...s.suggestions.map(x => h('span.chip.hint',
          h('button.yes', { title: 'Přidat tento štítek', onclick: guard(async () => { const to = ids(), r = await call('accept', { ids: to, key: x.key }); onAdd(r.name); tagged(r, to); await changed() }) }, icon(KIND_ICON[x.kind]), h('span', x.name + n(x)), icon('plus')),
          h('button', { 'aria-label': `Nenabízet ${x.name}`, title: 'Nenabízet', onclick: guard(async () => { await call('dismiss', { ids: ids(), key: x.key }); toast(`Návrh „${x.name}“ skryt.`, undo); await changed() }) }, icon('x')))))
        tags.hidden = !s.tags.length; hints.hidden = !s.suggestions.length
      }
      drawQuick(); panel.after?.(s)
    }
  }
  return panel
}

// ---------- large photo ----------
let viewer = null
function transition(from, change) {
  if (!document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches) return change()
  if (from) from.style.viewTransitionName = 'foto'
  const t = document.startViewTransition(() => { if (from) from.style.viewTransitionName = ''; change() })
  t.finished.finally(() => { document.querySelectorAll('.pic, #stage img').forEach(e => { e.style.viewTransitionName = '' }) })
  t.ready.catch(() => {})
}
const viewerPhoto = () => viewer.ids[viewer.at]
function openViewer(i, ids = allIds()) {
  const tile = mode === 'grid' && tiles.get(ids[i])
  const stage = h('div', { id: 'stage' }), info = h('div', { id: 'info' })
  const panel = tagPanel(() => [viewerPhoto()], name => {
    if (!name) return
    stage.querySelector('.sticker')?.remove()
    const s = h('div.sticker', name); s.onanimationend = () => s.remove(); stage.append(s)
  })
  const hintTitle = h('h3', 'Hodí se některý?'), tagTitle = h('h3'), quickTitle = h('h3', 'Naposledy použité')
  panel.after = s => { const it = isVideo(viewerPhoto()) ? 'Toto video' : 'Tato fotka'; tagTitle.textContent = s.tags.length ? `${it} má štítky` : `${it} zatím nemá štítek`; hintTitle.hidden = !s.suggestions.length; quickTitle.hidden = panel.quick.hidden }
  const facts = h('div.facts'), twin = h('div')
  info.append(h('h2', 'Štítky'), panel.form, tagTitle, panel.tags, hintTitle, panel.hints, quickTitle, panel.quick, twin, facts)
  const zoom = zoomable(stage), turner = turnable({
    save: id => call('turn', { id, n: 1 }), now: async id => (await call('details', { ids: [id] }))[0]?.v, failed: guard(async e => { await refresh(); throw e }),
    begin: () => { zoom.reset(); if (viewer?.player) $('live')?.click() }, // the short video of a live photo makes way
    version: (id, v) => { const d = details.get(id); if (d) { d.v = v; fill(tiles.get(id), d) } },
    loaded: (id, v, ok, shown) => { if (ok) zoom.update(foto('thumb', id, v)); else if (!shown && !isVideo(id)) stage.append(h('div.msg', icon('photos'), 'Tenhle druh fotky tu neumím zobrazit.')) }
  })
  viewer = { ids, at: i, panel, stage, facts, twin, zoom, turner }
  document.activeElement?.blur() // the map underneath would keep taking the keys
  transition(tile?.firstChild, () => {
    $('viewer').replaceChildren(stage, info); $('viewer').hidden = false; document.body.classList.add('viewing')
    showPhoto(tile && !document.hidden)
  })
}
async function showPhoto(morph) {
  const { stage, facts, ids, at, panel, zoom, turner } = viewer, id = ids[at], clip = isVideo(id)
  viewer.player?.stop(); viewer.player = null; stage.classList.remove('dim')
  const btn = (bid, ic, label, to) => h('button.round', { id: bid, 'aria-label': label, title: label, disabled: to < 0 || to >= ids.length, onclick: () => move(to - at) }, icon(ic))
  const thumb = h('img', { alt: '', onerror: () => { thumb.style.visibility = 'hidden' } })
  if (morph) thumb.style.viewTransitionName = 'foto'
  zoom.start(); turner.stop()
  const [lens, loupe] = zoom.controls
  stage.replaceChildren(thumb, h('button.plain', { id: 'back', onclick: closeViewer }, icon('back'), mode === 'map' ? 'Zpět na mapu' : 'Zpět'), btn('prev', 'left', 'Předchozí', at - 1), btn('next', 'right', 'Další', at + 1), ...(clip ? [] : [h('div', { id: 'tools' }, turner.button, lens), loupe]))
  const known = details.get(id)
  if (known) thumb.src = foto('thumb', id, known.v)
  panel.update()
  const d = known ?? (await call('details', { ids: [id] }))[0]
  if (!viewer || viewerPhoto() !== id) return
  drawTwin(id)
  if (!d) { stage.append(h('div.msg', clip ? 'Tohle video už v počítači není.' : 'Tahle fotka už v počítači není.')); return }
  turner.start(id, d.name, d.v, thumb, known && !d.offline)
  const load = () => {
    if (d.video) viewer.player = player(stage, id, { name: d.name, ms: d.video.ms, auto: d.offline, cloud: d.offline })
    turner.load()
  }
  if (d.offline) { thumb.remove(); stage.append(h('div.msg', icon('cloud'), h('p', d.video ? 'Video je uložené jen v cloudu. Přehrání ho stáhne do počítače.' : 'Fotka je uložená jen v cloudu. Zobrazení ji stáhne do počítače.'), h('button.primary', { onclick: e => { e.target.closest('.msg').remove(); stage.prepend(thumb); load() } }, d.video ? 'Přehrát' : 'Zobrazit'))) } else load()
  if (d.live) stage.append(liveButton(d))
  const date = new Date(d.sort * 1000).toLocaleDateString('cs', { day: 'numeric', month: 'long', year: 'numeric', timeZone: d.taken || d.video ? 'UTC' : undefined }) // photos and videos carry local time, files an exact moment
  facts.replaceChildren(
    h('div', icon('calendar'), d.taken ? `${d.video ? 'Natočeno' : 'Vyfoceno'} ${date}` : h('span', `Soubor uložen ${date}`, h('small', unknownDate(d)))), d.place && h('div', icon('pin'), d.place), d.video?.ms ? h('div', icon('play'), `Délka ${length(d.video.ms)}`) : '', h('div', icon(d.video ? 'film' : 'photos'), d.name),
    h('button.plain', { title: d.path, onclick: guard(() => call('reveal', { id })) }, icon('folder'), 'Ukázat ve složce'),
    h('button.plain', { onclick: () => hideFolder(d) }, icon('hide'), 'Nezobrazovat tuto složku'),
    h('button.plain.danger', { onclick: () => askTrash([id]) }, icon('trash'), d.video ? 'Smazat video' : 'Smazat fotku'))
  for (const n of [at + 1, at - 1]) { const nd = details.get(ids[n]); if (nd && !nd.offline) new Image().src = foto('full', nd.id, nd.v) }
}
function liveButton(d) {
  const b = h('button.plain', { id: 'live', title: 'K téhle fotce telefon natočil i krátké video', onclick: () => {
    if (viewer.player) { viewer.player.stop(); viewer.player = null; return b.classList.remove('on') }
    b.classList.add('on'); viewer.zoom.reset()
    viewer.player = player(viewer.stage, d.live, { auto: true, live: true, turn: quarters(d.v), onend: failed => { b.classList.remove('on'); if (viewer) viewer.player = null; if (failed) toast('Video k téhle fotce tu přehrát neumím.') } })
  } }, icon('live'), 'Živá fotka')
  return b
}
const unknownDate = d => d.video ? (d.offline ? 'Až bude video stažené v počítači, podívám se, kdy bylo natočené.' : 'Ve videu jsem nenašel, kdy bylo natočené.')
  : d.offline ? 'Až bude fotka stažená v počítači, podívám se, kdy byla vyfocená.' : 'Ve fotce jsem nenašel, kdy byla vyfocená.'
async function drawTwin(id) {
  const note = await copiesNote(id, key => { closeViewer(); focusDuplicate(key); setFilter({ duplicates: true }) }).catch(() => null)
  if (viewer && viewerPhoto() === id) viewer.twin.replaceChildren(...note ? [note] : [])
}
function move(by) {
  const to = viewer.at + by
  if (to < 0 || to >= viewer.ids.length) return
  viewer.at = to; viewer.panel.key = null
  showPhoto()
}
function closeViewer() {
  const id = viewerPhoto(), i = items.findIndex(r => r[0] === id)
  viewer.player?.stop(); viewer.turner.stop()
  if (i >= 0 && mode === 'grid') reveal(i)
  const img = viewer.stage.querySelector(':scope > img'), tile = mode === 'grid' && tiles.get(id)
  transition(viewer.zoom.enlarged() ? viewer.stage : img, () => { $('viewer').hidden = true; document.body.classList.remove('viewing'); $('viewer').replaceChildren(); viewer = null; if (tile) { tile.firstChild.style.viewTransitionName = 'foto'; tile.focus({ preventScroll: true }) } else if (mode === 'map') focusMap() })
}
function reveal(i) {
  const r = rows.find(r => i >= r.from && i < r.to), s = $('scroller')
  if (!r) return
  if (r.y < s.scrollTop) s.scrollTop = r.y - 60
  else if (r.y + r.h > s.scrollTop + s.clientHeight) s.scrollTop = r.y + r.h - s.clientHeight + 20
  draw()
}

// ---------- dialogs ----------
const foot = (...b) => h('div.foot', b)
async function askTrash(ids) {
  const n = ids.length
  if (!n) return
  // The short videos of live photos go to the trash with them, and the question must say so.
  const [shown, extra] = await Promise.all([call('details', { ids: ids.slice(0, 5) }), call('live', { ids })])
  learn(extra)
  viewer?.player?.video.pause()
  openDialog(h('h2', n === 1 ? (isVideo(ids[0]) ? 'Smazat video?' : 'Smazat fotku?') : `Smazat ${idsN(ids)}?`),
    h('div.preview', shown.map(d => { const img = h('img', { alt: d.name, src: foto('thumb', d.id, d.v) }); img.onerror = () => img.replaceWith(h('div.noimg', icon(d.video ? 'film' : 'photos'))); return img }), n > 5 && h('b', `+${num(n - 5)}`)),
    h('p', `${n === 1 ? 'Přesune se' : 'Přesunou se'} do Koše v počítači. Dokud ho nevysypete, můžete ${n > 1 ? 'je' : isVideo(ids[0]) ? 'ho' : 'ji'} vrátit, i se štítky.`),
    extra.length > 0 && h('p.note', icon('live'), h('span', n === 1 ? 'Je to živá fotka. Do Koše půjde i krátké video, které k ní patří.' : extra.length === 1 ? 'Jedna z fotek je živá. Do Koše půjde i krátké video, které k ní patří.' : `Mezi fotkami jsou i živé. Do Koše půjdou i krátká videa, která k nim patří (${num(extra.length)}).`)),
    foot(h('button.second', { onclick: closeDialog, autofocus: true }, 'Nechat'), h('button.primary.red', { onclick: guard(() => trash('trash', ids, extra)) }, icon('trash'), 'Do Koše')))
}
async function trash(cmd, ids, extra = []) {
  closeDialog()
  const { left } = await call(cmd, { ids: [...ids, ...extra] }), done = ids.filter(id => !left.includes(id)), n = done.length
  if (n) {
    const clip = isVideo(done[0])
    toast(cmd === 'trash' ? (n > 1 ? `${idsN(done)} v Koši.` : clip ? 'Video je v Koši.' : 'Fotka je v Koši.') : n > 1 ? `Smazáno: ${idsN(done)}.` : clip ? 'Video je smazané.' : 'Fotka je smazaná.')
    done.forEach(id => selected.delete(id)); anchor = -1; base = new Set()
    if (viewer) {
      const gone = new Set(done)
      viewer.ids = viewer.ids.filter(id => !gone.has(id))
      if (viewer.at >= viewer.ids.length) viewer.at = viewer.ids.length - 1
      if (viewer.at < 0) closeViewer(); else { viewer.panel.key = null; showPhoto() }
    }
    await refresh()
  }
  if (!left.length) return
  const m = left.length
  if (cmd !== 'trash') return void openDialog(h('h2', 'Smazat se nepovedlo'), h('p', `Na disku zůstává: ${idsN(left)}. Možná je používá jiný program, nebo je disk jen pro čtení.`), foot(h('button.primary', { onclick: closeDialog }, 'Rozumím')))
  openDialog(h('h2', 'Do Koše to nejde'), h('p', `${m > 1 ? `Na disku zůstává: ${idsN(left)}. Nejspíš jde o disk` : isVideo(left[0]) ? 'Tohle video je nejspíš na disku' : 'Tahle fotka je nejspíš na disku'}, který Koš nemá, třeba ${m > 1 ? 'flešku' : 'na flešce'}. Smazat jde jen natrvalo a vrátit to nepůjde.`),
    foot(h('button.second', { onclick: closeDialog, autofocus: true }, 'Nechat'), h('button.primary.red', { onclick: guard(() => trash('delete_forever', left)) }, 'Smazat natrvalo')))
}

// ---------- timeline ----------
let marks = [], yearMarks = [], span = 1
const maxScroll = () => Math.max(1, $('scroller').scrollHeight - $('scroller').clientHeight)
function drawRail() {
  const rail = $('rail'), s = $('scroller')
  marks = rows.filter(r => r.ym)
  rail.hidden = !marks.length || s.scrollHeight < s.clientHeight * 1.4
  if (rail.hidden) return
  span = rail.clientHeight - 28
  const kids = [], years = yearMarks = []
  let year = 0
  for (const m of marks) {
    m.at = 14 + Math.min(1, m.y / maxScroll()) * span
    const y = Math.floor(m.ym / 100)
    if (y !== year) { year = y; if (!years.length || m.at - years.at(-1).at > 24) years.push({ at: m.at, y, mark: m }) }
  }
  for (const { at, y } of years) kids.push(h('span.year', { css: { top: at + 'px' } }, String(y)))
  let last = -99
  for (const { at } of marks) if (at - last > 7 && !years.some(y => Math.abs(y.at - at) < 13)) { kids.push(h('i', { css: { top: at + 'px' } })); last = at }
  rail.replaceChildren(...kids, h('div.grip'), h('div.bubble'))
  moveRail()
}
const markAt = y => { let lo = 0, hi = marks.length - 1; while (lo < hi) { const m = (lo + hi + 1) >> 1; marks[m].y <= y + 1 ? lo = m : hi = m - 1 } return marks[lo] }
let quiet
function moveRail() {
  const rail = $('rail')
  if (rail.hidden || !marks.length) return
  const p = Math.min(1, $('scroller').scrollTop / maxScroll()), m = markAt($('scroller').scrollTop)
  rail.querySelector('.grip').style.top = 14 + p * span + 'px'
  rail.setAttribute('aria-valuenow', Math.round(p * 100)); rail.setAttribute('aria-valuetext', monthName(m.ym))
  if (!hovering) bubble(14 + p * span, m)
}
let hovering = false
function bubble(top, m) {
  const b = $('rail').querySelector('.bubble')
  b.textContent = monthName(m.ym); b.style.top = Math.max(20, Math.min($('rail').clientHeight - 20, top)) + 'px'
}
function railPoint(e) { return Math.max(0, Math.min(1, (e.clientY - $('rail').getBoundingClientRect().top - 14) / span)) * maxScroll() }
{
  const rail = $('rail')
  let from = 0
  // A click on a year label aims at exactly that year, elsewhere at the nearest month.
  const target = e => {
    const at = e.clientY - rail.getBoundingClientRect().top
    return yearMarks.find(y => Math.abs(y.at - at) < 11)?.mark ?? markAt(railPoint(e))
  }
  const jump = y => { $('scroller').scrollTop = y; draw() }
  rail.onpointerdown = e => { e.preventDefault(); rail.setPointerCapture(e.pointerId); from = e.clientY; scrubbing = true; rail.classList.add('drag'); jump(target(e).y) }
  rail.onpointermove = e => {
    hovering = true
    const y = railPoint(e)
    if (scrubbing && Math.abs(e.clientY - from) > 3) { from = -99; jump(y) }
    bubble(e.clientY - rail.getBoundingClientRect().top, scrubbing && from === -99 ? markAt(y) : target(e))
  }
  const end = () => { if (scrubbing) { scrubbing = false; rail.classList.remove('drag'); draw() } }
  rail.onpointerup = rail.onpointercancel = end
  rail.onpointerleave = () => { if (!scrubbing) { hovering = false; moveRail() } }
  rail.onwheel = e => { $('scroller').scrollTop += e.deltaY }
  rail.onkeydown = e => {
    const i = marks.indexOf(markAt($('scroller').scrollTop))
    const to = { ArrowDown: i + 1, ArrowUp: marks[i].y < $('scroller').scrollTop - 2 ? i : i - 1, Home: 0, End: marks.length - 1 }[e.key]
    if (to === undefined) return
    e.preventDefault(); e.stopPropagation(); hovering = false
    jump(marks[Math.max(0, Math.min(marks.length - 1, to))].y)
  }
}
function hideFolder(d) {
  const dir = d.path.slice(0, Math.max(d.path.lastIndexOf('/'), d.path.lastIndexOf('\\')))
  openDialog(h('h2', 'Nezobrazovat tuto složku?'), h('p', dir), h('p', 'Fotky a videa z ní zmizí ze Šuplíku, v počítači ale zůstanou. Vrátit je můžete tlačítkem Složky.'),
    foot(h('button.second', { onclick: closeDialog }, 'Zpět'), h('button.primary', { onclick: guard(async () => { closeDialog(); await call('hide_folder', { id: d.id }); closeViewer(); toast('Složka už se nebude zobrazovat.') }) }, 'Nezobrazovat')))
}
function renameTag(t) {
  const input = h('input', { value: t.name, maxLength: 80, 'aria-label': 'Nový název' })
  openDialog(h('h2', 'Přejmenovat štítek'), h('p', 'Pokud už stejný štítek máte, oba se spojí v jeden.'), h('form.tagform', { onsubmit: guard(async e => { e.preventDefault(); closeDialog(); await call('rename_tag', { id: t.id, name: input.value }); await refresh() }) }, input, h('button.primary', 'Uložit')))
  input.select()
}
function deleteTag(t) {
  openDialog(h('h2', `Smazat štítek „${t.name}“?`), h('p', t.n ? `Zmizí z ${fromN(allIds())}. ${items.some(r => r[2]) ? 'Samotné soubory' : 'Fotky samotné'} zůstanou. Tohle nejde vrátit zpět.` : 'Tohle nejde vrátit zpět.'),
    foot(h('button.second', { onclick: closeDialog }, 'Nechat'), h('button.primary', { onclick: guard(async () => { closeDialog(); await call('delete_tag', { id: t.id }); await setFilter({}) }) }, 'Smazat štítek')))
}
const settings = guard(async () => {
  state = await call('state')
  const { progress } = await call('poll')
  const act = (cmd, args) => guard(async () => { await call(cmd, args); await settings(); refresh() })
  const list = (paths, cmd, label) => paths.map(p => h('div.item', icon('folder'), h('span', p), h('button.plain', { onclick: act(cmd, { path: p }) }, label)))
  const size = h('select', { 'aria-label': 'Nejmenší velikost' }, [[0, 'Zobrazovat všechno'], [20000, 'Vynechat ikonky (do 20 kB)'], [100000, 'Vynechat malé obrázky (do 100 kB)'], [500000, 'Jen větší soubory (nad 500 kB)']].map(([v, l]) => h('option', { value: v, selected: v === state.min_size }, l)))
  size.onchange = () => act('min_size', { n: Number(size.value) })()
  openDialog(h('h2', 'Kde hledám fotky a videa'),
    h('div.item', icon('computer'), h('span', 'Celý počítač'), h(state.whole ? 'button.plain' : 'button.primary', { onclick: act('whole', { n: state.whole ? 0 : 1 }) }, state.whole ? 'Přestat hledat' : 'Prohledat')),
    list(state.folders, 'remove_folder', 'Odebrat'),
    h('button.second', { onclick: act('pick_folder') }, icon('plus'), 'Přidat složku'),
    state.excluded.length ? [h('h3', 'Složky, které nezobrazuji'), list(state.excluded, 'unhide_folder', 'Zobrazovat')] : [],
    h('h3', 'Malé obrázky'), size,
    h('h3', 'Aktuálnost'), h('p', 'Nové, přesunuté a smazané fotky a videa poznám sám. Když se vám něco nezdá, projdu složky znovu.'),
    h('button.second', { onclick: guard(async () => { await call('rescan'); closeDialog(); toast('Procházím složky znovu…') }) }, 'Projít znovu'),
    progress.unreadable && state.configured ? h('p', `Do ${plural(progress.unreadable, 'složky', 'složek', 'složek')} mě počítač nepustil.` + (state.mac ? ' Povolit to můžete v Nastavení systému → Soukromí a zabezpečení → Přístup k celému disku.' : '')) : null,
    foot(h('button.primary', { onclick: closeDialog }, 'Hotovo')))
})
function help() {
  const q = (t, ...p) => h('details', h('summary', t), p.map(x => h('p', x)))
  const key = state.mac ? '⌘' : 'Ctrl'
  openDialog(h('h2', 'Nápověda'),
    h('button.primary.replay', { onclick: () => { closeDialog(); guide(true) } }, icon('play'), 'Pustit průvodce znovu'),
    h('button.second.replay', { onclick: () => { closeDialog(); setMode('grid', {}).then(startTour) } }, icon('search'), 'Ukázat, kde co je'),
    q('Jak přidám štítek?', 'Klikněte na fotku, vpravo napište slovo a stiskněte Přidat.', 'Když chcete popsat víc fotek najednou, najeďte na ně a klikněte na kolečko v rohu. Dole se objeví lišta, kde štítek přidáte všem.', 'Celou řadu fotek označíte rychle: označte první, podržte Shift a klikněte na poslední.'),
    q('Jak si fotku přiblížím?', 'Otevřete ji a vpravo nahoře klikněte na lupu. Jde to i kolečkem myši nebo dvojklikem na místo, které chcete vidět zblízka.', 'V malém okénku uvidíte, kterou část fotky si právě prohlížíte. Posunete se tažením fotky nebo rámečku v okénku. Celou fotku vrátíte křížkem.'),
    q('Jak fotku otočím?', 'Otevřete ji a vpravo nahoře klikněte na tlačítko se šipkou do kruhu. Každé kliknutí ji otočí o čtvrt otáčky doprava a hned se to uloží.', 'Otočení uvidíte v Šuplíku, v jiných programech zůstane fotka, jak byla.'),
    q('Jak smažu fotku nebo video?', 'Otevřete je a vpravo dole klikněte na Smazat. Víc najednou nejdřív označte a pak klikněte na Smazat v dolní liště.', 'Přesunou se do Koše v počítači. Když je z něj obnovíte, vrátí se do Šuplíku i se štítky.'),
    q('Jak pustím video?', 'Videa jsou mezi fotkami podle data a mají v rohu trojúhelník a délku. Klikněte na video a potom na velké tlačítko uprostřed.', 'Když některé Šuplík přehrát neumí, nabídne tlačítko Otevřít v přehrávači a pustí ho v programu, který na videa máte v počítači.', 'Živé fotky z iPhonu mají nahoře tlačítko Živá fotka, kterým se rozhýbou.'),
    q('Co jsou duplicitní fotky?', 'Fotky, které máte v počítači víckrát a jsou úplně stejné. Najdu je sám a ukážu je vlevo pod položkou Duplicitní fotky.', 'U každé vyberu, která kopie zůstane, a ostatní jedním tlačítkem přesunete do Koše. Jedna zůstane vždycky a převezme i jejich štítky.', 'Kopie na jiném disku nebo v cloudu, třeba na OneDrivu, bývá záloha, proto ji ke smazání sám nenavrhuji.', 'Stejně hlídám i videa, která máte víckrát.'),
    q('Jak se dostanu ke starým fotkám?', 'Vpravo je časová osa s roky. Klikněte na rok nebo po ní táhněte myší.'),
    q('Kde jsou fotky na mapě?', 'Nahoře přepněte z Fotky na Mapa. Kde mapa svítí nejvíc, tam je nejvíc fotek. Přibližte ji kolečkem myši nebo tlačítkem plus a místo světla uvidíte náhledy.', 'Když na místo kliknete, ukážu fotky odtud. Tlačítkem Zpět na mapu se vrátíte tam, kde jste byli.', 'Na mapě jsou jen fotky, které mají uloženou polohu. Ukládá ji hlavně telefon. Fotky uložené jen v cloudu se na mapě objeví, až budou v počítači.', 'Fotky zůstávají v počítači. Podrobnější mapa s cestami a ulicemi se stahuje z internetu ze služby OpenFreeMap, jakmile je na mapě vidět jen několik zemí nebo menší kus světa. Služba přitom vidí, jaké místo si prohlížíte. Bez internetu zůstane jednodušší mapa.'),
    q('Co jsou čárkované návrhy?', 'Štítky, které by se mohly hodit: název složky, místo a měsíc pořízení. Dokud návrh nepotvrdíte, nic se nepřidá.'),
    q('Stane se něco s mými fotkami a videi?', 'Bez vás ne. Šuplík je neupravuje ani nikam neposílá a do Koše dá jen to, co sami smažete. Štítky si ukládá zvlášť, takže je v jiných programech neuvidíte.'),
    q('Fotka nebo video se tu neukazuje', 'Podívejte se tlačítkem Složky, jestli tu složku prohledávám. Obrázky menší než 20 kB vynechávám, aby se sem nepletly ikonky.'),
    q('Přesunul jsem fotky jinam', 'To nevadí, štítky jim zůstanou. Fotky z odpojeného disku se vrátí, jakmile ho znovu připojíte.'),
    h('h3', 'Zkratky na klávesnici'),
    h('dl', [['← →', 'předchozí a další'], ['Mezerník', 'přehrát a pozastavit video'], ['1 – 9', 'přidat naposledy použitý štítek'], ['T', 'psát štítek'], ['+ −', 'přiblížit a oddálit fotku'], ['0', 'zobrazit celou fotku'], ['R', 'otočit fotku'], ['Shift', 'označit celou řadu fotek'], ['Delete', 'smazat do Koše'], [key + ' Z', 'vrátit poslední změnu štítků nebo otočení'], [key + ' F', 'hledat'], ['Esc', 'zavřít']].flatMap(([k, v]) => [h('dt', h('kbd', k)), h('dd', v)])),
    h('h3', 'Verze'),
    h('div.item', h('span', `Šuplík ${state.version}`), h('button.plain', { onclick: checkNow }, 'Zjistit novou verzi')),
    h('label.item', h('input', { type: 'checkbox', checked: update.enabled(), onchange: e => { update.setEnabled(e.target.checked); drawSide(); autoUpdate() } }), h('span', 'Jednou denně se podívat na GitHub, jestli nevyšla nová verze. O vás ani o fotkách se nic neposílá.')),
    h('p', h('small', `Názvy míst: GeoNames.org, licence CC BY 4.0. Mapa: Natural Earth, ulice © přispěvatelé OpenStreetMap a OpenMapTiles, stahované z OpenFreeMap.`), ' ', h('button.more', { onclick: licences }, 'Licence')),
    foot(h('button.second', { onclick: closeDialog }, 'Zavřít')))
}
const licences = guard(async () => { openDialog(h('h2', 'Licence'), h('pre', await (await fetch('licenses.txt')).text()), foot(h('button.primary', { onclick: help }, 'Zpět'))); $('dialog').scrollTop = 0 })
function guide(replay) {
  startGuide(async tour => { await setMode('grid', {}); if (tour) requestAnimationFrame(() => startTour()) }, replay)
}

// ---------- controls ----------
$('open-settings').onclick = settings
$('open-help').onclick = help
$('as-map').onclick = () => { if (mode !== 'map') toMap() }
$('as-grid').onclick = () => { if (mode === 'map') setMode('grid') }
$('dialog').onclick = e => { if (e.target === $('dialog') && !installing) closeDialog() }
$('dialog').oncancel = e => { if (installing) e.preventDefault() }
let typing
$('search').oninput = () => { clearTimeout(typing); typing = setTimeout(() => setFilter({ text: $('search').value }), 180) }
$('size').value = localStorage.size ?? 200
$('size').oninput = () => { localStorage.size = $('size').value; layout() }
let frame
$('scroller').onscroll = () => {
  $('rail').classList.add('moving'); clearTimeout(quiet); quiet = setTimeout(() => $('rail').classList.remove('moving'), 1100)
  frame ??= requestAnimationFrame(() => { frame = null; draw() })
}
new ResizeObserver(() => { if (state) layout() }).observe($('scroller'))

addEventListener('keydown', e => {
  if ($('dialog').open || !$('guide').hidden || !$('tour').hidden) return
  const panel = viewer?.panel ?? selPanel, inInput = e.target.matches('input:not([type=range])')
  if (viewer?.zoom.key(e, inInput)) return e.preventDefault()
  if (cmdKey(e)) {
    const k = e.key.toLowerCase()
    if (k === 'f' && !viewer) { e.preventDefault(); $('search').select() }
    else if (k === 'z' && !inInput) { e.preventDefault(); undo() }
    else if (k === 'a' && !inInput && !viewer && mode === 'grid') { e.preventDefault(); allIds().forEach(i => selected.add(i)); selectionChanged() }
    return
  }
  if (e.key === 'Escape') {
    if (inInput && e.target.value) { e.target.value = ''; e.target.dispatchEvent(new Event('input')) }
    else if (viewer) { if (!viewer.zoom.reset()) closeViewer() }
    else if (selected.size) { selected.clear(); selectionChanged() }
    else if (filter.area.length) toMap()
    return
  }
  if (inInput && !(viewer && !e.target.value && e.key.startsWith('Arrow'))) return
  if (panel && /^[1-9]$/.test(e.key)) { const n = panel.quickNames[e.key - 1]; if (n) panel.add(n); return }
  if (panel && e.key.toLowerCase() === 't') { e.preventDefault(); panel.input.focus(); return }
  if (viewer && !e.altKey && e.key.toLowerCase() === 'r') { e.preventDefault(); if (!e.repeat) viewer.turner.turn(); return }
  if ((e.key === 'Delete' || e.key === 'Backspace') && (viewer || selected.size)) { e.preventDefault(); askTrash(viewer ? [viewerPhoto()] : [...selected]); return }
  if (!viewer && mode === 'map') return
  if (!viewer && (e.key === 'PageDown' || e.key === 'PageUp')) { e.preventDefault(); $('scroller').scrollTop += (e.key === 'PageDown' ? 0.9 : -0.9) * $('scroller').clientHeight; return }
  const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols }[e.key]
  if (viewer) {
    if (e.key === ' ' && viewer.player && !e.target.matches('button')) { e.preventDefault(); if (!e.repeat) viewer.player.toggle() }
    if (step && Math.abs(step) === 1) { e.preventDefault(); move(step) }
    return
  }
  if (step && e.target.closest('.tile, body') && !e.target.closest('#side, #top, #selection, #rail')) {
    e.preventDefault()
    focusAt = focusAt < 0 ? 0 : Math.max(0, Math.min(items.length - 1, focusAt + step))
    if (!items.length) return
    reveal(focusAt); tiles.get(items[focusAt][0])?.focus({ preventScroll: true })
    if (e.shiftKey) { if (anchor < 0) pick(Math.max(0, Math.min(items.length - 1, focusAt - step))); pick(focusAt, true) }
  } else if (e.target.classList?.contains('tile')) {
    if (e.key === 'Enter') openViewer(e.target.index)
    else if (e.key === ' ') { e.preventDefault(); pick(e.target.index, e.shiftKey) }
  }
})
addEventListener('contextmenu', e => { if (!e.target.matches('input')) e.preventDefault() })

await refresh()
if (!state.onboarded) guide(false)
poll()
setTimeout(autoUpdate, 5000)
setInterval(autoUpdate, 3600 * 1000)
