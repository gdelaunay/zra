// Rendu fenêtré du fil de thread : seules les entrées proches du viewport
// restent montées, le reste n'existe pas au DOM — sa hauteur vit dans des
// spacers. Zed virtualise pareil (GPUI `ListState`, overdraw fixe 2048 px dans
// `conversation_view.rs`, ancrage du scroll sur les items remesurés) ; ici la
// marge est en hauteurs d'écran, plus généreuse, et sous `threshold` entrées
// on ne virtualise pas du tout : un fil courant garde le rendu historique,
// sans spacer ni couche supplémentaire. Les données ne bougent pas — c'est du
// rendu, pas du chargement : rien à renégocier avec le daemon.

import { h } from './dom.js'

/**
 * @param {{
 *   container: HTMLElement,                  // reçoit les entrées (et les spacers)
 *   scroller?: HTMLElement,                  // le conteneur qui défile (défaut : container)
 *   render:(entry:object)=>HTMLElement,      // une entrée → son nœud .entry-wrap
 *   estimate:(entry:object)=>number,        // hauteur d'une entrée jamais mesurée (px)
 *   threshold?:number,                      // en dessous : tout monté, pas de virtualisation
 *   overdraw?:number,                       // marge en hauteurs d'écran de part et d'autre
 *   pin?:number,                            // dernières entrées toujours montées (streaming)
 *   measure?:(node:HTMLElement)=>number,    // hauteur réelle (défaut offsetHeight)
 * }}
 */
export function createFeed({ container, scroller, render, estimate = () => 140, threshold = 60, overdraw = 2, pin = 2, measure = (n) => n.offsetHeight }) {
  const wrap = container
  const scroll = scroller ?? container
  /** @type {{ entry:object, node:HTMLElement|null, h:number }[]} */
  const slots = []
  const byId = new Map()
  /** Hauteurs mesurées : survivent au démontage (spacer exact) et à un
   * setAll (re-render complet du fil), tant que l'objet entrée vit. */
  const hCache = new Map()
  /** Entrées épinglées à la demande (carte de permission en attente) :
   * montées même hors fenêtre, jusqu'à `unpin`. */
  const pins = new Set()
  /** Pool de spacers, réutilisés d'un rebuild à l'autre. */
  const spacers = []
  /** Signature de la fenêtre montée — inchangée, apply() ne touche au DOM. */
  let sig = null
  let queued = false

  const est = (entry) => hCache.get(entry) ?? estimate(entry)

  function spacerAt(i, px) {
    let sp = spacers[i]
    if (!sp) spacers[i] = sp = h('div.entry--ph')
    sp.style.height = `${Math.max(0, px)}px`
    return sp
  }

  /** Position du pixel `at` dans les slots : { i, off } — l'ancre du scroll. */
  function locate(at) {
    let y = 0
    for (let i = 0; i < slots.length; i++) {
      const hh = slots[i].h
      if (at < y + hh || i === slots.length - 1) return { i, off: Math.max(0, at - y) }
      y += hh
    }
    return { i: slots.length - 1, off: 0 }
  }

  /** Cumul des hauteurs jusqu'au slot `i` exclu (hauteurs courantes). */
  function cum(i) {
    let y = 0
    for (let k = 0; k < i && k < slots.length; k++) y += slots[k].h
    return y
  }

  function apply() {
    if (!slots.length) { wrap.replaceChildren(); sig = null; return }
    // Pas de géométrie (DOM headless) ou fil courant : tout monté, comme avant.
    const vh = scroll.clientHeight
    if (slots.length <= threshold || !vh) {
      if (sig === 'all') return
      for (const s of slots) if (!s.node) s.node = render(s.entry)
      wrap.replaceChildren(...slots.map((s) => s.node))
      // Mesures réelles pendant que tout est attaché : sans ça, les estimations
      // survivraient au passage en mode virtuel et le bas réel (celui du
      // navigateur) ne correspondrait plus au bas cumulé des hauteurs.
      for (const s of slots) {
        if (hCache.has(s.entry)) continue
        const real = measure(s.node)
        if (real) { s.h = real; hCache.set(s.entry, real) }
      }
      sig = 'all'
      return
    }
    const top = scroll.scrollTop
    const lo = top - overdraw * vh
    const hi = top + (1 + overdraw) * vh
    // Fenêtre visible selon les hauteurs courantes (mesurées ou estimées).
    let y = 0, i0 = slots.length, i1 = -1
    for (let i = 0; i < slots.length; i++) {
      const end = y + slots[i].h
      if (end > lo && y < hi) { if (i < i0) i0 = i; i1 = i }
      y = end
    }
    // Hauteurs nulles partout (tests) : montrer la fin plutôt que rien.
    if (i1 < 0) { i0 = slots.length - 1; i1 = i0 }
    // Les dernières entrées restent montées : le streaming y écrit et le
    // tail-following les garde à l'écran, même remonté dans l'historique.
    const pFrom = Math.max(0, slots.length - pin)
    const inside = (i) => (i >= i0 && i <= i1) || i >= pFrom || pins.has(slots[i].entry.id)
    const nextSig = `${i0},${i1},${slots.length},${[...pins].sort().join('+')}`
    if (nextSig === sig) return
    sig = nextSig
    // Ancre : ce que l'utilisateur voit en haut du viewport (slot + offset),
    // avant toute modification — le rebuild y revient après, même si les
    // hauteurs estimées laissent place aux mesures réelles.
    const anchor = locate(top)
    // Le bas selon le DOM réel (padding du feed compris) ; cumul des hauteurs
    // en repli quand il n'y a pas de layout (DOM headless).
    const bottom = scroll.scrollHeight || cum(slots.length)
    const atBottom = top + vh >= bottom - 2
    // Démontés : mesurés pendant qu'ils sont encore attachés (layout vivant),
    // puis libérés — leur hauteur vit désormais dans les spacers.
    let heightsChanged = false
    slots.forEach((s, i) => {
      if (inside(i) || !s.node) return
      const real = measure(s.node)
      if (real && real !== s.h) { s.h = real; hCache.set(s.entry, real); heightsChanged = true }
      s.node = null
    })
    // Runs montés (plages contiguës), spacers entre elles et sur les flancs.
    const kids = []
    let sp = 0, prevEnd = -1, sum = 0
    const flushSpacer = (px) => { if (px > 0) kids.push(spacerAt(sp++, px)) }
    for (let i = 0; i < slots.length; i++) {
      if (!inside(i)) { sum += slots[i].h; continue }
      // Début de run (première, ou après un interstice) : spacer de ce qui précède.
      if (prevEnd === -1 || i > prevEnd + 1) { flushSpacer(sum); sum = 0 }
      const s = slots[i]
      if (!s.node) s.node = render(s.entry)
      kids.push(s.node)
      prevEnd = i
    }
    for (let i = prevEnd + 1; i < slots.length; i++) sum += slots[i].h
    flushSpacer(sum)
    wrap.replaceChildren(...kids)
    // Fraîchement montés : mesure réelle (une seule passe, pas d'écriture DOM
    // entre les lectures) — les estimations cèdent la place au réel.
    for (const s of slots) {
      if (!s.node || hCache.has(s.entry)) continue
      const real = measure(s.node)
      if (real) { s.h = real; hCache.set(s.entry, real); heightsChanged = true }
    }
    if (heightsChanged) {
      if (atBottom) scroll.scrollTop = Math.max(0, (scroll.scrollHeight || cum(slots.length)) - vh)
      else {
        const { i, off } = anchor
        const top2 = cum(i) + Math.min(off, slots[i]?.h ?? 0)
        if (top2 !== top) scroll.scrollTop = top2
      }
    }
  }

  function relayout() {
    if (queued) return
    queued = true
    requestAnimationFrame(() => { queued = false; apply() })
  }

  return {
    /** Reconstruction complète (paintAll) : slots neufs, fenêtre remontée. */
    setAll(entries) {
      slots.length = 0
      byId.clear()
      // Les entrées reparties (objets neufs d'un re-render) n'ont plus de slot :
      // leurs hauteurs mesurées ne serviraient plus qu'à les garder en vie.
      const alive = new Set(entries)
      for (const k of hCache.keys()) if (!alive.has(k)) hCache.delete(k)
      for (const entry of entries) {
        const slot = { entry, node: null, h: est(entry) }
        slots.push(slot)
        byId.set(entry.id, slot)
      }
      sig = null
      apply()
    },
    /** Nouvelle entrée en fin de fil : montée d'office (la fin est chaude —
     * streaming, tail-following), relayout la démontera si la fenêtre de
     * l'utilisateur est ailleurs. */
    append(entry, node) {
      const slot = { entry, node: node ?? null, h: est(entry) }
      if (slot.node) hCache.delete(entry)
      slots.push(slot)
      byId.set(entry.id, slot)
      sig = null
      apply()
    },
    remove(id) {
      const slot = byId.get(id)
      if (!slot) return
      slots.splice(slots.indexOf(slot), 1)
      byId.delete(id)
      pins.delete(id)
      sig = null
      apply()
    },
    /** Nœud monté, ou null si l'entrée est hors fenêtre. */
    mounted(id) { return byId.get(id)?.node ?? null },
    /** L’entrée existe dans le fil (montée ou non). */
    has(id) { return byId.has(id) },
    /** Monte l'entrée à la demande et la renvoie ; elle reste épinglée
     * jusqu'à `unpin` — un saut vers elle ne doit pas la redémonter. */
    ensure(id) {
      const slot = byId.get(id)
      if (!slot) return null
      if (!slot.node) { pins.add(id); sig = null; apply() }
      return slot.node
    },
    pin(id) { if (byId.has(id) && !pins.has(id)) { pins.add(id); sig = null; apply() } },
    unpin(id) { if (pins.delete(id)) { sig = null; apply() } },
    /** Re-render d'une entrée montée, en place. */
    replace(id, node) {
      const slot = byId.get(id)
      if (!slot?.node) return
      slot.node.replaceWith(node)
      slot.node = node
      // La hauteur peut avoir changé (permission arrivant dans un tool call…) :
      // la mesure est refaite, l'estimation ne survivrait pas au prochain apply.
      hCache.delete(slot.entry)
      const real = measure(node)
      if (real) { slot.h = real; hCache.set(slot.entry, real) } else slot.h = estimate(slot.entry)
      sig = null
      relayout()
    },
    /** Relayout immédiat (tests, sauts programmatiques). */
    sync: apply,
    /** Planifié sur la prochaine frame (événements scroll, lots de timeline). */
    relayout,
    /** Largeur changée (rotation, resize) : les hauteurs mesurées ne valent
     * plus ; les slots démontés repartent des estimations. */
    resetHeights() {
      hCache.clear()
      for (const s of slots) if (!s.node) s.h = estimate(s.entry)
      sig = null
      relayout()
    },
    get count() { return slots.length },
  }
}
