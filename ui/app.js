import { $, call, closeDialog, fold, foto, h, icon, monthName, num, openDialog, photosN, plural, toast } from './lib.js'
import { startGuide, startTour } from './guide.js'

const KINDS = [['folder', 'Podle složek'], ['pin', 'Podle místa'], ['calendar', 'Podle data']]
const KIND_ICON = ['folder', 'pin', 'calendar']
const cmdKey = e => e.metaKey || e.ctrlKey
let state, items = [], rows = [], cols = 1, cell = 200, rev = 0, last = 0
let filter = { tags: [], suggestion: '', untagged: false, text: '' }
const selected = new Set()
let anchor = -1, focusAt = -1
let details = new Map(), tiles = new Map(), waiting = new Set()
const openKinds = new Set()

document.querySelectorAll('[data-icon]').forEach(e => e.append(icon(e.dataset.icon)))
const guard = f => async (...a) => { try { return await f(...a) } catch (e) { console.error(e); toast('Tohle se nepovedlo. Zkuste to prosím znovu.') } }

// ---------- načtení a obnova ----------
let running = null, again = false
function refresh() {
  if (running) { again = true; return running }
  running = (async () => {
    do {
      again = false
      const [s, l] = await Promise.all([call('state'), call('list', { filter })])
      state = s; items = l; last = Date.now()
      if (filter.tags.some(t => !s.overview.tags.some(x => x.id === t))) { filter.tags = []; again = true; continue }
      const alive = new Set(l.map(r => r[0]))
      for (const id of selected) if (!alive.has(id)) selected.delete(id)
      details = new Map(); waiting = new Set()
      layout(); drawSide(); drawHeading(); drawSelection()
    } while (again)
  })().finally(() => { running = null })
  return running
}
async function poll() {
  try {
    const p = await call('poll')
    const g = p.progress
    $('status').classList.toggle('up', g.scanning && $('guide').hidden)
    if (g.scanning) $('status').replaceChildren(h('b', g.found ? `Nalezeno: ${photosN(g.found)}` : 'Hledám fotky…'), h('small', g.folder))
    if (p.rev !== rev && (!g.scanning || Date.now() - last > 1500)) { rev = p.rev; await refresh() }
  } catch (e) { console.error(e) }
  setTimeout(poll, 600)
}
function setFilter(f) {
  filter = { tags: [], suggestion: '', untagged: false, text: '', ...f }
  if (!filter.text) $('search').value = ''
  selected.clear(); anchor = focusAt = -1
  $('scroller').scrollTop = 0
  return refresh()
}

// ---------- postranní panel ----------
function drawer(cls, ic, name, n, on, click) {
  return h('button.drawer' + cls + (on ? '.on' : ''), { onclick: click, title: name, 'aria-pressed': String(on) }, icon(ic), h('span', name), h('span.n', num(n)))
}
function drawSide() {
  const o = state.overview, top = $('side').scrollTop
  const none = !filter.tags.length && !filter.suggestion && !filter.untagged
  const kids = [
    drawer('', 'photos', 'Všechny fotky', o.total, none && !filter.text, () => setFilter({})),
    drawer('', 'empty', 'Bez štítku', o.untagged, filter.untagged, () => setFilter({ untagged: true })),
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

// ---------- nadpis ----------
const allIds = () => items.map(r => r[0])
function drawHeading() {
  const o = state.overview, kids = []
  const count = h('span.count', photosN(items.length))
  if (filter.suggestion) {
    const s = o.suggestions.find(s => s.key === filter.suggestion)
    const name = s?.name ?? ''
    if (!s) return void setFilter({})
    kids.push(h('h2', `Patří sem štítek „${name}“?`), count,
      h('button.primary', { onclick: guard(async () => { tagged(await call('accept', { ids: allIds(), key: s.key })); await setFilter({}) }) }, icon('check'), items.length === 1 ? 'Ano, přidat' : `Ano, přidat všem (${num(items.length)})`),
      h('button.second', { onclick: guard(async () => { const r = await call('dismiss', { ids: allIds(), key: s.key }); toast(`Návrh „${r.name}“ už se nebude ukazovat.`, undo); await setFilter({}) }) }, 'Ne, nenabízet'))
  } else if (filter.tags.length) {
    const tags = filter.tags.map(id => o.tags.find(t => t.id === id))
    kids.push(h('h2', tags.map(t => t.name).join(' + ')), count)
    if (tags.length === 1) kids.push(h('button.plain', { onclick: () => renameTag(tags[0]) }, 'Přejmenovat'), h('button.plain.danger', { onclick: () => deleteTag(tags[0]) }, 'Smazat štítek'))
  } else kids.push(h('h2', filter.text ? `Hledání: ${filter.text}` : filter.untagged ? 'Fotky bez štítku' : 'Všechny fotky'), count)
  if (items.length && !filter.suggestion) kids.push(h('button.plain', { onclick: () => { allIds().forEach(i => selected.add(i)); selectionChanged() } }, 'Vybrat vše'))
  $('heading').replaceChildren(...kids)

  const e = $('empty')
  e.hidden = items.length > 0
  if (items.length) return
  const logo = h('img', { src: 'logo.svg', alt: '' })
  if (o.total) e.replaceChildren(logo, h('h3', filter.untagged ? 'Všechny fotky mají štítek' : 'Nic jsem nenašel'), h('p', filter.text ? 'Zkuste kratší slovo nebo jen jeho začátek.' : 'Tady zatím žádná fotka není.'), h('button.primary', { onclick: () => setFilter({}) }, 'Ukázat všechny fotky'))
  else e.replaceChildren(logo, h('h3', 'Šuplík je zatím prázdný'), h('p', 'Vyberte, kde mám fotky hledat. Najdou se samy a budou se samy doplňovat.'), h('button.primary', { onclick: settings }, icon('folder'), 'Vybrat, kde hledat'))
}

// ---------- mřížka (kreslí se jen to, co je vidět) ----------
const GAP = 12, HEAD = 56
function layout() {
  const width = $('scroller').clientWidth - 36, want = Number($('size').value)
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
      if (!e) { e = makeTile(id); tiles.set(id, e); $('grid').append(e) }
      e.index = i
      Object.assign(e.style, { top: r.y + 'px', left: (i - r.from) * (cell + GAP) + 'px', width: cell + 'px', height: cell + 'px' })
      e.classList.toggle('sel', selected.has(id))
      if (!details.has(id) && !waiting.has(id)) { need.push(id); waiting.add(id) }
    }
  }
  for (const [k, e] of tiles) if (!keep.has(k)) { e.remove(); tiles.delete(k) }
  if (need.length) load(need)
}
async function load(ids) {
  const into = details
  for (let i = 0; i < ids.length; i += 400) {
    for (const d of await call('details', { ids: ids.slice(i, i + 400) })) { into.set(d.id, d); if (into === details) fill(tiles.get(d.id), d) }
  }
}
function makeTile(id) {
  const check = h('button.check', { 'aria-label': 'Vybrat fotku', tabIndex: -1, onclick: e => { e.stopPropagation(); pick(t.index, e.shiftKey) } }, icon('check'))
  const t = h('div.tile', { tabIndex: 0, role: 'button', onclick: e => {
    if (e.shiftKey || cmdKey(e) || selected.size) pick(t.index, e.shiftKey)
    else openViewer(t.index)
  }, onfocus: () => { focusAt = t.index } }, h('div.pic'), check, h('div.strip'))
  return t
}
function fill(t, d) {
  if (!t) return
  t.setAttribute('aria-label', d.name); t.title = d.name
  if (t.v !== d.v + d.offline) {
    t.v = d.v + d.offline
    const img = h('img', { alt: '', draggable: false, src: foto('thumb', d.id, d.v) })
    img.onload = () => img.classList.add('ok')
    img.onerror = () => img.replaceWith(h('div.noimg', icon(d.offline ? 'cloud' : 'photos'), d.offline ? 'Fotka je jen v cloudu' : d.name))
    t.firstChild.replaceChildren(img)
  }
  const names = d.tags.map(x => x.name)
  t.lastChild.replaceChildren(...names.slice(0, 2).map(n => h('span.mini', n)), ...(names.length > 2 ? [h('span.mini', '+' + (names.length - 2))] : []))
}

// ---------- výběr ----------
function pick(i, range) {
  if (range && anchor >= 0) for (let j = Math.min(i, anchor); j <= Math.max(i, anchor); j++) selected.add(items[j][0])
  else { const id = items[i][0]; selected.has(id) ? selected.delete(id) : selected.add(id); anchor = i }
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
    el.replaceChildren(h('div.row', title, h('button.plain', { onclick: () => { selected.clear(); selectionChanged() } }, icon('x'), 'Zrušit výběr')), h('div.row', selPanel.form, selPanel.quick), h('div.row.scroll', selPanel.tags, selPanel.hints))
  }
  selPanel.title.textContent = plural(n, 'vybraná fotka', 'vybrané fotky', 'vybraných fotek')
  selPanel.update()
}

// ---------- přidávání štítků (stejné pro výběr i velkou fotku) ----------
function tagged(r) {
  if (r.n) toast(`Štítek „${r.name}“ přidán${r.n > 1 ? ` (${photosN(r.n)})` : ''}.`, undo)
  else if (r.name) toast(`Štítek „${r.name}“ už tu je.`)
}
const undo = guard(async () => { const r = await call('undo'); if (r.n) toast('Vráceno zpět.'); await changed() })
async function changed() { await refresh(); viewer?.panel.update() }

function tagPanel(ids, onAdd = () => {}) {
  const input = h('input', { placeholder: 'Třeba Babička', 'aria-label': 'Nový štítek', maxLength: 80, autocomplete: 'off', spellcheck: false })
  const add = guard(async name => {
    if (!name.trim()) return input.focus()
    const r = await call('add_tag', { ids: ids(), name })
    input.value = ''
    onAdd(r.name); tagged(r); await changed()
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
          h('button.yes', { title: 'Přidat tento štítek', onclick: guard(async () => { const r = await call('accept', { ids: ids(), key: x.key }); onAdd(r.name); tagged(r); await changed() }) }, icon(KIND_ICON[x.kind]), h('span', x.name + n(x)), icon('plus')),
          h('button', { 'aria-label': `Nenabízet ${x.name}`, title: 'Nenabízet', onclick: guard(async () => { await call('dismiss', { ids: ids(), key: x.key }); toast(`Návrh „${x.name}“ skryt.`, undo); await changed() }) }, icon('x')))))
        tags.hidden = !s.tags.length; hints.hidden = !s.suggestions.length
      }
      drawQuick(); panel.after?.(s)
    }
  }
  return panel
}

// ---------- velká fotka ----------
let viewer = null
function transition(from, change) {
  if (!document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches) return change()
  if (from) from.style.viewTransitionName = 'foto'
  const t = document.startViewTransition(() => { if (from) from.style.viewTransitionName = ''; change() })
  t.finished.finally(() => { document.querySelectorAll('.pic, #stage img').forEach(e => { e.style.viewTransitionName = '' }) })
  t.ready.catch(() => {})
}
const viewerPhoto = () => viewer.ids[viewer.at]
function openViewer(i) {
  const ids = allIds(), tile = tiles.get(ids[i])
  const stage = h('div', { id: 'stage' }), info = h('div', { id: 'info' })
  const panel = tagPanel(() => [viewerPhoto()], name => {
    if (!name) return
    stage.querySelector('.sticker')?.remove()
    const s = h('div.sticker', name); s.onanimationend = () => s.remove(); stage.append(s)
  })
  const hintTitle = h('h3', 'Hodí se některý?'), tagTitle = h('h3', 'Tato fotka má štítky'), quickTitle = h('h3', 'Naposledy použité')
  panel.after = s => { tagTitle.textContent = s.tags.length ? 'Tato fotka má štítky' : 'Tato fotka zatím nemá štítek'; hintTitle.hidden = !s.suggestions.length; quickTitle.hidden = panel.quick.hidden }
  const facts = h('div.facts')
  info.append(h('h2', 'Štítky'), panel.form, tagTitle, panel.tags, hintTitle, panel.hints, quickTitle, panel.quick, facts)
  viewer = { ids, at: i, panel, stage, facts }
  transition(tile?.firstChild, () => {
    $('viewer').replaceChildren(stage, info); $('viewer').hidden = false; document.body.classList.add('viewing')
    showPhoto(tile && !document.hidden)
  })
}
async function showPhoto(morph) {
  const { stage, facts, ids, at, panel } = viewer, id = ids[at]
  const btn = (bid, ic, label, to) => h('button.round', { id: bid, 'aria-label': label, title: label, disabled: to < 0 || to >= ids.length, onclick: () => move(to - at) }, icon(ic))
  const thumb = h('img', { alt: '' })
  if (morph) thumb.style.viewTransitionName = 'foto'
  stage.replaceChildren(thumb, h('button.plain', { id: 'back', onclick: closeViewer }, icon('back'), 'Zpět na fotky'), btn('prev', 'left', 'Předchozí fotka', at - 1), btn('next', 'right', 'Další fotka', at + 1))
  const known = details.get(id)
  if (known) thumb.src = foto('thumb', id, known.v)
  panel.update()
  const d = known ?? (await call('details', { ids: [id] }))[0]
  if (!viewer || viewerPhoto() !== id) return
  if (!d) { stage.append(h('div.msg', 'Tahle fotka už v počítači není.')); return }
  const load = () => {
    const img = h('img', { alt: d.name, src: foto('full', id, d.v) })
    img.decode().then(() => { if (viewer && viewerPhoto() === id) thumb.replaceWith(img) }).catch(() => { if (viewer && viewerPhoto() === id && !known) stage.append(h('div.msg', icon('photos'), 'Tenhle druh fotky tu neumím zobrazit.')) })
  }
  if (d.offline) { thumb.remove(); stage.append(h('div.msg', icon('cloud'), h('p', 'Fotka je uložená jen v cloudu. Zobrazení ji stáhne do počítače.'), h('button.primary', { onclick: e => { e.target.closest('.msg').remove(); stage.prepend(thumb); load() } }, 'Zobrazit'))) } else load()
  const date = new Date(d.sort * 1000).toLocaleDateString('cs', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' })
  facts.replaceChildren(
    h('div', icon('calendar'), d.taken ? date : `${date} (podle souboru)`), d.place && h('div', icon('pin'), d.place), h('div', icon('photos'), d.name),
    h('button.plain', { title: d.path, onclick: guard(() => call('reveal', { id })) }, icon('folder'), 'Ukázat ve složce'),
    h('button.plain', { onclick: () => hideFolder(d) }, icon('hide'), 'Nezobrazovat tuto složku'))
  for (const n of [at + 1, at - 1]) { const nd = details.get(ids[n]); if (nd && !nd.offline) new Image().src = foto('full', nd.id, nd.v) }
}
function move(by) {
  const to = viewer.at + by
  if (to < 0 || to >= viewer.ids.length) return
  viewer.at = to; viewer.panel.key = null
  showPhoto()
}
function closeViewer() {
  const id = viewerPhoto(), i = items.findIndex(r => r[0] === id)
  if (i >= 0) reveal(i)
  const img = viewer.stage.querySelector('img'), tile = tiles.get(id)
  transition(img, () => { $('viewer').hidden = true; document.body.classList.remove('viewing'); $('viewer').replaceChildren(); viewer = null; if (tile) { tile.firstChild.style.viewTransitionName = 'foto'; tile.focus({ preventScroll: true }) } })
}
function reveal(i) {
  const r = rows.find(r => i >= r.from && i < r.to), s = $('scroller')
  if (!r) return
  if (r.y < s.scrollTop) s.scrollTop = r.y - 60
  else if (r.y + r.h > s.scrollTop + s.clientHeight) s.scrollTop = r.y + r.h - s.clientHeight + 20
  draw()
}

// ---------- okna ----------
const foot = (...b) => h('div.foot', b)
function hideFolder(d) {
  const dir = d.path.slice(0, Math.max(d.path.lastIndexOf('/'), d.path.lastIndexOf('\\')))
  openDialog(h('h2', 'Nezobrazovat tuto složku?'), h('p', dir), h('p', 'Fotky z ní zmizí ze Šuplíku, v počítači ale zůstanou. Vrátit je můžete tlačítkem Složky.'),
    foot(h('button.second', { onclick: closeDialog }, 'Zpět'), h('button.primary', { onclick: guard(async () => { closeDialog(); await call('hide_folder', { id: d.id }); closeViewer(); toast('Složka už se nebude zobrazovat.') }) }, 'Nezobrazovat')))
}
function renameTag(t) {
  const input = h('input', { value: t.name, maxLength: 80, 'aria-label': 'Nový název' })
  openDialog(h('h2', 'Přejmenovat štítek'), h('p', 'Pokud už stejný štítek máte, oba se spojí v jeden.'), h('form.tagform', { onsubmit: guard(async e => { e.preventDefault(); closeDialog(); await call('rename_tag', { id: t.id, name: input.value }); await refresh() }) }, input, h('button.primary', 'Uložit')))
  input.select()
}
function deleteTag(t) {
  openDialog(h('h2', `Smazat štítek „${t.name}“?`), h('p', `Zmizí z ${t.n === 1 ? 'jedné fotky' : `${num(t.n)} fotek`}. Fotky samotné zůstanou. Tohle nejde vrátit zpět.`),
    foot(h('button.second', { onclick: closeDialog }, 'Nechat'), h('button.primary', { onclick: guard(async () => { closeDialog(); await call('delete_tag', { id: t.id }); await setFilter({}) }) }, 'Smazat štítek')))
}
const settings = guard(async () => {
  state = await call('state')
  const { progress } = await call('poll')
  const act = (cmd, args) => guard(async () => { await call(cmd, args); await settings(); refresh() })
  const list = (paths, cmd, label) => paths.map(p => h('div.item', icon('folder'), h('span', p), h('button.plain', { onclick: act(cmd, { path: p }) }, label)))
  const size = h('select', { 'aria-label': 'Nejmenší velikost' }, [[0, 'Zobrazovat všechno'], [20000, 'Vynechat ikonky (do 20 kB)'], [100000, 'Vynechat malé obrázky (do 100 kB)'], [500000, 'Jen větší fotky (nad 500 kB)']].map(([v, l]) => h('option', { value: v, selected: v === state.min_size }, l)))
  size.onchange = () => act('min_size', { n: Number(size.value) })()
  openDialog(h('h2', 'Kde hledám fotky'),
    h('div.item', icon('computer'), h('span', 'Celý počítač'), h(state.whole ? 'button.plain' : 'button.primary', { onclick: act('whole', { n: state.whole ? 0 : 1 }) }, state.whole ? 'Přestat hledat' : 'Prohledat')),
    list(state.folders, 'remove_folder', 'Odebrat'),
    h('button.second', { onclick: act('pick_folder') }, icon('plus'), 'Přidat složku'),
    state.excluded.length ? [h('h3', 'Složky, které nezobrazuji'), list(state.excluded, 'unhide_folder', 'Zobrazovat')] : [],
    h('h3', 'Malé obrázky'), size,
    h('h3', 'Aktuálnost'), h('p', 'Nové, přesunuté a smazané fotky poznám sám. Když se vám něco nezdá, projdu složky znovu.'),
    h('button.second', { onclick: guard(async () => { await call('rescan'); closeDialog(); toast('Procházím složky znovu…') }) }, 'Projít znovu'),
    progress.unreadable && state.configured ? h('p', `Do ${plural(progress.unreadable, 'složky', 'složek', 'složek')} mě počítač nepustil.` + (state.mac ? ' Povolit to můžete v Nastavení systému → Soukromí a zabezpečení → Přístup k celému disku.' : '')) : null,
    foot(h('button.primary', { onclick: closeDialog }, 'Hotovo')))
})
function help() {
  const q = (t, ...p) => h('details', h('summary', t), p.map(x => h('p', x)))
  const key = state.mac ? '⌘' : 'Ctrl'
  openDialog(h('h2', 'Nápověda'),
    h('button.primary.replay', { onclick: () => { closeDialog(); guide(true) } }, icon('play'), 'Pustit průvodce znovu'),
    h('button.second.replay', { onclick: () => { closeDialog(); setFilter({}).then(startTour) } }, icon('search'), 'Ukázat, kde co je'),
    q('Jak přidám štítek?', 'Klikněte na fotku, vpravo napište slovo a stiskněte Přidat.', 'Když chcete popsat víc fotek najednou, najeďte na ně a klikněte na kolečko v rohu. Dole se objeví lišta, kde štítek přidáte všem.'),
    q('Co jsou čárkované návrhy?', 'Štítky, které by se mohly hodit: název složky, místo a měsíc pořízení. Dokud návrh nepotvrdíte, nic se nepřidá.'),
    q('Stane se něco s mými fotkami?', 'Ne. Šuplík je jen ukazuje. Nepřesouvá je, nemaže, neupravuje a nikam je neposílá. Štítky si ukládá zvlášť, takže je v jiných programech neuvidíte.'),
    q('Fotka se tu neukazuje', 'Podívejte se tlačítkem Složky, jestli její složku prohledávám. Obrázky menší než 20 kB vynechávám, aby se sem nepletly ikonky.'),
    q('Přesunul jsem fotky jinam', 'To nevadí, štítky jim zůstanou. Fotky z odpojeného disku se vrátí, jakmile ho znovu připojíte.'),
    h('h3', 'Zkratky na klávesnici'),
    h('dl', [['← →', 'předchozí a další fotka'], ['1 – 9', 'přidat naposledy použitý štítek'], ['T', 'psát štítek'], [key + ' Z', 'vrátit poslední změnu štítků'], [key + ' F', 'hledat'], ['Esc', 'zavřít']].flatMap(([k, v]) => [h('dt', h('kbd', k)), h('dd', v)])),
    h('p', h('small', 'Názvy míst: GeoNames.org, licence CC BY 4.0.')),
    foot(h('button.second', { onclick: closeDialog }, 'Zavřít')))
}
function guide(replay) {
  startGuide(async tour => { await setFilter({}); if (tour) requestAnimationFrame(() => startTour()) }, replay)
}

// ---------- ovládání ----------
$('open-settings').onclick = settings
$('open-help').onclick = help
$('dialog').onclick = e => { if (e.target === $('dialog')) closeDialog() }
let typing
$('search').oninput = () => { clearTimeout(typing); typing = setTimeout(() => setFilter({ text: $('search').value }), 180) }
$('size').value = localStorage.size ?? 200
$('size').oninput = () => { localStorage.size = $('size').value; layout() }
let frame
$('scroller').onscroll = () => { frame ??= requestAnimationFrame(() => { frame = null; draw() }) }
new ResizeObserver(() => { if (state) layout() }).observe($('scroller'))

addEventListener('keydown', e => {
  if ($('dialog').open || !$('guide').hidden || !$('tour').hidden) return
  const panel = viewer?.panel ?? selPanel, inInput = e.target.matches('input:not([type=range])')
  if (cmdKey(e)) {
    const k = e.key.toLowerCase()
    if (k === 'f' && !viewer) { e.preventDefault(); $('search').select() }
    else if (k === 'z' && !inInput) { e.preventDefault(); undo() }
    else if (k === 'a' && !inInput && !viewer) { e.preventDefault(); allIds().forEach(i => selected.add(i)); selectionChanged() }
    return
  }
  if (e.key === 'Escape') {
    if (inInput && e.target.value) { e.target.value = ''; e.target.dispatchEvent(new Event('input')) }
    else if (viewer) closeViewer()
    else if (selected.size) { selected.clear(); selectionChanged() }
    return
  }
  if (inInput && !(viewer && !e.target.value && e.key.startsWith('Arrow'))) return
  if (panel && /^[1-9]$/.test(e.key)) { const n = panel.quickNames[e.key - 1]; if (n) panel.add(n); return }
  if (panel && e.key.toLowerCase() === 't') { e.preventDefault(); panel.input.focus(); return }
  const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols }[e.key]
  if (viewer) { if (step && Math.abs(step) === 1) { e.preventDefault(); move(step) } return }
  if (step && e.target.closest('.tile, body') && !e.target.closest('#side, #top, #selection')) {
    e.preventDefault()
    focusAt = focusAt < 0 ? 0 : Math.max(0, Math.min(items.length - 1, focusAt + step))
    if (!items.length) return
    reveal(focusAt); tiles.get(items[focusAt][0])?.focus({ preventScroll: true })
  } else if (e.target.classList?.contains('tile')) {
    if (e.key === 'Enter') openViewer(e.target.index)
    else if (e.key === ' ') { e.preventDefault(); pick(e.target.index, e.shiftKey) }
  }
})
addEventListener('contextmenu', e => { if (!e.target.matches('input')) e.preventDefault() })

await refresh()
if (!state.onboarded) guide(false)
poll()
