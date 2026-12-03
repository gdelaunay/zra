#!/usr/bin/env node
// zra-shim — lancé par Zed à la place de l'agent, un par agent.
//
//   "agent_servers": {
//     "claude-zra": { "type": "custom", "command": "node",
//                     "args": ["C:/.../zra/zra-shim/index.js"],
//                     "env": { "ZRA_AGENT_ID": "claude-acp" } }
//   }
//
// Il enveloppe le vrai agent et relaie stdio dans les deux sens, octet pour
// octet. Il parle au daemon local en plus — jamais à sa place.
//
// **Fail-open, règle absolue.** Le daemon peut être absent, planté ou lent :
// Zed ne doit rien en savoir. Aucune écriture vers le daemon n'est bloquante,
// aucune erreur de ZRA n'interrompt le relai, et le shim se contente de mourir
// avec le code de sortie de l'agent.
//
// Le binaire enveloppé se désigne, par ordre de priorité :
//   1. après `--` sur la ligne de commande : `… index.js -- node agent.js` ;
//   2. `ZRA_AGENT_COMMAND` (+ `ZRA_AGENT_ARGS`, JSON ou séparé par des espaces) ;
//   3. `ZRA_AGENT_ID`, résolu comme le fait Zed (`agent-commands.js`).

import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { existsSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

import { AcpBridge, ShimError, TURN_TIMEOUT_MS } from './acp.js'
import { DaemonLink } from './daemon-link.js'
import { log } from './log.js'
import { pipeFrames } from './proxy.js'
import { createRecorder } from './record.js'
import { parseJsonc } from '../zra-daemon/jsonc.js'
import { resolveAgentCommand } from '../zra-daemon/agent-commands.js'
import { PATHS, configRoot } from '../zra-daemon/platform.js'
import { tr } from '../zra-daemon/i18n.js'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')

/**
 * Assemble un shim autour de deux paires de flux. Exporté pour que les tests
 * le montent en process, entre un faux Zed et un faux agent.
 *
 * @param {{
 *   zedIn: NodeJS.ReadableStream, zedOut: NodeJS.WritableStream,
 *   agentIn: NodeJS.WritableStream, agentOut: NodeJS.ReadableStream,
 *   agentId?: string|null, daemonUrl?: string|null, shimId?: string,
 *   record?: { write:Function, close:Function }, cancelTimeoutMs?: number,
 *   turnTimeoutMs?: number,
 * }} opts
 */
export function createShim({
  zedIn, zedOut, agentIn, agentOut,
  agentId = null, daemonUrl = null, shimId = randomUUID().slice(0, 8),
  record = { write: () => {}, close: () => {} }, cancelTimeoutMs = 5000,
  turnTimeoutMs = TURN_TIMEOUT_MS,
}) {
  // Fail-open jusqu'au bout : une erreur *asynchrone* d'écriture (EPIPE vers un
  // Zed qui a fermé, agent mort sous Linux) n'est vue par aucun try/catch —
  // sans écouteur 'error', elle tue le shim en code 1 au lieu du code de
  // l'agent (fail-open). Même règle que record.js/log.js/daemon-link.js.
  if (typeof zedOut.on === 'function') {
    zedOut.on('error', (err) => log.warn(tr`Écriture vers Zed impossible :`, err.message))
  }
  if (typeof agentIn.on === 'function') {
    agentIn.on('error', (err) => log.warn(tr`Écriture vers l'agent impossible :`, err.message))
  }

  const bridge = new AcpBridge({
    log,
    cancelTimeoutMs,
    turnTimeoutMs,
    // L'écho du message mobile : une trame entière en un seul appel, comme le relai
    // agent → Zed ; les deux ne s'entrelacent pas.
    toZed: (raw) => {
      record.write('zra→zed', raw)
      try { zedOut.write(raw) } catch (err) { log.warn(tr`Écriture vers Zed impossible :`, err.message) }
    },
    toAgent: (raw) => {
      record.write('zra→agent', raw)
      try { agentIn.write(raw) } catch (err) { log.warn(tr`Écriture vers l'agent impossible :`, err.message) }
    },
  })

  // Zed → agent, et agent → Zed. Les deux sens passent par le même relai
  // d'octets ; seul l'observateur change.
  pipeFrames({
    source: zedIn,
    sink: agentIn,
    observe: (msg, raw) => { record.write('zed→agent', raw); return bridge.observeFromZed(msg) },
    onError: (err) => log.debug(tr`Flux Zed :`, err.message),
    onEnd: () => { try { agentIn.end() } catch { /* déjà fermé */ } },
  })

  pipeFrames({
    source: agentOut,
    sink: zedOut,
    observe: (msg, raw) => { record.write('agent→zed', raw); return bridge.observeFromAgent(msg) },
    onError: (err) => log.debug(tr`Flux agent :`, err.message),
  })

  const describe = () => ({
    agentId,
    pid: process.pid,
    protocolVersion: bridge.protocolVersion,
    agentCapabilities: bridge.agentCapabilities,
    agentInfo: bridge.agentInfo,
    sessions: bridge.sessions.ids().map((id) => ({
      ...bridge.sessions.snapshot(id),
      cwd: bridge.sessions.get(id).cwd,
    })),
  })

  const link = daemonUrl
    ? new DaemonLink({
      url: daemonUrl,
      shimId,
      describe,
      log,
      onCommand: (msg) => runCommand(bridge, msg),
    }).start()
    : null

  const push = (msg) => link?.push(msg)

  bridge.on('update', (e) => push({ type: 'acp_update', ...e }))
  bridge.on('state', (s) => push({ type: 'state', ...s }))
  bridge.on('replay', ({ sessionId }) => push({ type: 'session_replay', sessionId }))
  bridge.on('session', (s) => push({ type: 'session', ...s }))
  bridge.on('session_closed', (s) => push({ type: 'session_closed', sessionId: s.sessionId }))
  bridge.on('permission_resolved', (p) => push({ type: 'permission_resolved', ...p }))
  bridge.on('permission_expired', (p) => push({ type: 'permission_expired', sessionId: p.sessionId, requestId: p.requestId }))
  bridge.on('elicitation_resolved', (p) => push({ type: 'elicitation_resolved', ...p }))
  bridge.on('elicitation_expired', (p) => push({ type: 'elicitation_expired', sessionId: p.sessionId, requestId: p.requestId }))
  // Les capacités n'existent qu'après la réponse à `initialize` : on se
  // ré-annonce pour que le daemon les connaisse sans attendre une reconnexion.
  bridge.on('initialized', () => {
    const info = bridge.agentInfo
    log.info(tr`Initialize : ${info ? `${info.name} ${info.version ?? ''}`.trim() : 'agent'}, protocole ${bridge.protocolVersion ?? '?'}, loadSession=${bridge.agentCapabilities?.loadSession ? tr`Oui` : tr`Non`}`)
    push({ type: 'shim_hello', shimId, ...describe() })
  })
  // Journal de diagnostic : ce qu'on lit en premier au test réel.
  bridge.on('session', (s) => { if (!s.quiet) log.info(s.source === 'load' ? tr`Session rechargée : ${s.sessionId} (${s.cwd ?? 'cwd ?'}).` : tr`Session ouverte : ${s.sessionId} (${s.cwd ?? 'cwd ?'}).`) })
  bridge.on('prompt_failed', ({ sessionId, message }) => log.warn(tr`Prompt injecté refusé sur ${sessionId} : ${message}`))
  bridge.on('prompt_failed', ({ sessionId, message, details, prompt }) => push({
    type: 'notice', sessionId, code: 'inject_failed', text: tr`L'agent a refusé le message : ${message}`, level: 'error', message, details, prompt,
  }))
  bridge.on('queue_failed', ({ sessionId, message, details, entry }) => push({
    type: 'notice', sessionId, code: 'inject_failed', text: tr`Message en attente non envoyé : ${message}`, level: 'error', message, details, prompt: entry?.blocks ?? entry?.text,
  }))

  return {
    bridge,
    link,
    shimId,
    describe,
    stop() {
      bridge.shutdown()
      link?.stop()
      record.close()
    },
  }
}

/** Exécution d'une commande venue du daemon. Les codes sont ceux du protocole §4. */
export async function runCommand(bridge, msg) {
  switch (msg.cmd) {
    case 'prompt':
      return bridge.prompt(msg.sessionId, msg.text, msg.mode, { confirmMs: Number(msg.confirmMs) || 0, blocks: msg.blocks })
    case 'cancel':
      return bridge.cancel(msg.sessionId)
    case 'set_option':
      return bridge.setOption(msg.sessionId, msg.key, msg.value)
    case 'respond_permission':
      return bridge.respondPermission(msg.sessionId, msg.requestId, msg.optionId)
    case 'respond_elicitation':
      return bridge.respondElicitation(msg.sessionId, msg.requestId, msg.action, msg.content)
    case 'cancel_queued':
      return bridge.cancelQueued(msg.sessionId, msg.queueId)
    case 'set_title':
      return bridge.setTitle(msg.sessionId, msg.title)
    case 'set_title_local':
      return bridge.showTitle(msg.sessionId, msg.title)
    case 'delete_session':
      return bridge.deleteSession(msg.sessionId)
    default:
      throw new ShimError('unknown_message', tr`Commande inconnue : ${msg.cmd}`)
  }
}

// ---------------------------------------------------------------------------
// Lancement réel
// ---------------------------------------------------------------------------

/** `ZRA_AGENT_ARGS` accepte un tableau JSON ou une suite d'arguments séparés par des espaces. */
export function parseArgs(raw) {
  if (!raw) return []
  const text = String(raw).trim()
  if (text.startsWith('[')) {
    try {
      const list = JSON.parse(text)
      if (Array.isArray(list)) return list.map(String)
    } catch { /* on retombe sur le découpage naïf */ }
  }
  return text.split(/\s+/).filter(Boolean)
}

async function readConfig() {
  const file = process.env.ZRA_CONFIG || join(configRoot({ root: ROOT }), 'zra.config.json')
  if (!existsSync(file)) return {}
  try {
    return parseJsonc(await readFile(file, 'utf8')) ?? {}
  } catch (err) {
    log.warn(tr`zra.config.json illisible :`, err.message)
    return {}
  }
}

/** @returns {Promise<{ command:string, args:string[], env:object, agentId:string|null }>} */
export async function resolveAgent(argv, config) {
  const sep = argv.indexOf('--')
  if (sep !== -1 && argv.length > sep + 1) {
    const [command, ...args] = argv.slice(sep + 1)
    return { command, args, env: {}, agentId: process.env.ZRA_AGENT_ID || null }
  }

  if (process.env.ZRA_AGENT_COMMAND) {
    return {
      command: process.env.ZRA_AGENT_COMMAND,
      args: parseArgs(process.env.ZRA_AGENT_ARGS),
      env: {},
      agentId: process.env.ZRA_AGENT_ID || null,
    }
  }

  const agentId = process.env.ZRA_AGENT_ID || config.shimAgentId
  if (!agentId) {
    throw new Error(
      tr`Aucun agent à envelopper : passer la commande après \`--\`, ou renseigner ZRA_AGENT_COMMAND, ou ZRA_AGENT_ID (résolu depuis le registry de Zed).`,
    )
  }
  const resolved = await resolveAgentCommand(agentId, {
    // Le shim ne passe pas par loadConfig : sans ce défaut, l'env des entrées
    // `agent_servers` du settings.json de Zed n'est jamais lu.
    settingsFile: process.env.ZRA_ZED_SETTINGS || config.zedSettings || PATHS.settings,
    overrides: config.agentCommands ?? {},
  })
  return { ...resolved, agentId }
}

/**
 * Filet (audit B6) : une exception hors du relais (minuterie, lien daemon)
 * journalise sans arrêter le processus — l'agent et la session Zed doivent
 * survivre à un bug de ZRA. Fail-open jusqu'au bout.
 */
export function safetyNet(logger = log) {
  process.on('uncaughtException', (err) => logger.error(tr`Exception non rattrapée : ${err?.stack || err}`))
  process.on('unhandledRejection', (err) => logger.error(tr`Promesse rejetée non rattrapée : ${err?.stack || err}`))
}

/**
 * `process.exit` tranche ce qui reste dans le tampon de stdout vers Zed :
 * on attend qu'il se vide (borné) avant de sortir, pour ne pas perdre les
 * dernières trames du tour.
 */
export function flushThenExit(stream, code, exit = process.exit) {
  const deadline = Date.now() + 2000
  const tick = () => {
    if (stream.writableLength === 0 || Date.now() > deadline) return exit(code)
    setTimeout(tick, 20).unref?.()
  }
  tick()
}

export async function main(argv = process.argv.slice(2)) {
  safetyNet()
  const config = await readConfig()
  const agent = await resolveAgent(argv, config)

  const port = Number(process.env.ZRA_DAEMON_PORT || config.port || 7777)
  const daemonUrl = process.env.ZRA_DAEMON_URL || `ws://127.0.0.1:${port}/shim`
  // Garde-fou de tour (`acp.js`) : silence de l'agent au-delà duquel un tour en
  // vol est clos d'office, plutôt que de laisser le mobile charger pour toujours.
  const turnTimeoutMs = Number(process.env.ZRA_TURN_TIMEOUT_MS || config.turnTimeoutMs || TURN_TIMEOUT_MS)

  log.info(`agent : ${agent.command} ${agent.args.join(' ')}`)

  const child = spawn(agent.command, agent.args, {
    // stderr hérité : les journaux de l'agent restent visibles par Zed.
    stdio: ['pipe', 'pipe', 'inherit'],
    env: { ...process.env, ...agent.env },
    windowsHide: true,
  })

  child.on('error', (err) => {
    // L'agent n'a pas pu démarrer : rien à envelopper, on sort net plutôt que
    // de laisser Zed dialoguer avec un tuyau vide.
    log.error(tr`Agent non lançable (${agent.command}) : ${err.message}`)
    process.exit(127)
  })

  const record = createRecorder({ enabled: process.env.ZRA_RECORD === '1', agentId: agent.agentId })
  if (record.file) log.info(tr`Enregistrement des trames : ${record.file}`)

  const shim = createShim({
    zedIn: process.stdin,
    zedOut: process.stdout,
    agentIn: child.stdin,
    agentOut: child.stdout,
    agentId: agent.agentId,
    daemonUrl,
    record,
    turnTimeoutMs,
  })

  // Zed coupe le shim comme il couperait l'agent : on transmet et on suit.
  for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
    process.on(sig, () => { try { child.kill(sig) } catch { /* déjà mort */ } })
  }

  child.on('exit', (code, signal) => {
    shim.stop()
    log.info(tr`Agent terminé (code=${code ?? '—'}, signal=${signal ?? '—'}).`)
    flushThenExit(process.stdout, code ?? 0)
  })
}

const invokedDirectly = process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href
if (invokedDirectly) {
  main().catch((err) => {
    log.error(err.message)
    process.exit(2)
  })
}
