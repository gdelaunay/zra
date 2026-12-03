// État global de la PWA : postes, threads, timelines.
//
// Le store ne connaît que le protocole ZRA du §7. Il ne réinterprète jamais
// `acp_event.update` : il le passe à la Timeline, qui le passe au rendu.

import { emitter } from './dom.js'
import { DaemonLink } from './link.js'
import { Timeline, blocksText, blockText } from './acp.js'
import { parseMentionLinks, uriName } from './mentions.js'
import { noteRegistryIcons } from './icons.js'
import { playTurnEnd } from './sound.js'
import { settings, originMachine, tokenFor, setToken, withUrl, machineUrl } from './settings.js'
import { tr } from './i18n.js'

const e = emitter()
export const on = e.on
const emit = e.emit

/** @typedef {{id:string,url:string,label:string,implicit?:boolean}} MachineCfg */

export const state = {
  /** @type {Map<string, object>} */
  machines: new Map(),
  /** @type {Map<string, object>} clé `${machineId}/${threadId}` */
  threadStates: new Map(),
  /** @type {Map<string, Timeline>} */
  timelines: new Map(),
  /** @type {Map<string, object>} créations de thread en cours, par poste (écran `#/new/<poste>`). */
  creations: new Map(),
  mock: false,
}

export const key = (machineId, threadId) => `${machineId}/${threadId}`
export const splitKey = (k) => {
  const i = k.indexOf('/')
  return { machineId: k.slice(0, i), threadId: k.slice(i + 1) }
}

/**
 * Threads montrés dans la liste, comme le sidebar de Zed : ni brouillon (sans
 * session, sauf rattaché par ZRA), ni thread de l'agent natif de Zed (sans
 * agent, contenu illisible par ACP), ni projet distant (SSH, WSL), ni thread
 * sans dossier.
 */
export const listed = (t) => Boolean(t.sessionId && t.agentId && !t.remote && t.folderPaths?.length)

let MockLink = null

/** `mock` : la classe `MockLink`, chargée à la demande par l'appelant (hors production). */
export function init({ mock = null } = {}) {
  MockLink = mock
  state.mock = Boolean(mock)
  const configs = mock
    ? mock.configs ?? [
        { id: 'mock-desk', url: 'mock://desk', target: 'mock://desk', label: 'DESK-ZED' },
        { id: 'mock-laptop', url: 'mock://laptop', target: 'mock://laptop', label: 'LAPTOP-ZED' },
      ]
    : dedupe([originMachine(), ...settings.machines.map(withUrl)].filter(Boolean))

  for (const cfg of configs) addMachine(cfg)
  emit('machines')
}

function dedupe(list) {
  const seen = new Set()
  return list.filter((m) => (seen.has(m.url) ? false : seen.add(m.url)))
}

export function addMachine(cfg) {
  if (state.machines.has(cfg.id)) return state.machines.get(cfg.id)
  // Cible et URL : l'une peut manquer (poste implicite, ancien format) — l'autre se dérive.
  cfg = { ...cfg, target: cfg.target ?? cfg.url, url: cfg.url ?? machineUrl(cfg.target) }
  const machine = {
    ...cfg,
    status: 'connecting',
    info: null,
    threads: [],
    /** Projets du sidebar de Zed, dans son ordre ; `null` : le poste ne le dit pas. */
    projects: null,
    /** Garde éveillé (`keep_awake`) ; `null` : pas encore reçu, ou poste ancien. */
    keepAwake: null,
    error: null,
    link: state.mock
      ? new MockLink({ id: cfg.id, url: cfg.url, label: cfg.label, clientId: settings.clientId })
      : new DaemonLink({ id: cfg.id, url: cfg.url, clientId: settings.clientId, token: () => tokenFor(cfg.target) }),
  }
  state.machines.set(cfg.id, machine)
  wire(machine)
  machine.link.connect()
  return machine
}

export function dropMachine(id) {
  const m = state.machines.get(id)
  if (!m) return
  m.link.close()
  state.machines.delete(id)
  clearCreation(id)
  for (const k of [...state.threadStates.keys()]) if (k.startsWith(`${id}/`)) state.threadStates.delete(k)
  for (const k of [...state.timelines.keys()]) if (k.startsWith(`${id}/`)) state.timelines.delete(k)
  emit('machines')
}

function wire(machine) {
  machine.link.on('status', (status) => {
    machine.status = status
    if (status === 'online') {
      machine.error = null
      resync(machine)
    } else if (status === 'offline') {
      machine.error = machine.link.lastError
    } else {
      // `connecting` : une tentative est en cours — l'erreur décrivait la
      // connexion d'avant, la montrer serait un mensonge d'état.
      machine.error = null
    }
    emit('machines')
  })

  machine.link.on('message', (msg) => handle(machine, msg))

  // Écriture périmée pendant la coupure : l'écho local le dit, et le texte
  // revient dans le brouillon du thread — rien ne part sans que l'utilisateur
  // le voie encore (audit B5).
  machine.link.on('dropped', (msg) => {
    if (msg.type !== 'send' || !msg.threadId) return
    const k = `${machine.id}/${msg.threadId}`
    const st = state.threadStates.get(k)
    if (st) {
      const idx = st.localEchoes.findIndex((e) => e.pending && blocksText(e.blocks).trim() === String(msg.text).trim())
      if (idx !== -1) {
        const [echo] = st.localEchoes.splice(idx, 1)
        echo.pending = false
        echo.failed = true
        echo.rev++
        emit(`timeline:${k}`, { changes: [{ op: 'update', entry: echo }] })
      }
    }
    const draft = getDraft(k)
    setDraft(k, draft ? `${draft}\n${msg.text}` : msg.text)
    emit(`draft:${k}`, getDraft(k))
  })
}

/** Liste et abonnements, après une reconnexion ou un appairage. */
function resync(machine) {
  machine.link.send({ type: 'list_threads' })
  // Réabonnement des threads déjà ouverts après une coupure. Ce qui est passé
  // pendant la coupure est perdu, et le rejeu du ring se superposerait à ce qui
  // est déjà affiché : on repart de l'historique, comme un rechargement.
  for (const [k, st] of state.threadStates) {
    const { machineId, threadId } = splitKey(k)
    if (machineId !== machine.id || !st.subscribed) continue
    // Ouvert pendant la coupure : sa demande vient de partir avec la file d'attente.
    if (machine.link.subscribedHere?.(threadId)) continue
    st.buffer = []
    st.historyPending = false
    machine.link.send({ type: 'subscribe', threadId })
    loadHistory(k)
  }
}

function handle(machine, msg) {
  switch (msg.type) {
    // Appairage : le poste ne répond qu'à un appareil appairé.
    case 'auth_required':
      // Jeton refusé (révoqué, poste réinstallé) : il ne sert plus à rien.
      if (tokenFor(machine.target)) setToken(machine.target, null)
      machine.status = 'locked'
      machine.error = tr`Appairage requis.`
      if (msg.name && (machine.implicit || !machine.label)) machine.label = msg.name
      emit('machines')
      break

    case 'paired':
      setToken(machine.target, msg.token)
      machine.status = 'online'
      machine.error = null
      emit('machines')
      emit('paired', { machineId: machine.id })
      // Ce qui est parti avant l'appairage a été ignoré par le poste.
      machine.link.subs?.clear()
      resync(machine)
      break

    case 'machine':
      machine.info = msg
      noteRegistryIcons(msg.agentIcons)
      if (msg.name) machine.label = machine.implicit || !machine.label ? msg.name : machine.label
      emit('machines')
      break

    case 'keep_awake':
      machine.keepAwake = {
        mode: msg.mode ?? 'off',
        until: typeof msg.until === 'number' ? msg.until : null,
        active: Boolean(msg.active),
        reason: msg.reason ?? null,
        supported: msg.supported !== false,
      }
      emit('machines')
      break

    case 'threads': {
      const all = Array.isArray(msg.threads) ? msg.threads : (Array.isArray(msg) ? msg : [])
      machine.threads = all.filter(listed)
      machine.projects = Array.isArray(msg.projects) ? msg.projects : null
      for (const t of all) {
        const k = key(machine.id, t.threadId)
        const st = ensureState(k)
        if (st.summary?.turn === 'busy' && t.turn !== 'busy') {
          // « Tu-dum » de Zed à chaque fin de tour, PWA ouverte ; le push
          // prend le relais quand personne ne regarde ce thread.
          playTurnEnd()
          // Pastille si on ne regarde pas ce thread, comme le sidebar de
          // Zed, jusqu'à ce qu'on l'ouvre.
          if (!st.subscribed) st.unseen = true
        }
        st.summary = t
        st.state = t.state
      }
      emit('threads')
      break
    }

    case 'thread_state': {
      const k = key(machine.id, msg.threadId)
      const st = ensureState(k)
      const wasBusy = st.turn === 'busy'
      Object.assign(st, {
        state: msg.state ?? st.state,
        turn: msg.turn ?? st.turn,
        queue: msg.queue ?? st.queue,
        modes: msg.modes ?? st.modes,
        models: msg.models ?? st.models,
        options: msg.options ?? st.options,
        commands: msg.commands ?? st.commands,
        currentModeId: msg.currentModeId ?? st.currentModeId,
        currentModelId: msg.currentModelId ?? st.currentModelId,
      })
      // Départ du tour : le shim date l'envoi réel du prompt (`turnSince`) ;
      // à défaut (ancien daemon), on part de maintenant, faute de mieux.
      if (st.turn !== 'busy') st.turnSince = null
      else if (typeof msg.turnSince === 'number') st.turnSince = msg.turnSince
      else if (!wasBusy || !st.turnSince) st.turnSince = Date.now()
      if (st.summary) st.summary = { ...st.summary, state: st.state }
      emit(`state:${k}`, st)
      emit('threads')
      break
    }

    case 'acp_event': {
      const k = key(machine.id, msg.threadId)
      const st = ensureState(k)
      if (st.historyPending) { st.buffer.push({ update: msg.update, at: msg.at, seq: msg.seq }); break }
      applyToTimeline(k, msg.update, { at: msg.at })
      if (typeof msg.seq === 'number') st.seq = msg.seq
      break
    }

    case 'files': {
      const k = key(machine.id, msg.threadId)
      filesPending.delete(k)
      filesCache.set(k, { at: Date.now(), entries: msg.entries ?? [], truncated: Boolean(msg.truncated) })
      emit(`files:${k}`, filesCache.get(k))
      break
    }

    case 'history': {
      const k = key(machine.id, msg.threadId)
      const st = ensureState(k)
      const tl = new Timeline()
      state.timelines.set(k, tl)
      for (const u of msg.updates || []) tl.apply(u, { at: undefined })
      st.historyComplete = msg.complete !== false
      st.historyPending = false
      st.historyError = null
      // `until` : dernier événement que l'historique contient déjà. Ce qui a été
      // reçu en direct jusque-là (rejeu du `subscribe`) ferait doublon.
      const until = typeof msg.until === 'number' ? msg.until : null
      st.seq = until
      for (const ev of st.buffer.splice(0)) {
        if (until !== null && typeof ev.seq === 'number' && ev.seq <= until) continue
        tl.apply(ev.update, { at: ev.at })
        if (typeof ev.seq === 'number') st.seq = ev.seq
      }
      // Les échos locaux pointaient dans l'ancienne timeline : le message
      // publié par le shim est dans l'historique, ou arrivera en direct.
      st.localEchoes = []
      emit(`timeline:${k}`, { reset: true })
      emit(`state:${k}`, st)
      break
    }

    case 'thread_created': {
      const k = key(machine.id, msg.threadId)
      const st = ensureState(k)
      st.state = 'live'
      // L'historique d'un thread tout neuf est vide : inutile d'aller le chercher.
      st.historyComplete = true
      // `pending` : la PWA suivait-elle cette création (écran de création) ? La
      // navigation ne se fait que là — ou en fallback si rien n'était suivi
      // (recharge pendant la création), pour ne pas voler le focus sinon.
      const pending = state.creations.has(machine.id)
      clearCreation(machine.id)
      emit('thread_created', { key: k, machineId: machine.id, threadId: msg.threadId, agentId: msg.agentId, pending })
      break
    }

    case 'permission_resolved': {
      const k = key(machine.id, msg.threadId)
      const tl = ensureTimeline(k)
      const changes = tl.resolvePermission(msg.requestId, {
        optionId: msg.optionId, optionName: msg.optionName, by: msg.by || 'desktop',
      })
      if (changes.length) emit(`timeline:${k}`, { changes })
      break
    }

    case 'elicitation_resolved': {
      const k = key(machine.id, msg.threadId)
      const changes = ensureTimeline(k).resolveElicitation(msg.requestId, { action: msg.action, by: msg.by || 'desktop' })
      if (changes.length) emit(`timeline:${k}`, { changes })
      break
    }

    case 'error': {
      // Échec de création (sans threadId) : callout de l'écran de création du
      // poste, pas un toast — comme Zed (`render_load_error`).
      if (!msg.threadId && msg.code === 'new_thread_failed' && state.creations.has(machine.id)) {
        const c = state.creations.get(machine.id)
        clearTimeout(c.timer)
        c.error = msg.message
        emit(`creating:${machine.id}`, c)
        emit('error', { ...msg, machineId: machine.id, machineLabel: machine.label, handled: true })
        break
      }
      const k = msg.threadId ? key(machine.id, msg.threadId) : null
      // Question déjà répondue ailleurs ou retirée : celle qu'on venait de
      // répondre quitte le fil.
      if (k && msg.code === 'elicitation_expired') {
        const tl = ensureTimeline(k)
        const changes = tl.pendingElicitations().filter((e) => e.pendingAction)
          .flatMap((e) => tl.resolveElicitation(e.requestId, { action: 'cancel', by: 'agent' }))
        if (changes.length) emit(`timeline:${k}`, { changes })
      }
      if (k) {
        const st = ensureState(k)
        if (msg.details) {
          // Refus de l'agent avec détail ACP : callout au-dessus du composer,
          // pas un toast générique (le `error` global part quand même, pour
          // clore une réouverture en cours).
          setAgentError(k, { message: msg.message, code: msg.details.code ?? null, data: msg.details.data ?? null, prompt: msg.prompt ?? null, at: Date.now() })
        } else if (st.historyPending) { st.historyPending = false; st.historyError = msg.message; st.historyErrorCode = msg.code ?? null }
        failEchoes(k, st)
        emit(`state:${k}`, st)
      }
      emit('error', { ...msg, machineId: machine.id, machineLabel: machine.label })
      break
    }

    case 'push_subscribed':
    case 'push_unsubscribed':
      // Accusés d'abonnement : le réglage est déjà à jour côté PWA.
      break

    case 'project_created':
      // Réponse à `new_project` : le projet lui-même remonte par le `threads`
      // suivant (poll de l'index de Zed).
      emit('project_created', { machineId: machine.id, folderPaths: msg.folderPaths })
      break

    default:
      // Message inconnu : on ne casse pas, on trace.
      console.debug('[store] message ZRA inconnu', msg)
  }
}

function applyToTimeline(k, update, meta) {
  // Avis d'erreur d'injection : callout (render_any_thread_error), pas une
  // ligne du fil — le détail ACP et le prompt refusé voyagent avec l'avis.
  if (update?.sessionUpdate === 'zra/notice' && update.error) {
    setAgentError(k, { ...update.error, prompt: update.prompt ?? null, at: meta?.at })
    return
  }
  const tl = ensureTimeline(k)
  const changes = tl.apply(update, meta || {})
  reconcileLocalEcho(k, tl, update)
  if (changes.length) emit(`timeline:${k}`, { changes })
}

/**
 * Erreur d'agent : callout unique au-dessus du composer. La saisie refusée
 * revient dans le brouillon (comme une écriture abandonnée), retry la renvoie.
 */
function setAgentError(k, err) {
  const st = ensureState(k)
  st.agentError = err
  failEchoes(k, st)
  const text = typeof err.prompt === 'string' ? err.prompt : blocksText(err.prompt)
  if (text.trim()) {
    const draft = getDraft(k)
    setDraft(k, draft ? `${draft}\n${text}` : text)
    emit(`draft:${k}`, getDraft(k))
  }
  emit(`state:${k}`, st)
}

/** Ferme le callout d'erreur d'agent. */
export function dismissAgentError(k) {
  const st = state.threadStates.get(k)
  if (!st?.agentError) return
  st.agentError = null
  emit(`state:${k}`, st)
}

/** Retry du callout : renvoie le prompt refusé. */
export function retryAgentError(k) {
  const st = state.threadStates.get(k)
  const prompt = st?.agentError?.prompt
  if (!prompt) return
  const text = typeof prompt === 'string' ? prompt : blocksText(prompt)
  st.agentError = null
  emit(`state:${k}`, st)
  sendMessage(k, text)
}

/** Ferme le callout d'erreur d'historique. */
export function clearHistoryError(k) {
  const st = state.threadStates.get(k)
  if (!st?.historyError) return
  st.historyError = null
  st.historyErrorCode = null
  emit(`state:${k}`, st)
}

/** Ferme le callout d'un avis warn/error (l'entrée reste dans la timeline, marquée dismissée). */
export function dismissNotice(k, id) {
  const tl = state.timelines.get(k)
  const entry = tl?.entries.find((e) => e.id === id)
  if (!entry || entry.dismissed) return
  entry.dismissed = true
  entry.rev++
  emit(`timeline:${k}`, { changes: [{ op: 'update', entry }] })
}

/** Texte d'écho réduit pour la comparaison : liens de mention → leur nom,
 * comme le daemon les réduit en blocs resource/resource_link (D1). */
function mentionNames(text) {
  const links = parseMentionLinks(text)
  if (!links.length) return text
  let out = ''
  let last = 0
  for (const l of links) { out += text.slice(last, l.start) + l.name; last = l.end }
  return out + text.slice(last)
}

/** Texte des blocs rejoués réduit pareil : une resource (fichier embarqué,
 * lien) compte pour son nom, pas pour son contenu. */
function blocksMatchText(blocks) {
  return (blocks || []).map((b) => {
    if (b?.type === 'resource_link') return b.name || uriName(b.uri)
    if (b?.type === 'resource') return uriName(b.resource?.uri)
    return blockText(b)
  }).join('')
}

/**
 * Un message envoyé depuis le mobile est affiché tout de suite (écho local).
 * Si l'agent le rejoue ensuite en `user_message_chunk`, on retire l'écho pour
 * ne pas afficher deux fois la même chose. Avec des mentions @, le texte brut
 * de l'écho diffère des blocs rejoués : on compare aussi sous forme réduite
 * (liens et resources → noms). Un lien hors périmètre reste littéral des deux
 * côtés : la comparaison brute suffit alors.
 */
function reconcileLocalEcho(k, tl, update) {
  if ((update?.sessionUpdate ?? update?.type) !== 'user_message_chunk') return
  const st = ensureState(k)
  if (!st.localEchoes.length) return
  const real = tl.entries.filter((x) => x.type === 'user' && !x.local).pop()
  if (!real) return
  const realText = blocksText(real.blocks).trim()
  const realMatch = blocksMatchText(real.blocks).trim()
  const idx = st.localEchoes.findIndex((entry) => {
    const echoText = blocksText(entry.blocks).trim()
    return realText.startsWith(echoText) || realMatch.startsWith(mentionNames(echoText))
  })
  if (idx === -1) return
  const [echo] = st.localEchoes.splice(idx, 1)
  const pos = tl.entries.indexOf(echo)
  if (pos !== -1) {
    tl.entries.splice(pos, 1)
    emit(`timeline:${k}`, { removed: [echo] })
  }
}

/**
 * Le daemon a refusé l'écriture (réouverture ratée, thread hors ZRA…) : les
 * messages encore en attente ne partiront pas. Ils le disent, au lieu de rester
 * « en cours d'envoi » pour toujours.
 */
function failEchoes(k, st) {
  const changes = []
  for (const entry of st.localEchoes) {
    if (!entry.pending) continue
    entry.pending = false
    entry.failed = true
    entry.rev++
    changes.push({ op: 'update', entry })
  }
  st.localEchoes = st.localEchoes.filter((e) => !e.failed)
  if (changes.length) emit(`timeline:${k}`, { changes })
}

/**
 * Agent du thread, s'il n'est **pas** une entrée ZRA du poste (`wraps`) : son
 * id (« claude-acp »), sinon `null`. Un thread vivant reste inscriptible.
 */
export function foreignAgent(k) {
  const st = state.threadStates.get(k)
  return st?.summary ? foreignAgentOf(machineOf(k), { ...st.summary, state: st.state }) : null
}

/** Même règle, sur une ligne de la liste (`threads` du poste). */
export function foreignAgentOf(m, thread) {
  const agentId = thread?.agentId
  const agents = m?.info?.agents
  if (!agentId || !Array.isArray(agents) || thread.state === 'live') return null
  return agents.some((a) => a.id === agentId && a.wraps) ? null : agentId
}

export function ensureState(k) {
  let st = state.threadStates.get(k)
  if (!st) {
    st = {
      key: k,
      summary: null,
      state: 'closed',
      turn: 'idle',
      /** Instant où le tour en cours a commencé (ms), `null` hors tour. */
      turnSince: null,
      queue: [],
      modes: [],
      models: [],
      /** Sélecteurs de l'agent hors mode/modèle (effort, mode rapide…) — protocole §4. */
      options: [],
      currentModeId: null,
      currentModelId: null,
      subscribed: false,
      historyPending: false,
      historyComplete: false,
      historyError: null,
      /** Code du protocole accompagnant l'erreur d'historique (titre du callout). */
      historyErrorCode: null,
      /** Erreur d'injection de l'agent (callout, render_any_thread_error) : { message, code, data, prompt, at }. */
      agentError: null,
      /** `seq` jusqu'auquel la timeline est à jour, `null` si inconnu (`subscribe.since`). */
      seq: null,
      buffer: [],
      localEchoes: [],
    }
    state.threadStates.set(k, st)
  }
  return st
}

export function ensureTimeline(k) {
  let tl = state.timelines.get(k)
  if (!tl) { tl = new Timeline(); state.timelines.set(k, tl) }
  return tl
}

export function machineOf(k) { return state.machines.get(splitKey(k).machineId) }

// ---- Fichiers pour les mentions @ (D5) ----
const filesCache = new Map() // key → { at, entries, truncated }
const filesPending = new Set()

/** Entrées du menu @ ; re-demande au daemon si périmé (30 s, comme son cache). */
export function filesFor(k) {
  const hit = filesCache.get(k)
  if (!hit || Date.now() - hit.at > 30_000) requestFiles(k)
  return hit?.entries ?? []
}

function requestFiles(k) {
  if (filesPending.has(k)) return
  const m = machineOf(k)
  if (!m || m.status !== 'online') return
  filesPending.add(k)
  m.link.send({ type: 'files', threadId: splitKey(k).threadId })
}

// ---- brouillons du composer ----
//
// Un par thread, gardés en `localStorage` : on quitte un thread, on y revient,
// le texte commencé est toujours là — même si le navigateur a déchargé la page
// entre-temps, ce qu'un téléphone fait volontiers.

const DRAFTS_KEY = 'zra.drafts.v1'
const drafts = (() => {
  try {
    const raw = JSON.parse(globalThis.localStorage?.getItem(DRAFTS_KEY) || 'null')
    return raw && typeof raw === 'object' ? raw : {}
  } catch { return {} }
})()

export const getDraft = (k) => drafts[k] ?? ''

export function setDraft(k, text) {
  if (text) drafts[k] = text
  else delete drafts[k]
  try { globalThis.localStorage?.setItem(DRAFTS_KEY, JSON.stringify(drafts)) } catch { /* mode privé : en mémoire */ }
}

// ---- actions ----

export function openThread(k) {
  const st = ensureState(k)
  st.unseen = false
  const m = machineOf(k)
  if (!m) return
  const { threadId } = splitKey(k)
  if (!st.subscribed) {
    st.subscribed = true
    // Timeline déjà en mémoire : seulement la suite, pas un second rejeu du ring.
    const since = st.historyComplete && st.seq !== null ? { since: st.seq } : {}
    m.link.send({ type: 'subscribe', threadId, ...since })
  }
  ensureTimeline(k)
  if (!st.historyComplete && !st.historyPending) loadHistory(k)
}

export function loadHistory(k) {
  const st = ensureState(k)
  const m = machineOf(k)
  if (!m || st.historyPending) return
  st.historyPending = true
  st.historyError = null
  emit(`state:${k}`, st)
  m.link.send({ type: 'load_history', threadId: splitKey(k).threadId })
}

export function closeThread(k) {
  const st = state.threadStates.get(k)
  const m = machineOf(k)
  if (!st || !m || !st.subscribed) return
  st.subscribed = false
  m.link.send({ type: 'unsubscribe', threadId: splitKey(k).threadId })
}

export function sendMessage(k, text, mode = 'queue') {
  const trimmed = String(text || '').trim()
  if (!trimmed) return
  const m = machineOf(k)
  if (!m) return
  const st = ensureState(k)
  const tl = ensureTimeline(k)

  // Les avis éphémères (« Tour interrompu ») s'effacent à l'envoi suivant.
  const faded = []
  for (const e of tl.entries) {
    if (e.type === 'notice' && e.untilSend && !e.dismissed) {
      e.dismissed = true
      e.rev++
      faded.push({ op: 'update', entry: e })
    }
  }

  const { entry } = tl.push({ type: 'user', local: true, pending: true, blocks: [{ type: 'text', text: trimmed }] })
  st.localEchoes.push(entry)
  st.agentError = null
  emit(`state:${k}`, st)
  emit(`timeline:${k}`, { changes: [{ op: 'add', entry }, ...faded] })

  m.link.send({ type: 'send', threadId: splitKey(k).threadId, text: trimmed, mode })
}

export function setOption(k, optKey, value) {
  const m = machineOf(k)
  if (!m) return
  m.link.send({ type: 'set_option', threadId: splitKey(k).threadId, key: optKey, value })
  const st = ensureState(k)
  if (optKey === 'mode') st.currentModeId = value
  else if (optKey === 'model') st.currentModelId = value
  else {
    const option = st.options?.find((o) => o.id === optKey)
    if (option) option.currentValue = value
  }
  emit(`state:${k}`, st)
}

/**
 * Répond à une demande de permission (§6.6). L'encart se verrouille tout de
 * suite ; le daemon confirme ensuite par `permission_resolved`.
 */
export function respondPermission(k, requestId, option) {
  const m = machineOf(k)
  if (!m) return
  const tl = ensureTimeline(k)
  // Encart déjà tranché, ou réponse déjà en vol : muet. Le second appui ne doit
  // pas renvoyer une écriture que le daemon refuserait en `permission_expired`
  // — l'encart verrouillé de `views/entry.js` y veille aussi, mais
  // c'est ici que l'écriture part.
  const asked = tl.entries.find((e) => e.type === 'permission' && e.requestId === requestId)
  if (asked?.resolved || asked?.pendingOptionId) return
  const changes = tl.resolvePermission(requestId, { optionId: option.optionId, pending: true })
  if (changes.length) emit(`timeline:${k}`, { changes })
  m.link.send({
    type: 'respond_permission',
    threadId: splitKey(k).threadId,
    requestId,
    optionId: option.optionId,
  })
}

/**
 * Répond à une question de l'agent : `accept` avec les réponses, `decline` ou
 * `cancel` (boutons Submit, Decline, Cancel de Zed). La carte se verrouille
 * tout de suite ; le daemon confirme par `elicitation_resolved`.
 */
export function respondElicitation(k, requestId, action, content) {
  const m = machineOf(k)
  if (!m) return
  const tl = ensureTimeline(k)
  const asked = tl.entries.find((e) => e.type === 'elicitation' && e.requestId === requestId)
  if (!asked || asked.resolved || asked.pendingAction) return
  const changes = tl.resolveElicitation(requestId, { action, pending: true })
  if (changes.length) emit(`timeline:${k}`, { changes })
  m.link.send({
    type: 'respond_elicitation',
    threadId: splitKey(k).threadId,
    requestId,
    action,
    ...(action === 'accept' ? { content: content ?? {} } : {}),
  })
}

/** Interrompt le tour en cours sans rien envoyer (`session/cancel`). */
export function interrupt(k) {
  const m = machineOf(k)
  if (!m) return
  m.link.send({ type: 'interrupt', threadId: splitKey(k).threadId })
}

/**
 * Renomme par ACP (`session/set_title`). Le titre normalisé par l'agent
 * revient dans le `threads` rediffusé ; en attendant, le titre demandé est
 * affiché tout de suite.
 */
export function renameThread(k, title) {
  const m = machineOf(k)
  if (!m) return
  const clean = String(title || '').trim()
  if (!clean) return
  const st = ensureState(k)
  if (st.summary) {
    st.summary = { ...st.summary, title: clean, titleOverridden: true }
    emit('threads')
  }
  m.link.send({ type: 'rename_thread', threadId: splitKey(k).threadId, title: clean })
}

/**
 * Supprime par ACP (`session/delete`) : le thread quitte la liste au `threads`
 * suivant. Définitif — la confirmation est à la charge de l'appelant.
 */
export function deleteThread(k) {
  const m = machineOf(k)
  if (!m) return
  m.link.send({ type: 'delete_thread', threadId: splitKey(k).threadId })
}

/**
 * Ouvre une nouvelle session d'agent sur un poste, dans un projet — les dossiers
 * d'un thread existant. La PWA navigue aussitôt vers l'écran de création
 * (`#/new/<poste>`) : le label pulsé de Zed y attend `thread_created`, ou un
 * callout d'échec (`new_thread_failed`). Le daemon répond `threads` puis
 * `thread_created` (protocole §new_thread).
 */
export function newThread(machineId, agentId, folderPaths, projectName) {
  const m = state.machines.get(machineId)
  if (!m) return
  const paths = folderPaths?.length ? folderPaths : undefined
  startCreation(machineId, { agentId, folderPaths: paths, projectName: paths ? projectName : null })
  m.link.send(paths ? { type: 'new_thread', agentId, folderPaths: paths } : { type: 'new_thread', agentId })
}

/** Création en cours d'un poste (écran `#/new/<poste>`), ou `null`. */
export function pendingCreation(machineId) { return state.creations.get(machineId) ?? null }

/** Réessaie la création après un échec : mêmes agent et projet. */
export function retryCreation(machineId) {
  const c = state.creations.get(machineId)
  const m = state.machines.get(machineId)
  if (!c || !m) return
  const { agentId, folderPaths, projectName } = c
  startCreation(machineId, { agentId, folderPaths, projectName })
  m.link.send(folderPaths ? { type: 'new_thread', agentId, folderPaths } : { type: 'new_thread', agentId })
}

/** Ferme l'écran de création (callout fermé) : abandonne le suivi. */
export function dismissCreation(machineId) {
  clearCreation(machineId)
  emit(`creating:${machineId}`, null)
}

function startCreation(machineId, { agentId, folderPaths, projectName }) {
  clearCreation(machineId)
  const c = { agentId, folderPaths, projectName, error: null, timer: null }
  // Filet : le daemon abandonne à 30 s ; si la réponse se perd (lien mort),
  // l'écran de création ne pulse pas indéfiniment.
  c.timer = setTimeout(() => {
    if (state.creations.get(machineId) !== c || c.error) return
    c.error = tr`Délai dépassé : aucune réponse de Zed.`
    emit(`creating:${machineId}`, c)
  }, 45_000)
  state.creations.set(machineId, c)
  emit(`creating:${machineId}`, c)
}

function clearCreation(machineId) {
  const c = state.creations.get(machineId)
  if (c) clearTimeout(c.timer)
  state.creations.delete(machineId)
}

/**
 * Crée un dossier de projet sur le poste et l'ouvre dans Zed. Le daemon répond
 * `project_created` (ou `error` `new_project_failed`) ; le projet apparaît dans
 * la liste au `threads` suivant.
 */
export function newProject(machineId, name, parent) {
  const m = state.machines.get(machineId)
  if (!m) return
  m.link.send({ type: 'new_project', name, parent })
}

export function cancelQueued(k, queueId) {
  const m = machineOf(k)
  if (!m) return
  m.link.send({ type: 'cancel_queued', threadId: splitKey(k).threadId, queueId })
}

/**
 * Bascule « garder éveillé » d'un poste (`set_keep_awake`). L'état vit côté
 * daemon (TTL compris) et revient par `keep_awake` — rien d'optimiste ici :
 * la socket mobile ne survit pas à l'arrière-plan, le daemon est la vérité.
 */
export function setKeepAwake(machineId, mode) {
  const m = state.machines.get(machineId)
  if (!m) return
  m.link.send({ type: 'set_keep_awake', mode })
}

export function refreshAll() {
  // Wake avec reset : retour au premier plan ou réseau revenu — le contexte
  // réseau est neuf, le backoff hérité de l'arrière-plan est un faux ami.
  for (const m of state.machines.values()) {
    if (m.status === 'online') m.link.send({ type: 'list_threads' })
    else if (m.status !== 'locked') m.link.wake?.(true)
  }
}

/** Nom de l'appareil, tel que `npm run pair` le listera : « Android · Chrome ». */
function deviceLabel() {
  const ua = globalThis.navigator?.userAgent || ''
  const os = /Android/.test(ua) ? 'Android' : /iPhone|iPad/.test(ua) ? 'iOS' : /Windows/.test(ua) ? 'Windows' : /Mac/.test(ua) ? 'macOS' : /Linux/.test(ua) ? 'Linux' : tr`Appareil`
  const browser = /Edg\//.test(ua) ? 'Edge' : /Firefox\//.test(ua) ? 'Firefox' : /Chrome\//.test(ua) ? 'Chrome' : /Safari\//.test(ua) ? 'Safari' : null
  return browser ? `${os} · ${browser}` : os
}

/** Échange le code affiché par le poste contre un jeton (`paired`, ou `error`). */
export function pair(machineId, code) {
  const m = state.machines.get(machineId)
  if (!m) return
  m.link.send({ type: 'pair', code: String(code).replace(/\D/g, ''), label: deviceLabel() })
}

/** Tous les threads connus, tous postes confondus. */
export function allThreads() {
  const out = []
  for (const m of state.machines.values()) {
    for (const t of m.threads) out.push({ machine: m, thread: t, key: key(m.id, t.threadId) })
  }
  return out
}
