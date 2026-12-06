// Le fil virtuel (`js/vfeed.js`) : fenêtre montée, spacers entre zones, pin du
// stream, ancrage du scroll quand l'estimation laisse place à la mesure. La
// géométrie est entièrement maquée (measure par dataset, scroller à
// scrollTop/clientHeight pilotés) — jsdom n'a pas de layout.

import { test, after } from 'node:test'
import assert from 'node:assert/strict'
import { JSDOM } from 'jsdom'

const dom = new JSDOM('<!doctype html><html><body><div id="app"></div></body></html>', {
  url: 'http://localhost/',
})
const win = dom.window
for (const k of ['window', 'document', 'Node', 'HTMLElement', 'Event']) {
  Object.defineProperty(globalThis, k, { value: win[k], configurable: true, writable: true })
}
// rAF en file pilotée à la main : les tests ne dépendent pas d'une vraie frame.
let frames = []
globalThis.requestAnimationFrame = (fn) => { frames.push(fn); return frames.length }
after(() => { dom.window.close() })

const { h } = await import('../js/dom.js')
const { createFeed } = await import('../js/vfeed.js')

const runFrames = () => { const due = frames; frames = []; for (const fn of due) fn() }

/** Scroller factice : scrollTop pilotable, clientHeight fixe. */
function fakeScroller(vh) {
  const el = h('div.scroll')
  let top = 0
  Object.defineProperty(el, 'clientHeight', { value: vh, configurable: true })
  Object.defineProperty(el, 'scrollTop', { get: () => top, set: (v) => { top = v }, configurable: true })
  return el
}

/** Entrées d'essai : hauteur réelle (measure) et estimation distinctes. */
const entries = (n, h = 100, est = 150) => Array.from({ length: n }, (_, i) => ({ id: `e${i}`, h, est }))

function makeVf({ vh = 600, threshold = 5, overdraw = 1, pin = 2 } = {}, list = entries(10)) {
  const wrap = h('div.entries')
  const scroller = fakeScroller(vh)
  const vf = createFeed({
    container: wrap, scroller,
    render: (e) => h(`div.entry.${e.id}`, { dataset: { h: e.h } }),
    estimate: (e) => e.est,
    measure: (node) => Number(node.dataset.h),
    threshold, overdraw, pin,
  })
  return { vf, wrap, scroller, list }
}

const mountedIds = (wrap) => [...wrap.querySelectorAll('.entry')].map((n) => n.className.replace('entry ', ''))
const spacers = (wrap) => [...wrap.children].filter((n) => n.classList.contains('entry--ph') && n.style.height && n.style.height !== '0px')

test('sous le seuil : tout monté, pas de spacers, comportement historique', () => {
  const { vf, wrap, list } = makeVf({ threshold: 5 }, entries(4))
  vf.setAll(list)
  assert.deepEqual(mountedIds(wrap), ['e0', 'e1', 'e2', 'e3'])
  assert.ok(!wrap.querySelector('.entry--ph'), 'aucun spacer')
  assert.equal(vf.count, 4)
  assert.ok(vf.mounted('e2'))
})

test('au-delà du seuil : fenêtre + marge montées, interstice en spacer, pin en fin', () => {
  const { vf, wrap, list } = makeVf({ threshold: 5, overdraw: 1, pin: 2 }, entries(20, 100, 150))
  vf.setAll(list)
  // viewport 600 + marge 600 : e0..e7 (est. 150) ; pin : e18, e19.
  assert.deepEqual(mountedIds(wrap), ['e0', 'e1', 'e2', 'e3', 'e4', 'e5', 'e6', 'e7', 'e18', 'e19'])
  // e8..e17 (10 × 150) en un spacer entre la fenêtre et le pin.
  assert.deepEqual(spacers(wrap).map((s) => s.style.height), ['1500px'])
})

test('pin : les dernières entrées restent montées même en haut du fil', () => {
  const { vf, wrap, list } = makeVf({ threshold: 5, overdraw: 0, pin: 2 }, entries(40, 100, 100))
  vf.setAll(list)
  assert.deepEqual(mountedIds(wrap), ['e0', 'e1', 'e2', 'e3', 'e4', 'e5', 'e38', 'e39'])
})

test('défilement : la fenêtre suit, les spacers prennent les hauteurs mesurées', () => {
  const { vf, wrap, scroller, list } = makeVf({ threshold: 5, overdraw: 0, pin: 2 }, entries(20, 100, 300))
  vf.setAll(list)
  // setAll@0 : e0, e1 (est. 300 → mesurées 100) + pin e18, e19.
  assert.deepEqual(mountedIds(wrap), ['e0', 'e1', 'e18', 'e19'])
  // scrollTop 1900 : fenêtre [e7..e9] + pin ; flanc haut = e0,e1 mesurées
  // (200) + e2..e6 estimées (1500) ; flanc bas = e10..e17 estimées (2400).
  scroller.scrollTop = 1900
  vf.sync()
  assert.deepEqual(mountedIds(wrap), ['e7', 'e8', 'e9', 'e18', 'e19'])
  assert.deepEqual(spacers(wrap).map((s) => s.style.height), ['1700px', '2400px'])
})

test('ancrage : le contenu vu ne saute pas quand la mesure remplace l’estimation', () => {
  const { vf, wrap, scroller, list } = makeVf({ threshold: 5, overdraw: 1, pin: 2 }, entries(20, 100, 300))
  vf.setAll(list)
  // Fenêtre de départ [e0..e3] + pin, toutes mesurées 100.
  scroller.scrollTop = 1900
  vf.sync()
  // Fenêtre [e7..e12] : e7..e12 fraîchement montées passent de 300 (est.) à
  // 100 (mesuré) — le scroll est recalé pour que le haut du viewport (e9,
  // offset 0) reste au même endroit du contenu.
  assert.ok(vf.mounted('e9'))
  assert.equal(scroller.scrollTop, 1500, 'ancre e9 conservée après remesure')
})

test('append : montée en fin de fil, la fenêtre glisse sans la démonter d’office', () => {
  const { vf, wrap, scroller } = makeVf({ threshold: 3, overdraw: 0, pin: 2 }, entries(10, 100, 100))
  scroller.scrollTop = 0
  vf.setAll(entries(10, 100, 100))
  assert.deepEqual(mountedIds(wrap), ['e0', 'e1', 'e2', 'e3', 'e4', 'e5', 'e8', 'e9'])
  const e10 = { id: 'e10', h: 100, est: 100 }
  vf.append(e10)
  assert.deepEqual(mountedIds(wrap), ['e0', 'e1', 'e2', 'e3', 'e4', 'e5', 'e9', 'e10'], 'e10 montée, e8 cède la place au pin')
  assert.deepEqual(spacers(wrap).map((s) => s.style.height), ['300px'], 'interstice e6..e8')
})

test('remove : disparition, retour sous le seuil = tout remonté sans spacers', () => {
  const { vf, wrap, scroller } = makeVf({ threshold: 5, overdraw: 0, pin: 2 }, entries(8, 100, 300))
  scroller.scrollTop = 0
  vf.setAll(entries(8, 100, 300))
  assert.ok(spacers(wrap).length, 'virtuel au-delà du seuil')
  for (let i = 0; i < 3; i++) vf.remove(`e${i}`)
  assert.deepEqual(mountedIds(wrap), ['e3', 'e4', 'e5', 'e6', 'e7'])
  assert.ok(!wrap.querySelector('.entry--ph'), 'sous le seuil : plus de spacers')
})

test('ensure : monte à la demande et épingle (le saut ne la redémontera pas) ; unpin relâche', () => {
  const { vf, wrap, scroller } = makeVf({ threshold: 5, overdraw: 0, pin: 2 }, entries(20, 100, 100))
  scroller.scrollTop = 0
  vf.setAll(entries(20, 100, 100))
  assert.ok(!vf.mounted('e15'))
  assert.ok(vf.ensure('e15'), 'montée à la demande')
  assert.ok(vf.mounted('e15'), 'épinglée')
  vf.unpin('e15')
  assert.ok(!vf.mounted('e15'), 'relâchée hors fenêtre')
  assert.equal(vf.ensure('introuvable'), null)
})

test('pin/unpin : carte hors fenêtre montée sur demande (permission en attente)', () => {
  const { vf, wrap, scroller } = makeVf({ threshold: 5, overdraw: 0, pin: 2 }, entries(20, 100, 100))
  scroller.scrollTop = 0
  vf.setAll(entries(20, 100, 100))
  vf.pin('e10')
  assert.ok(vf.mounted('e10'), 'épinglée même hors fenêtre')
  vf.unpin('e10')
  assert.ok(!vf.mounted('e10'))
})

test('replace : re-render en place, position préservée', () => {
  const { vf, wrap, list } = makeVf({ threshold: 99 }, entries(3, 100, 100))
  vf.setAll(list)
  const fresh = h('div.entry.e1.new', { dataset: { h: 100 } })
  vf.replace('e1', fresh)
  assert.equal(wrap.children[1], fresh, 'même position')
  assert.ok(vf.mounted('e1'))
})

test('hauteurs mesurées : elles survivent au démontage et à un setAll (mêmes objets entrée)', () => {
  // Seules e0/e1 sont mal estimées (300 au lieu de 100) : la mesure ne change
  // aucune autre hauteur, pas de recalage d’ancre — on isole le cache.
  const list = entries(6, 100, 100)
  list[0].est = 300
  list[1].est = 300
  const { vf, wrap, scroller } = makeVf({ threshold: 3, overdraw: 0, pin: 1 }, list)
  scroller.scrollTop = 0
  vf.setAll(list) // e0, e1 montées et mesurées (100)
  scroller.scrollTop = 600
  vf.sync() // fenêtre [e5] : flanc haut = e0,e1 mesurées (200) + e2..e4 (300)
  assert.deepEqual(spacers(wrap).map((s) => s.style.height), ['500px'])
  vf.setAll(list) // re-render complet, mêmes objets : le cache des mesures tient
  assert.deepEqual(spacers(wrap).map((s) => s.style.height), ['500px'], 'les mesures survivent au setAll')
})

test('resetHeights : la largeur a changé, les slots démontés repartent des estimations', () => {
  const { vf, wrap, scroller } = makeVf({ threshold: 5, overdraw: 0, pin: 2 }, entries(20, 100, 300))
  const list = entries(20, 100, 300)
  scroller.scrollTop = 0
  vf.setAll(list)
  scroller.scrollTop = 1900
  vf.sync()
  assert.deepEqual(spacers(wrap).map((s) => s.style.height), ['1700px', '2400px'], 'e0,e1 mesurées (200) + e2..e6 estimées (1500) ; bas e10..e17 (2400)')
  vf.resetHeights()
  vf.sync()
  // e0..e5 démontées repartent à 300 : la fenêtre glisse d'un cran (e6
  // remonte dans le champ), flanc haut = 6 × 300.
  assert.deepEqual(spacers(wrap).map((s) => s.style.height), ['1800px', '2400px'])
})

test('relayout : coalescé sur rAF, no-op si la fenêtre ne bouge pas', () => {
  const { vf, wrap, scroller, list } = makeVf({ threshold: 5, overdraw: 1, pin: 2 }, entries(20, 100, 100))
  vf.setAll(list)
  const before = [...wrap.children]
  frames = [] // rAF en file : repart propre, sans reste d'un test précédent
  vf.relayout()
  vf.relayout()
  assert.equal(frames.length, 1, 'une seule frame planifiée')
  runFrames()
  assert.deepEqual([...wrap.children], before, 'fenêtre inchangée : aucun remontage')
})
