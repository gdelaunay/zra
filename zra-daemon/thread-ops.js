// Renommer et supprimer un thread par ACP — docs/fr/acp.md.
//
// Thread vivant : le shim émet la requête sur la connexion que Zed tient.
// Thread fermé : client jetable, comme la relecture (`session-loader.js`).
// Jamais d'écriture dans la base de Zed :
//
//  · renommage — l'agent stocke le titre (`session/set_title`) ; en attendant
//    que l'index de Zed rattrape (thread fermé, Zed absent), le daemon superpose
//    le titre rendu par l'agent (`renames`). Un renommage fait dans Zed prime et
//    le retire. L'agent ne sait pas `set_title` : le shim donne le titre à Zed
//    directement (`session_info_update` synthétique, commande `set_title_local`),
//    et la base de Zed le persiste comme s'il venait de l'agent.
//  · titre de repli — ni l'agent ni Zed ne nomment certaines sessions : ZRA les
//    nomme au premier message, une fois sûr qu'aucun des deux ne s'en charge
//    (`armTitle`). Sans titre, un thread n'est pas identifiable dans le filtre
//    du sidebar de Zed (`docs/fr/limitations.md`).
//  · suppression — la session disparaît côté agent ; la ligne de Zed reste
//    (entrée fantôme jusqu'au redémarrage, plus ouvrable). Le daemon la
//    masque par un tombstone (`deleted`) : sans lui, le poll la ressusciterait.
//
// Les capacités `sessionCapabilities.title` / `.delete`, apprises au passage
// (shim connecté, `initialize` d'une relecture ou d'une opération), sont
// persistées pour gating des boutons de la PWA.

import { EventEmitter } from 'node:events'
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { dirname } from 'node:path'

import { logger } from './log.js'
import { tr } from './i18n.js'
import { projectKey } from './threads-index.js'

const log = logger('threads')

/** Délai laissé à l'agent et à Zed pour nommer, avant le titre de repli. */
const TITLE_GRACE_MS = 60_000
/** Longueur du titre tiré du premier message (comme les agents qui le font). */
const TITLE_MAX = 80

/**
 * Titre tel que Zed le compose depuis un premier message
 * (`conversation_view/thread_view.rs` : blocs texte, mention = `@nom`),
 * blancs compactés et coupé comme le font les agents (80 caractères).
 * @returns {string} `''` si le message ne porte pas de texte.
 */
export function titleFromBlocks(blocks) {
  const text = (Array.isArray(blocks) ? blocks : [])
    .map((b) => {
      if (!b || typeof b !== 'object') return ''
      if (b.type === 'text' && typeof b.text === 'string') return b.text
      if (b.type === 'resource_link' && typeof b.name === 'string') return `@${b.name}`
      return ''
    })
    .join(' ')
  return titleFromText(text)
}

/** Blancs compactés, 80 premiers caractères — longueur des titres d'agents. */
export function titleFromText(text) {
  const clean = String(text ?? '').replace(/\s+/g, ' ').trim()
  return Array.from(clean).slice(0, TITLE_MAX).join('')
}

export class ThreadOps extends EventEmitter {
  /** @param {{ file?:string|null }} opts `file` : état persisté (tombstones, titres, capacités). */
  constructor({ file = null } = {}) {
    super()
    this.file = file
    /** Sessions supprimées côté agent : masquées de l'index, définitivement. */
    this.deleted = new Set()
    /** `sessionId` → titre rendu par l'agent, superposé à l'index de Zed. */
    this.renames = new Map()
    /** `agentId` → `{ title:boolean, delete:boolean }`, capacités connues. */
    this.caps = new Map()
    /** `sessionId` → `{ threadId, title, since, timer }` : titres de repli en attente. */
    this.titleWatch = new Map()
    /** Sessions déjà nommées par ZRA : on ne réessaie pas à chaque message. */
    this.titleDone = new Set()
    this.threads = null
    this.shims = null
    this.host = null
    this.loader = null
    this.states = null
    this.load()
  }

  /** Liaison tardive : l'index a besoin des tombstones avant que ces deps existent. */
  bind({ threads, shims, host, loader, states = null }) {
    this.host?.off?.('update', this.onHostUpdate)
    this.threads = threads
    this.shims = shims
    this.host = host
    this.loader = loader
    this.states = states
    // Titre publié par l'agent : il a fait son travail, le repli n'a plus lieu d'être.
    this.onHostUpdate = (event) => this.noteAgentTitle(event)
    host?.on?.('update', this.onHostUpdate)
  }

  /** Fin de tour d'un thread surveillé : le délai de grâce décide (voir `armTitle`). */
  noteStatesChange(threadId) {
    this.checkTitleWatch(threadId)
  }

  load() {
    if (!this.file || !existsSync(this.file)) return
    try {
      const state = JSON.parse(readFileSync(this.file, 'utf8'))
      this.deleted = new Set(Array.isArray(state.deleted) ? state.deleted : [])
      this.renames = new Map(Object.entries(state.renames ?? {}))
      this.caps = new Map(Object.entries(state.caps ?? {}))
    } catch (err) {
      log.warn(tr`État des threads illisible (${this.file}) :`, err.message)
    }
  }

  save() {
    if (!this.file) return
    const state = {
      deleted: [...this.deleted],
      renames: Object.fromEntries(this.renames),
      caps: Object.fromEntries(this.caps),
    }
    try {
      mkdirSync(dirname(this.file), { recursive: true })
      const tmp = `${this.file}.tmp`
      writeFileSync(tmp, JSON.stringify(state, null, 2))
      renameSync(tmp, this.file)
    } catch (err) {
      log.warn(tr`État des threads non persisté :`, err.message)
    }
  }

  /**
   * Capacités vues à l'`initialize` d'un agent (shim ou client jetable).
   * Une réponse vide — shim pas encore initialisé — n'apprend rien.
   */
  noteCaps(agentId, agentCapabilities) {
    if (!agentId || !agentCapabilities || !Object.keys(agentCapabilities).length) return
    const sc = agentCapabilities.sessionCapabilities
    const next = {
      title: Boolean(sc?.title),
      delete: Boolean(sc?.delete),
      embedded: Boolean(agentCapabilities.promptCapabilities?.embeddedContext),
    }
    const known = this.caps.get(agentId)
    if (known && known.title === next.title && known.delete === next.delete && known.embedded === next.embedded) return
    this.caps.set(agentId, next)
    this.save()
    this.emit('change')
  }

  /**
   * Capacités d'un thread : le shim vivant d'abord (sa réponse `initialize`
   * fait foi), sinon le cache par agent. `null` = inconnu — la PWA tente,
   * l'opération discovere et le cache se remplit.
   * @returns {{ title:boolean, delete:boolean, embedded:boolean }|null}
   */
  capsFor(thread) {
    if (!thread) return null
    if (thread.sessionId && this.shims?.hasSession(thread.sessionId)) {
      const caps = this.shims.forSession(thread.sessionId)?.capabilities
      if (caps && Object.keys(caps).length) {
        return {
          title: Boolean(caps.sessionCapabilities?.title),
          delete: Boolean(caps.sessionCapabilities?.delete),
          embedded: Boolean(caps.promptCapabilities?.embeddedContext),
        }
      }
    }
    return this.caps.get(thread.agentId) ?? null
  }

  require(threadId) {
    const thread = this.threads?.get(threadId)
    if (!thread) throw Object.assign(new Error(tr`Thread inconnu de cet index.`), { code: 'unknown_thread' })
    if (!thread.sessionId) throw Object.assign(new Error(tr`Thread sans session : opération impossible.`), { code: 'no_session' })
    return thread
  }

  /** @returns {Promise<{ title:string }>} le titre qui fait foi côté Zed. */
  async rename(threadId, title) {
    const thread = this.require(threadId)
    const clean = String(title ?? '').trim()
    if (!clean) throw Object.assign(new Error(tr`Titre vide.`), { code: 'inject_failed' })
    const stored = await this.applyTitle(thread, clean)
    this.titleDone.add(thread.sessionId)
    this.cancelTitle(thread.sessionId)
    this.renames.set(thread.sessionId, stored)
    this.save()
    this.threads.refresh({ force: true })
    log.info(tr`Thread ${threadId} renommé : « ${stored} ».`)
    return { title: stored }
  }

  /**
   * Écrit le titre là où Zed le lit : l'agent d'abord (`session/set_title`, le
   * titre survit à la base), le shim en repli — capacité absente, agent qui ne
   * connaît pas la méthode, ou thread fermé que l'agent refuse de nommer.
   * @returns {Promise<string>} le titre retenu (l'agent peut le normaliser)
   */
  async applyTitle(thread, title) {
    const live = this.shims.hasSession(thread.sessionId)
    if (this.capsFor(thread)?.title === false) return this.localTitle(thread, title, live)
    try {
      const result = live
        ? await this.host.command(thread.sessionId, 'set_title', { title })
        : await this.loader.operate(thread.threadId, 'session/set_title', { sessionId: thread.sessionId, title }, 'title')
      return typeof result?.title === 'string' && result.title.trim() ? result.title : title
    } catch (err) {
      if (!live) {
        // Thread fermé : Zed n'est pas là pour recevoir un titre. Le dire, plutôt
        // que de laisser croire que l'agent a refusé un titre valide.
        if (err.code === 'capability_missing') {
          throw Object.assign(
            new Error(tr`L'agent ${thread.agentId ?? '?'} ne gère pas les titres : ce thread doit être ouvert dans Zed pour que ZRA le nomme.`),
            { code: 'capability_missing' },
          )
        }
        throw err
      }
      log.info(tr`set_title refusé (${err.message}) : titre donné à Zed directement.`)
      return this.localTitle(thread, title, live)
    }
  }

  /** Titre pour Zed seul (`session_info_update` synthétique, shim). */
  async localTitle(thread, title, live = this.shims.hasSession(thread.sessionId)) {
    if (!live) {
      throw Object.assign(
        new Error(tr`Thread fermé dans Zed : ouvrez-le pour nommer ce thread (son agent ne gère pas les titres).`),
        { code: 'capability_missing' },
      )
    }
    const result = await this.host.command(thread.sessionId, 'set_title_local', { title })
    return typeof result?.title === 'string' && result.title.trim() ? result.title : title
  }

  async delete(threadId) {
    const thread = this.require(threadId)
    if (this.shims.hasSession(thread.sessionId)) {
      await this.host.command(thread.sessionId, 'delete_session', {})
    } else {
      await this.loader.operate(threadId, 'session/delete', { sessionId: thread.sessionId }, 'delete')
    }
    this.deleted.add(thread.sessionId)
    this.renames.delete(thread.sessionId)
    this.cancelTitle(thread.sessionId)
    this.save()
    this.threads.refresh({ force: true })
    log.info(tr`Thread ${threadId} supprimé (session ${thread.sessionId}).`)
  }

  // ---- titre de repli -------------------------------------------------------

  /**
   * Prépare un titre pour une session que personne n'a nommée. Armé à l'envoi
   * d'un message : impossible de savoir avant si l'agent va nommer la session
   * en retour. Le titre n'est injecté qu'une fois le tour fini **et** le délai
   * de grâce écoulé, si la base de Zed est toujours vide — d'où le double
   * signal : fin de tour (`states`) et changement d'index (`reconcile`).
   *
   * @param {object} thread entrée de l'index
   * @param {Array|string} blocks blocs ACP (ou texte) du premier message
   */
  armTitle(thread, blocks) {
    if (!thread?.sessionId || this.titleDone.has(thread.sessionId)) return
    if (this.titleWatch.has(thread.sessionId)) return
    if (this.titleOf(thread.sessionId)) return
    const title = Array.isArray(blocks) ? titleFromBlocks(blocks) : titleFromText(blocks)
    if (!title) return
    this.titleWatch.set(thread.sessionId, { threadId: thread.threadId, title, since: Date.now(), timer: null })
    this.checkTitleWatch(thread.threadId)
  }

  /** Le tour est fini : injecter, ou attendre la fin du délai de grâce. */
  checkTitleWatch(threadId) {
    if (!this.titleWatch.size) return
    for (const [sessionId, entry] of [...this.titleWatch]) {
      if (entry.threadId !== threadId) continue
      if (this.titleOf(sessionId)) { this.cancelTitle(sessionId); continue }
      if (!this.shims?.hasSession?.(sessionId)) { this.cancelTitle(sessionId); continue }
      const busy = this.states?.get?.(threadId)?.turn === 'busy'
      const left = entry.since + TITLE_GRACE_MS - Date.now()
      if (busy || left > 0) {
        if (!entry.timer) {
          entry.timer = setTimeout(() => this.flushTitle(sessionId), Math.max(left, 1000))
          entry.timer.unref?.()
        }
        continue
      }
      this.flushTitle(sessionId)
    }
  }

  /** L'agent a publié un titre : son travail, on s'efface — sauf homonyme. */
  noteAgentTitle(event) {
    const update = event?.update
    if (update?.sessionUpdate !== 'session_info_update') return
    if (typeof update.title !== 'string' || !update.title.trim()) return
    const sessionId = this.sessionByThread(event.threadId)
    if (sessionId) this.cancelTitle(sessionId)
    this.dedupeTitle(event.threadId, update.title.trim())
  }

  async flushTitle(sessionId) {
    const entry = this.titleWatch.get(sessionId)
    if (!entry) return
    if (entry.timer) clearTimeout(entry.timer)
    entry.timer = null
    // Tour encore en cours : l'agent peut nommer en le terminant. On repassera
    // au prochain changement d'état (ou d'index).
    if (this.states?.get?.(entry.threadId)?.turn === 'busy') return
    this.cancelTitle(sessionId)
    if (this.titleDone.has(sessionId) || this.titleOf(sessionId)) return
    if (!this.shims?.hasSession?.(sessionId)) return
    const thread = this.threads?.get?.(entry.threadId)
    const title = thread ? (this.uniqueTitle(thread, entry.title) ?? entry.title) : entry.title
    try {
      const result = await this.host.command(sessionId, 'set_title_local', { title })
      // Un échec transitoire reste retentable : marqué seulement au succès.
      this.titleDone.add(sessionId)
      const stored = typeof result?.title === 'string' && result.title.trim() ? result.title : title
      this.renames.set(sessionId, stored)
      this.save()
      this.threads.refresh({ force: true })
      log.info(tr`Thread ${entry.threadId} nommé par ZRA : « ${stored} ».`)
    } catch (err) {
      log.info(tr`Titre non donné à Zed pour ${entry.threadId} : ${err.message}`)
    }
  }

  /**
   * Deux threads d'un même projet au même titre sont indistinguables au
   * clavier (`docs/fr/limitations.md`) : le titre publié par l'agent reçoit un
   * suffixe dans Zed. Un renommage fait par l'utilisateur, lui, prime : on n'y
   * touche pas.
   */
  async dedupeTitle(threadId, title) {
    const thread = this.threads?.get?.(threadId)
    if (!thread?.sessionId || thread.titleOverridden) return
    if (!this.shims?.hasSession?.(thread.sessionId)) return
    const unique = this.uniqueTitle(thread, title)
    if (unique === title) return
    if (this.titleOf(thread.sessionId) === unique) return
    try {
      const result = await this.host.command(thread.sessionId, 'set_title_local', { title: unique })
      const stored = typeof result?.title === 'string' && result.title.trim() ? result.title : unique
      this.renames.set(thread.sessionId, stored)
      this.save()
      this.threads.refresh({ force: true })
      log.info(tr`Titre déjà pris dans ce projet : « ${stored} » pour ${threadId}.`)
    } catch (err) {
      log.info(tr`Titre non dédoublonné pour ${threadId} : ${err.message}`)
    }
  }

  /** Titres déjà pris dans le projet du thread, hors lui-même (`''` ignoré). */
  takenTitles(thread) {
    const key = projectKey(thread.folderPaths ?? [])
    const taken = new Set()
    for (const other of this.threads?.threads ?? []) {
      if (other.threadId === thread.threadId) continue
      if (projectKey(other.folderPaths ?? []) !== key) continue
      if (other.title) taken.add(other.title.toLowerCase())
    }
    return taken
  }

  /** @returns {string} le titre, suffixé ` (2)`, ` (3)`… s'il est déjà pris */
  uniqueTitle(thread, title) {
    const taken = this.takenTitles(thread)
    if (!taken.has(title.toLowerCase())) return title
    for (let n = 2; n < 100; n++) {
      const candidate = `${title} (${n})`
      if (!taken.has(candidate.toLowerCase())) return candidate
    }
    return title
  }

  /** @returns {string} titre de la base de Zed, `''` si la session n'en a pas */
  titleOf(sessionId) {
    const raw = this.threads?.rawOf?.(sessionId)
    return raw ? (raw.override || raw.title || '') : ''
  }

  sessionByThread(threadId) {
    for (const [sessionId, entry] of this.titleWatch) {
      if (entry.threadId === threadId) return sessionId
    }
    return null
  }

  cancelTitle(sessionId) {
    const entry = this.titleWatch.get(sessionId)
    if (!entry) return
    if (entry.timer) clearTimeout(entry.timer)
    this.titleWatch.delete(sessionId)
  }

  /**
   * L'index a bougé : un titre superposé n'a plus lieu d'être quand Zed a
   * écrit le sien (renommage fait dans Zed, prioritaire) ou quand la base
   * porte déjà le même titre. Un titre de repli en attente tombe si la base
   * s'est remplie entre-temps.
   */
  reconcile() {
    for (const sessionId of [...this.titleWatch.keys()]) {
      if (this.titleOf(sessionId)) this.cancelTitle(sessionId)
    }
    this.checkAllWatches()
    if (!this.renames.size) return
    let changed = false
    for (const [sessionId, title] of [...this.renames]) {
      const raw = this.threads.rawOf(sessionId)
      if (!raw) continue
      if ((raw.override && raw.override !== title) || (!raw.override && raw.title === title)) {
        this.renames.delete(sessionId)
        changed = true
      }
    }
    if (changed) {
      this.save()
      this.threads.refresh({ force: true })
    }
  }

  /** Un tour peut avoir fini sans que l'état ait bougé sous nos yeux (index seul). */
  checkAllWatches() {
    for (const entry of [...this.titleWatch.values()]) this.checkTitleWatch(entry.threadId)
  }
}
