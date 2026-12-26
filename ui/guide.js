// First-run guide and tour. As soon as the first photos are found, they replace the drawn ones.
import { $, call, foto, h, icon, num } from './lib.js'
import { mediaN } from './video.js'

const ART = [['#8ecbe8', '#3f8f6d'], ['#f6b73c', '#e2703a'], ['#c9b6e4', '#6a5a9e'], ['#f3c6c0', '#b3566b'], ['#bfe0b0', '#3b7a57']]
let own = []
async function loadOwn() {
  if (own.length >= 12) return
  const ids = (await call('list', {})).filter(r => !r[2]).map(r => r[0]) // a video may have no still
  const pick = Array.from({ length: Math.min(12, ids.length) }, (_, i) => ids[Math.floor(i * ids.length / 12)])
  own = pick.length ? (await call('details', { ids: [...new Set(pick)] })).filter(p => !p.offline) : []
}
function picture(i) {
  const [a, b] = ART[i % ART.length]
  const drawn = () => h('div', { css: { background: `linear-gradient(${a} 55%, ${b} 55%)` } })
  if (!own.length) return drawn()
  const p = own[i % own.length]
  const img = h('img', { alt: '', src: foto('thumb', p.id, p.v) })
  img.onerror = () => img.replaceWith(drawn())
  return img
}
const photo = (i, css) => h('div.photo', { css }, picture(i))

let step, replay, stop, onDone
export async function startGuide(done, isReplay) {
  replay = isReplay; onDone = done; own = [] // since the last time a photo may have been turned or deleted
  await loadOwn().catch(() => {})
  $('guide').hidden = false
  show(replay ? ['hello', 'tags', 'end'] : ['hello', 'where', 'finding', 'tags', 'end'], 0)
}
async function finish(tour) {
  stop?.()
  $('guide').hidden = true
  if (!replay) await call('onboarded')
  onDone(tour)
}
function show(steps, i) {
  stop?.(); stop = null
  step = steps[i]
  const next = () => show(steps, i + 1)
  const dots = h('div.dots', { 'aria-label': `Krok ${i + 1} z ${steps.length}` }, steps.map((_, j) => h(j === i ? 'i.on' : 'i')))
  const card = h('div.card', ...SCREENS[step](next), dots)
  if (replay) card.append(h('button.plain', { onclick: () => finish(false) }, 'Zavřít průvodce'))
  $('guide').replaceChildren(card)
  const first = card.querySelector('.wiggle') ?? card.querySelector('.primary, .choice')
  first?.focus({ preventScroll: true })
}
const go = (text, f) => h('div.go', h('button.primary', { onclick: f }, text))

const SCREENS = {
  hello: next => [
    h('div.scene.peek', [[-92, -11], [92, 10], [-36, -4], [40, 5]].map(([x, r], i) => photo(i, { '--x': x + 'px', '--r': r + 'deg', '--d': .15 + i * .12 + 's' })), h('div.box', { 'data-label': 'Šuplík' })),
    h('h2', 'Všechny vaše fotky v jednom šuplíku'),
    h('p', 'Šuplík najde fotky a videa, které máte v počítači, a pomůže vám si je popsat, abyste je příště hned našli.'),
    go(replay ? 'Pokračovat' : 'Začít', next)
  ],
  where: next => {
    const choose = async (cmd, args) => { if (await call(cmd, args) !== false) next() }
    return [
      h('h2', 'Kde mám fotky a videa hledat?'),
      h('div.choices',
        h('button.choice', { onclick: () => choose('whole', { n: 1 }) }, icon('computer'), h('b', 'V celém počítači'), h('span', 'Nejjednodušší volba. Projdu i připojené disky.')),
        h('button.choice', { onclick: () => choose('pick_folder') }, icon('folder'), h('b', 'Jen v jedné složce'), h('span', 'Vyberete ji v dalším okně. Další můžete přidat později.'))),
      h('div.safe', icon('shield'), h('span', 'Vaše fotky a videa zůstanou, kde jsou. Hledání nic nepřesune, nesmaže ani nepošle na internet.'))
    ]
  },
  finding: next => {
    const box = h('div.box', { 'data-label': '0' }), scene = h('div.scene.drop', box)
    const wait = h('p', 'Nemusíte čekat, hledání poběží dál samo.'), title = h('h2', 'Hledám vaše fotky a videa…'), text = h('p', 'Pokud se počítač zeptá, jestli smím do některé složky, povolte to prosím.')
    let i = 0
    const timer = setInterval(async () => {
      const { progress } = await call('poll').catch(() => ({ progress: {} }))
      if (progress.found) box.setAttribute('data-label', num(progress.found))
      await loadOwn().catch(() => {})
      if (own.length && (progress.scanning || i < own.length)) {
        const p = photo(i, { '--x': (i * 47 % 120 - 60) + 'px', '--r': (i * 31 % 40 - 20) + 'deg' }); i++
        p.onanimationend = () => { p.remove(); box.classList.remove('bump'); void box.offsetWidth; box.classList.add('bump') }
        scene.prepend(p)
      }
      if (progress.finished && !progress.scanning) {
        wait.style.visibility = 'hidden'
        title.textContent = progress.found ? 'Mám je!' : 'Zatím jsem nic nenašel'
        // Not the running count: that one includes the short videos of live photos.
        const { overview: o } = progress.found ? await call('state') : {}
        text.textContent = o ? `V šuplíku: ${mediaN(o.total - o.videos, o.videos)}.` : 'Později můžete přidat jinou složku tlačítkem Složky nahoře.'
      }
    }, 650)
    stop = () => clearInterval(timer)
    return [scene, title, text, go('Pokračovat', next), wait]
  },
  tags: next => {
    const p = own.find(p => p.suggestions.length), name = p?.suggestions[0].name ?? 'Dovolená'
    const i = p ? own.indexOf(p) : 0
    const demo = h('div.demo', photo(i, {})), more = go('Pokračovat', next)
    const title = h('h2', 'Popište fotky štítkem'), text = h('p', 'Štítek je jako nálepka s nápisem. Šuplík vám je sám navrhuje podle složky, místa a data. Zkuste na jeden kliknout:')
    const chip = h('button.chip.hint.wiggle', { onclick: () => {
      demo.append(h('div.sticker', name)); chip.remove()
      title.textContent = 'Přesně tak!'
      text.textContent = 'Fotku teď najdete, když do hledání napíšete tohle slovo. Tohle bylo jen na zkoušku, nic se neuložilo.'
      more.firstChild.focus()
    } }, icon('plus'), h('span', name))
    return [demo, title, text, chip, more]
  },
  end: () => [
    h('div.scene.peek', [[-70, -8], [70, 9], [0, 1]].map(([x, r], i) => photo(i + 4, { '--x': x + 'px', '--r': r + 'deg', '--d': i * .1 + 's' })), h('div.box', { 'data-label': 'Hotovo' })),
    h('h2', 'To je všechno'),
    h('p', 'Ještě vám můžu ukázat, kde co v aplikaci je. Průvodce si kdykoli pustíte znovu v Nápovědě.'),
    h('div.go', h('button.primary', { onclick: () => finish(true) }, 'Ukázat, kde co je'), h('button.second', { onclick: () => finish(false) }, 'Rovnou k fotkám'))
  ]
}

const STOPS = [
  ['#searchbox', 'Hledání', 'Napište třeba „moře“ nebo „Praha“. Háčky a čárky řešit nemusíte.'],
  ['#side', 'Štítky a návrhy', 'Kliknutím ukážete jen to, co má daný štítek. Čárkovaně jsou návrhy, které čekají na potvrzení.'],
  ['.tile', 'Fotky a videa', 'Kliknutím fotku zvětšíte a video otevřete. Kolečkem v rohu jich vyberete víc a popíšete je najednou.'],
  ['#mode', 'Fotky, nebo mapa', 'Přepněte na mapu a uvidíte, kde fotky a videa vznikly. Kliknutím na místo ukážete, co je odtud.'],
  ['#rail', 'Časová osa', 'Klikněte na rok a hned jste u starších snímků. Můžete po ní i táhnout myší.'],
  ['#open-help', 'Nápověda', 'Když si nebudete vědět rady, klikněte sem. Najdete tu i celého průvodce.']
]
export function startTour() {
  const stops = STOPS.filter(s => document.querySelector(s[0])?.offsetParent)
  const hole = h('div', { id: 'hole' }), card = h('div', { id: 'tourcard' }), t = $('tour')
  t.replaceChildren(hole, card); t.hidden = false
  const end = () => { t.hidden = true; removeEventListener('keydown', key, true); removeEventListener('resize', place) }
  let i = 0
  const place = () => {
    const r = document.querySelector(stops[i][0])?.getBoundingClientRect()
    if (!r) return
    const top = Math.max(r.top - 6, 4), height = Math.min(r.height + 12, innerHeight - top - 6)
    Object.assign(hole.style, { left: r.left - 6 + 'px', top: top + 'px', width: r.width + 12 + 'px', height: height + 'px' })
    const right = r.right + 24 + 340 < innerWidth && r.height > 100, left = !right && r.height > 300
    card.style.left = (right ? r.right + 24 : left ? r.left - 370 : Math.max(12, Math.min(r.left, innerWidth - 356))) + 'px'
    card.style.top = (right || left ? Math.min(top + 20, innerHeight - 240) : r.bottom + 22) + 'px'
  }
  const go = n => {
    if (n >= stops.length) return end()
    i = Math.max(0, n)
    const last = i === stops.length - 1
    card.replaceChildren(h('h3', stops[i][1]), h('p', stops[i][2]), h('div', h('small', `${i + 1} z ${stops.length}`), h('button.primary', { onclick: () => go(i + 1) }, last ? 'Rozumím' : 'Další')))
    place()
    card.querySelector('button').focus({ preventScroll: true })
  }
  const key = e => {
    e.stopPropagation()
    if (e.key === 'Escape') end()
    else if (e.key === 'ArrowRight') go(i + 1)
    else if (e.key === 'ArrowLeft') go(i - 1)
  }
  addEventListener('keydown', key, true); addEventListener('resize', place)
  go(0)
}
