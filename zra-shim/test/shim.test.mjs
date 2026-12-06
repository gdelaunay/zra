// Le shim, entre un faux Zed et un vrai agent bouchon.
//
// Lisible comme une check-list du §3.1 et du §6 : transparence du proxy, tour et
// file d'attente, injection, permissions et leur course, terminaux, options.

import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { readFileSync, rmSync, mkdtempSync, writeFileSync, existsSync, utimesSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { PassThrough, Writable } from 'node:stream'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { createShim, runCommand } from '../index.js'
import { createFramer, parseFrame } from '../framing.js'
import { pipeFrames } from '../proxy.js'
import { AcpBridge, ShimError, projectOptions } from '../acp.js'
import { createRecorder } from '../record.js'
import { FakeZed } from './fake-zed.mjs'

const HERE = dirname(fileURLToPath(import.meta.url))
const FAKE_AGENT = join(HERE, 'fake-agent.mjs')

/** Monte un shim entre un faux Zed (en mémoire) et l'agent bouchon (un vrai processus). */
async function boot(t, { zed = {}, env = {}, shimOpts = {} } = {}) {
  const agent = spawn(process.execPath, [FAKE_AGENT], {
    stdio: ['pipe', 'pipe', 'pipe'],
    env: { ...process.env, ...env },
  })

  const zedIn = new PassThrough()   // faux Zed -> shim
  const zedOut = new PassThrough()  // shim -> faux Zed

  const shim = createShim({
    zedIn,
    zedOut,
    agentIn: agent.stdin,
    agentOut: agent.stdout,
    agentId: 'fake-acp',
    daemonUrl: null,
    cancelTimeoutMs: 2000,
    ...shimOpts,
  })

  const fakeZed = new FakeZed({ toShim: zedIn, fromShim: zedOut, ...zed })

  t.after(() => {
    shim.stop()
    agent.kill()
  })

  await fakeZed.boot({ cwd: process.cwd() })
  return { shim, bridge: shim.bridge, zed: fakeZed, agent }
}

const wait = (ms) => new Promise((r) => setTimeout(r, ms))

/** Attend qu'une condition soit vraie, ou échoue avec un message parlant. */
async function until(pred, { timeout = 5000, label = 'condition' } = {}) {
  const t0 = Date.now()
  for (;;) {
    const value = pred()
    if (value) return value
    if (Date.now() - t0 > timeout) throw new Error(`${label} jamais atteinte`)
    await wait(10)
  }
}

// ---------------------------------------------------------------------------
// Transparence — la règle qui prime sur tout
// ---------------------------------------------------------------------------

test('framing : les octets ressortent tels quels, séparateur compris', () => {
  const framer = createFramer()
  const corpus = [
    '{"jsonrpc":"2.0","id":1,"method":"initialize"}\n',
    '{"champ_inconnu":{"imbriqué":[1,2,3]},"accents":"é à ü 😀"}\n',
    '{"crlf":true}\r\n',
  ]
  const frames = framer.push(Buffer.from(corpus.join(''), 'utf8'))
  assert.equal(frames.length, 3)
  assert.equal(Buffer.concat(frames).toString('utf8'), corpus.join(''))
  // Un CRLF n'est pas normalisé : on ne touche à rien.
  assert.ok(frames[2].toString('utf8').endsWith('\r\n'))
})

test('framing : une trame coupée en deux morceaux se recolle sans perte', () => {
  const framer = createFramer()
  assert.deepEqual(framer.push(Buffer.from('{"a":1', 'utf8')), [])
  const frames = framer.push(Buffer.from('23}\n{"b":2}\n', 'utf8'))
  assert.equal(frames.map((f) => f.toString()).join(''), '{"a":123}\n{"b":2}\n')
})

test('proxy : octets entrants ≡ octets sortants, même illisibles', async () => {
  const source = new PassThrough()
  const sink = new PassThrough()
  const seen = []
  pipeFrames({ source, sink, observe: (msg) => { seen.push(msg) } })

  const chunks = []
  sink.on('data', (c) => chunks.push(c))

  const corpus = '{"ok":1}\nceci n\'est pas du JSON\n{"encore":true}\n'
  source.write(Buffer.from(corpus, 'utf8'))
  source.end()
  await wait(30)

  assert.equal(Buffer.concat(chunks).toString('utf8'), corpus)
  // La trame illisible est relayée sans être observée : `null`, jamais une erreur.
  assert.deepEqual(seen.map((m) => (m ? 'lu' : 'illisible')), ['lu', 'illisible', 'lu'])
})

test('shim : un EPIPE asynchrone vers Zed ne casse pas le relai, fail-open', async () => {
  const agentOut = new PassThrough()
  const agentIn = new PassThrough()
  agentIn.resume()
  // Zed ne lit plus : chaque écriture échoue en EPIPE au tick suivant. Le
  // try/catch de createShim/proxy.js est déjà sorti : sans écouteur 'error',
  // l'erreur part en uncaughtException et le shim meurt en code 1.
  const zedOut = new Writable({
    write(raw, enc, cb) { setImmediate(() => cb(Object.assign(new Error('write EPIPE'), { code: 'EPIPE' }))) },
  })
  const shim = createShim({
    zedIn: new PassThrough(), zedOut,
    agentIn, agentOut,
    agentId: 'fake-acp', daemonUrl: null,
  })
  const uncaught = []
  const onUncaught = (err) => uncaught.push(err)
  process.on('uncaughtException', onUncaught)
  try {
    agentOut.write(Buffer.from('{"jsonrpc":"2.0","method":"session/update","params":{}}\n', 'utf8'))
    await wait(120)
    assert.deepEqual(uncaught.map((e) => e.message), [], 'le shim doit survivre à un EPIPE asynchrone vers Zed')
  } finally {
    process.removeListener('uncaughtException', onUncaught)
    shim.stop()
  }
})

test('proxy : un observateur qui jette laisse quand même passer la trame (fail-open)', async () => {
  const source = new PassThrough()
  const sink = new PassThrough()
  const errors = []
  pipeFrames({
    source,
    sink,
    observe: () => { throw new Error('boum') },
    onError: (err) => errors.push(err.message),
  })
  const chunks = []
  sink.on('data', (c) => chunks.push(c))

  source.write('{"a":1}\n')
  await wait(20)
  assert.equal(Buffer.concat(chunks).toString(), '{"a":1}\n')
  assert.deepEqual(errors, ['boum'])
})

test('projection des options : sans `configOptions`, les modes ACP', () => {
  const p = projectOptions({ modes: { currentModeId: 'plan', availableModes: [{ id: 'plan', name: 'Plan' }] } })
  assert.deepEqual(p.modes, [{ id: 'plan', name: 'Plan' }])
  assert.equal(p.currentModeId, 'plan')
  assert.equal(p.modeConfigId, null, 'mode changé par session/set_mode')
})

test('projection des options : avec `configOptions`, `modes` est ignoré (comme Zed)', () => {
  const p = projectOptions({
    modes: { currentModeId: 'plan', availableModes: [{ id: 'plan', name: 'Plan' }] },
    configOptions: [{
      id: 'model', type: 'select', category: 'model', currentValue: 'b',
      options: [{ group: 'g', name: 'Groupe', options: [{ value: 'a', name: 'A' }, { value: 'b', name: 'B' }] }],
    }],
  })
  assert.deepEqual(p.modes, [])
  assert.equal(p.currentModeId, null)
  // Les valeurs groupées sont aplaties : la PWA n'affiche qu'une liste.
  assert.deepEqual(p.models, [{ id: 'a', name: 'A' }, { id: 'b', name: 'B' }])
  assert.equal(p.currentModelId, 'b')
})

test('projection des options : les autres sélecteurs passent dans `options`, mode et modèle exclus', () => {
  const p = projectOptions({
    configOptions: [
      { id: 'mode', type: 'select', category: 'mode', currentValue: 'plan', options: [{ value: 'plan', name: 'Plan' }] },
      { id: 'model', type: 'select', category: 'model', currentValue: 'a', options: [{ value: 'a', name: 'A' }] },
      { id: 'effort', type: 'select', name: 'Effort', category: 'thought_level', currentValue: 'high',
        options: [{ value: 'low', name: 'Low' }, { value: 'high', name: 'High' }] },
      { id: 'fast', type: 'boolean', name: 'Fast mode', category: 'model_config', currentValue: true, description: 'plus vite' },
      { id: 'futur', type: 'slider', name: 'Inconnu', currentValue: 3 },
    ],
  })
  // Le mode est un sélecteur de `configOptions`, changé sous son id.
  assert.deepEqual(p.modes, [{ id: 'plan', name: 'Plan' }])
  assert.equal(p.currentModeId, 'plan')
  assert.equal(p.modeConfigId, 'mode')
  assert.deepEqual(p.options, [
    { id: 'effort', name: 'Effort', category: 'thought_level', type: 'select',
      values: [{ id: 'low', name: 'Low' }, { id: 'high', name: 'High' }], currentValue: 'high' },
    { id: 'fast', name: 'Fast mode', category: 'model_config', description: 'plus vite', type: 'boolean', currentValue: true },
  ])
})

test('projection des options : des « modes » qui doublent un sélecteur disparaissent (pi)', () => {
  const levels = ['off', 'low', 'high']
  const p = projectOptions({
    modes: { currentModeId: 'low', availableModes: levels.map((id) => ({ id, name: id })) },
    configOptions: [
      { id: 'thinking', type: 'select', name: 'Réflexion', category: 'thought_level', currentValue: 'low',
        options: levels.map((value) => ({ value, name: value })) },
    ],
  })
  // Un seul réglage, affiché une fois : le sélecteur typé, pas un faux mode.
  assert.deepEqual(p.modes, [])
  assert.equal(p.currentModeId, null)
  assert.deepEqual(p.options.map((o) => o.id), ['thinking'])
})


// ---------------------------------------------------------------------------
// Observation
// ---------------------------------------------------------------------------

test("l'initialize et la session sont captés au passage", async (t) => {
  const { bridge, zed } = await boot(t)
  assert.equal(bridge.protocolVersion, 1)
  assert.equal(bridge.agentCapabilities.loadSession, true)
  assert.ok(bridge.sessions.has(zed.sessionId))

  const st = bridge.sessions.get(zed.sessionId)
  assert.equal(st.cwd, process.cwd())
  assert.deepEqual(st.modes, [{ id: 'default', name: 'Normal' }, { id: 'plan', name: 'Plan' }])
  assert.deepEqual(st.models, [{ id: 'rapide', name: 'Rapide' }, { id: 'lent', name: 'Appliqué' }])
  assert.deepEqual(st.options.map((o) => [o.id, o.type, o.currentValue]), [['effort', 'select', 'medium'], ['fast', 'boolean', false]])
})

test('un prompt de Zed fait passer le tour de idle à busy, puis revient', async (t) => {
  const { bridge, zed } = await boot(t)
  const seen = []
  bridge.sessions.on('change', (id) => seen.push(bridge.sessions.get(id).turn))

  const done = zed.prompt('lent: un long tour')
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'busy', { label: 'busy' })
  await done
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'idle', { label: 'idle' })
  assert.deepEqual(seen.slice(0, 2), ['busy', 'idle'])
})

test('les session/update sont republiées verbatim, sans être réécrites', async (t) => {
  const { bridge, zed } = await boot(t)
  const published = []
  bridge.on('update', (e) => published.push(e))

  await zed.prompt('bonjour')
  const agentChunk = published.find((e) => e.update.sessionUpdate === 'agent_message_chunk')
  assert.deepEqual(agentChunk.update, {
    sessionUpdate: 'agent_message_chunk',
    content: { type: 'text', text: 'reçu : bonjour' },
  })
  // Et Zed les a reçues aussi : le shim ne détourne rien.
  assert.ok(zed.updates.some((u) => u.sessionUpdate === 'agent_message_chunk'))
})

// ---------------------------------------------------------------------------
// Injection
// ---------------------------------------------------------------------------

test('un prompt injecté part vers l’agent sans que Zed voie la requête', async (t) => {
  const { bridge, zed } = await boot(t)
  const before = zed.messages.length

  await bridge.prompt(zed.sessionId, 'salut depuis le mobile')
  await until(
    () => zed.updates.some((u) => u.content?.text === 'reçu : salut depuis le mobile'),
    { label: 'réponse de l’agent' },
  )

  // Zed reçoit la réponse de l'agent (notifications), mais aucune réponse à une
  // requête qu'il n'a pas émise : notre `id` `zra-N` ne lui parvient jamais.
  const nouveaux = zed.messages.slice(before)
  assert.ok(nouveaux.every((m) => m.method !== undefined || m.id === undefined || String(m.id).startsWith('zra-') === false))
  assert.ok(!zed.messages.some((m) => typeof m.id === 'string' && m.id.startsWith('zra-')))
})

test('le message du mobile est annoncé à Zed avant la réponse', async (t) => {
  const { bridge, zed } = await boot(t)
  await bridge.prompt(zed.sessionId, 'depuis le mobile')
  await until(() => zed.updates.some((u) => u.content?.text === 'reçu : depuis le mobile'), { label: 'réponse de l’agent' })

  const echo = zed.updates.findIndex((u) => u.sessionUpdate === 'user_message_chunk' && u.content?.text === 'depuis le mobile')
  const reply = zed.updates.findIndex((u) => u.content?.text === 'reçu : depuis le mobile')
  assert.ok(echo !== -1, 'écho reçu par Zed')
  assert.ok(echo < reply, 'la question avant la réponse')
  assert.equal(zed.updates[echo]._meta?.zra?.synthetic, true)
})

test('un message tapé dans Zed ne lui est jamais renvoyé', async (t) => {
  const { zed } = await boot(t)
  await zed.prompt('depuis Zed')
  assert.ok(!zed.updates.some((u) => u._meta?.zra?.synthetic), 'aucune trame fabriquée par ZRA')
})

test('mode queue : pendant un tour, le message est mis en file puis dépilé', async (t) => {
  const { bridge, zed } = await boot(t)
  const turn = zed.prompt('lent: tour occupé')
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'busy', { label: 'busy' })

  const res = await bridge.prompt(zed.sessionId, 'à la suite', 'queue')
  assert.equal(res.queued, true)
  assert.equal(bridge.sessions.get(zed.sessionId).queue.length, 1)

  await turn
  // Fin de tour => la file part toute seule.
  await until(
    () => zed.updates.some((u) => u.content?.text === 'reçu : à la suite'),
    { label: 'dépilage' },
  )
  assert.equal(bridge.sessions.get(zed.sessionId).queue.length, 0)
})

test('cancel_queued retire une entrée, un queueId inconnu est sans effet', async (t) => {
  const { bridge, zed } = await boot(t)
  const turn = zed.prompt('lent: tour occupé')
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'busy', { label: 'busy' })

  const { queueId } = await bridge.prompt(zed.sessionId, 'à annuler', 'queue')
  assert.deepEqual(bridge.cancelQueued(zed.sessionId, 'inconnu'), { removed: false })
  assert.deepEqual(bridge.cancelQueued(zed.sessionId, queueId), { removed: true })
  assert.equal(bridge.sessions.get(zed.sessionId).queue.length, 0)
  await turn
})

test('interrupt coupe le tour et rend la main sur l’acquittement', async (t) => {
  const { bridge, zed } = await boot(t)
  const notices = []
  bridge.on('update', (e) => { if (e.update.sessionUpdate === 'zra/notice') notices.push(e.update) })

  const turn = zed.prompt('lent: tour à couper')
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'busy', { label: 'busy' })

  assert.deepEqual(await bridge.cancel(zed.sessionId), { interrupted: true })
  assert.equal(bridge.sessions.get(zed.sessionId).turn, 'idle')
  assert.equal((await turn).stopReason, 'cancelled')
  // Acquittement réel ⇒ l'avis nominal, et lui seul (protocole §7) : info
  // éphémère, effacé à l'envoi suivant côté PWA.
  assert.deepEqual(notices.map((n) => [n.text, n.level, n.untilSend]), [['Tour interrompu.', 'info', true]])

  // Tour déjà à l'arrêt : ne rien faire (protocole §3 `interrupt`).
  assert.deepEqual(await bridge.cancel(zed.sessionId), { interrupted: false })
  assert.equal(notices.length, 1)
})

// ---------------------------------------------------------------------------
// Renommer et supprimer — session/set_title, session/delete (docs/fr/acp.md)
// ---------------------------------------------------------------------------

test('set_title : le titre normalisé par l’agent est rendu, la requête est celle du shim', async (t) => {
  const { bridge, zed } = await boot(t)
  const result = await runCommand(bridge, { cmd: 'set_title', sessionId: zed.sessionId, title: '  Nouveau titre  ' })
  assert.deepEqual(result, { title: 'Nouveau titre' })
  // L'agent a annoncé le titre ; Zed le voit passer comme n'importe quel update.
  await until(() => zed.updates.some((u) => u?.sessionUpdate === 'session_info_update' && u.title === 'Nouveau titre'), { label: 'info_update' })
})

test('set_title / delete_session : sans capacité annoncée, refus net (capability_missing)', async (t) => {
  const { bridge, zed } = await boot(t, { env: { ZRA_FAKE_NO_SESSION_CAPS: '1' } })
  await assert.rejects(() => bridge.setTitle(zed.sessionId, 'x'), (err) => err instanceof ShimError && err.code === 'capability_missing')
  await assert.rejects(() => bridge.deleteSession(zed.sessionId), (err) => err instanceof ShimError && err.code === 'capability_missing')
})

test('set_title_local : titre donné à Zed sans passer par l’agent, marqué synthétique', async (t) => {
  const { bridge, zed } = await boot(t, { env: { ZRA_FAKE_NO_SESSION_CAPS: '1' } })
  const before = zed.updates.length
  assert.deepEqual(
    await runCommand(bridge, { cmd: 'set_title_local', sessionId: zed.sessionId, title: '  Nommé par ZRA  ' }),
    { title: 'Nommé par ZRA' },
  )
  // Le titre arrive à Zed comme un update ordinaire, marqué pour ne pas le
  // confondre avec une publication de l'agent (docs/fr/acp.md).
  await until(() => zed.updates.some((u) => u?.title === 'Nommé par ZRA'), { label: 'titre vers Zed' })
  const sent = zed.updates.slice(before).find((u) => u?.title === 'Nommé par ZRA')
  assert.equal(sent.sessionUpdate, 'session_info_update')
  assert.deepEqual(sent._meta, { zra: { synthetic: true } })
  // L'agent, lui, n'en sait rien : même sans capacité, rien ne lui est demandé.
  await assert.rejects(() => bridge.setTitle(zed.sessionId, 'x'), (err) => err.code === 'capability_missing')
})

test('delete_session : coupe un tour en cours puis supprime la session côté agent', async (t) => {
  const { bridge, zed } = await boot(t)
  const turn = zed.prompt('lent: tour à couper')
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'busy', { label: 'busy' })
  assert.deepEqual(await runCommand(bridge, { cmd: 'delete_session', sessionId: zed.sessionId }), { deleted: true })
  assert.equal((await turn).stopReason, 'cancelled')
  // La session n'existe plus : un prompt refusé par l'agent.
  await assert.rejects(() => zed.prompt('après suppression'))
})

test('mode interrupt : on coupe, puis le message part', async (t) => {
  const { bridge, zed } = await boot(t)
  const turn = zed.prompt('lent: tour à couper')
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'busy', { label: 'busy' })

  await bridge.prompt(zed.sessionId, 'stop et envoie', 'interrupt')
  assert.equal((await turn).stopReason, 'cancelled')
  await until(
    () => zed.updates.some((u) => u.content?.text === 'reçu : stop et envoie'),
    { label: 'envoi après interruption' },
  )
})

test('session/resume suivie comme un load (sans rejeu), session/close la retire', async (t) => {
  const { bridge, zed } = await boot(t)
  const closed = []
  bridge.on('session_closed', (e) => closed.push(e.sessionId))

  await zed.request('session/resume', { sessionId: 'reprise', cwd: process.cwd(), mcpServers: [] })
  assert.ok(bridge.sessions.has('reprise'), 'session reprise connue du shim')
  assert.equal(bridge.sessions.get('reprise').currentModeId, 'default')

  await zed.request('session/close', { sessionId: 'reprise' })
  assert.ok(!bridge.sessions.has('reprise'))
  assert.deepEqual(closed, ['reprise'])
  assert.ok(bridge.sessions.has(zed.sessionId), 'les autres sessions restent')
})

test('lien à ouvrir : publié, refusable du mobile, jamais accepté de là', async (t) => {
  const { bridge, zed } = await boot(t, { zed: { answerElicitation: null } })
  const published = []
  bridge.on('update', (u) => { if (u.update.sessionUpdate === 'zra/elicitation') published.push(u.update) })
  const turn = zed.prompt('elicitation: lien')
  const q = await until(() => published[0], { label: 'lien publié' })
  assert.equal(q.mode, 'url')
  assert.equal(q.url, 'https://exemple.test/login')
  assert.equal(q.requestedSchema, undefined)

  // La connexion revient au `localhost` du poste : l'ouvrir du mobile n'aboutirait pas.
  assert.throws(() => bridge.respondElicitation(zed.sessionId, q.requestId, 'accept'), /sur le poste/)
  bridge.respondElicitation(zed.sessionId, q.requestId, 'decline')
  await turn
  assert.equal(zed.updates.find((u) => u.sessionUpdate === 'agent_message_chunk').content.text, 'réponse:{"action":"decline"}')
})

test('question rattachée à une requête de Zed : publiée dans le thread de cette requête', async (t) => {
  const { bridge, zed } = await boot(t, { zed: { answerElicitation: null } })
  const published = []
  bridge.on('update', (u) => { if (u.update.sessionUpdate === 'zra/elicitation') published.push(u) })
  const turn = zed.prompt('question-requete: framework')
  const q = await until(() => published[0], { label: 'question publiée' })
  assert.equal(q.sessionId, zed.sessionId, 'la session du session/prompt cité')
  bridge.respondElicitation(zed.sessionId, q.update.requestId, 'accept', { question_0: 'React' })
  await turn
  assert.match(zed.updates.find((u) => u.sessionUpdate === 'agent_message_chunk').content.text, /"question_0":"React"/)
})

test('question : publiée en zra/elicitation, le mobile répond, Zed retire son formulaire', async (t) => {
  const { bridge, zed } = await boot(t, { zed: { answerElicitation: null } })
  const published = []
  bridge.on('update', (u) => { if (u.update.sessionUpdate === 'zra/elicitation') published.push(u.update) })
  const resolutions = []
  bridge.on('elicitation_resolved', (r) => resolutions.push(r))

  const turn = zed.prompt('question: framework')
  const q = await until(() => published[0], { label: 'question publiée' })
  assert.equal(q.message, 'Quel framework ?')
  assert.equal(q.toolCallId, 'tc-q')
  assert.deepEqual(Object.keys(q.requestedSchema.properties), ['question_0', 'question_0_custom'])

  // Un champ hors schéma ne part pas.
  const res = bridge.respondElicitation(zed.sessionId, q.requestId, 'accept', { question_0: 'Vue', intrus: 1 })
  assert.deepEqual(res, { by: 'mobile', action: 'accept' })
  assert.deepEqual(resolutions, [{ sessionId: zed.sessionId, requestId: q.requestId, action: 'accept', by: 'mobile' }])
  await until(() => zed.cancelled.length, { label: '$/cancel_request' })
  assert.deepEqual(zed.cancelled, [zed.elicitations[0].id])

  await turn
  const reply = zed.updates.find((u) => u.sessionUpdate === 'agent_message_chunk')?.content.text
  assert.equal(reply, 'réponse:{"action":"accept","content":{"question_0":"Vue"}}')
  assert.throws(() => bridge.respondElicitation(zed.sessionId, q.requestId, 'decline'), /déjà répondue/)
})

test('question : le poste répond le premier, le mobile est refusé', async (t) => {
  const { bridge, zed } = await boot(t, { zed: { answerElicitation: { action: 'decline' } } })
  const published = []
  bridge.on('update', (u) => { if (u.update.sessionUpdate === 'zra/elicitation') published.push(u.update) })
  const resolutions = []
  bridge.on('elicitation_resolved', (r) => resolutions.push(r))

  await zed.prompt('question: framework')
  assert.deepEqual(resolutions, [{ sessionId: zed.sessionId, requestId: published[0].requestId, action: 'decline', by: 'desktop' }])
  assert.throws(() => bridge.respondElicitation(zed.sessionId, published[0].requestId, 'accept', {}), /elicitation_expired|déjà répondue/)
})

test('question répondue du mobile : la réponse tardive du poste est avalée', async (t) => {
  const { bridge, zed, agent } = await boot(t, { zed: { answerElicitation: { action: 'decline' }, permissionDelayMs: 300 } })
  const erreurs = []
  agent.stderr.on('data', (c) => erreurs.push(c.toString()))
  const published = []
  bridge.on('update', (u) => { if (u.update.sessionUpdate === 'zra/elicitation') published.push(u.update) })

  const turn = zed.prompt('question: framework')
  const q = await until(() => published[0], { label: 'question publiée' })
  bridge.respondElicitation(zed.sessionId, q.requestId, 'cancel')
  await turn
  await wait(400)
  assert.match(zed.updates.find((u) => u.sessionUpdate === 'agent_message_chunk').content.text, /"action":"cancel"/)
  assert.equal(erreurs.join(''), '')
})

test('set_option : appliqué tout de suite au repos, différé pendant un tour', async (t) => {
  const { bridge, zed } = await boot(t)

  // Mode porté par `configOptions` (comme claude-agent-acp) : set_config_option.
  assert.deepEqual(await bridge.setOption(zed.sessionId, 'mode', 'plan'), { deferred: false })
  assert.equal(bridge.sessions.get(zed.sessionId).currentModeId, 'plan')
  assert.ok(!zed.updates.some((u) => u.sessionUpdate === 'current_mode_update'), 'pas de session/set_mode')
  // Zed apprend le changement par la liste complète de l'agent.
  await until(() => zed.updates.some((u) => u.sessionUpdate === 'config_option_update'
    && u.configOptions.find((o) => o.id === 'mode')?.currentValue === 'plan'), { label: 'miroir vers Zed' })

  const turn = zed.prompt('lent: tour occupé')
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'busy', { label: 'busy' })
  assert.deepEqual(await bridge.setOption(zed.sessionId, 'model', 'lent'), { deferred: true })
  await turn
  // Retour au repos => l'option différée est appliquée.
  await until(() => bridge.sessions.get(zed.sessionId).currentModelId === 'lent', { label: 'option différée' })
})

test('set_option : un réglage générique part sous son id, un booléen avec son type', async (t) => {
  const { bridge, zed } = await boot(t)
  const option = (id) => bridge.sessions.get(zed.sessionId).options.find((o) => o.id === id)

  await bridge.setOption(zed.sessionId, 'effort', 'high')
  assert.equal(option('effort').currentValue, 'high')
  // Le faux agent refuse un `fast` qui n'arriverait pas typé `boolean`.
  await bridge.setOption(zed.sessionId, 'fast', true)
  assert.equal(option('fast').currentValue, true)
})

test('config_option_update : la liste complète republiée par l’agent remplace la nôtre', async (t) => {
  const { bridge, zed } = await boot(t)
  await zed.prompt('effort: à fond')
  await until(
    () => bridge.sessions.get(zed.sessionId).options.find((o) => o.id === 'effort').currentValue === 'high',
    { label: 'effort changé par l’agent' },
  )
})

// ---------------------------------------------------------------------------
// Permissions
// ---------------------------------------------------------------------------

test('permission : le mobile répond à la place de Zed, qui n’a pas encore cliqué', async (t) => {
  const { bridge, zed } = await boot(t, { zed: { answerPermission: null } })
  const demandes = []
  bridge.on('permission', (p) => demandes.push(p))
  const resolutions = []
  bridge.on('permission_resolved', (r) => resolutions.push(r))

  const turn = zed.prompt('permission: écrire un fichier')
  const demande = await until(() => demandes[0], { label: 'demande de permission' })

  // La demande est publiée telle quelle : `toolCall` + `options` de l'agent.
  assert.equal(demande.options.length, 2)
  assert.deepEqual(demande.options.map((o) => o.optionId), ['allow', 'reject'])

  const res = bridge.respondPermission(zed.sessionId, demande.requestId, 'allow')
  assert.deepEqual(res, { by: 'mobile', optionId: 'allow', optionName: 'Autoriser' })
  assert.ok(!bridge.permissions.has(demande.requestId), 'la demande tranchée ne reste pas en mémoire')
  assert.deepEqual(resolutions, [{
    sessionId: zed.sessionId, requestId: demande.requestId,
    optionId: 'allow', optionName: 'Autoriser', by: 'mobile',
  }])

  // Zed retire son invite ; sa réponse d'erreur n'atteint pas l'agent.
  await until(() => zed.cancelled.length, { label: '$/cancel_request' })
  assert.deepEqual(zed.cancelled, [zed.permissions[0].id])

  await turn
  const fin = zed.updates.find((u) => u.sessionUpdate === 'tool_call_update')
  assert.equal(fin.status, 'completed')
})

test('permission : le poste gagne la course, la réponse mobile est refusée', async (t) => {
  const { bridge, zed } = await boot(t, { zed: { answerPermission: 'reject' } })
  const demandes = []
  bridge.on('permission', (p) => demandes.push(p))
  const resolutions = []
  bridge.on('permission_resolved', (r) => resolutions.push(r))

  const turn = zed.prompt('permission: écrire un fichier')
  const demande = await until(() => demandes[0], { label: 'demande de permission' })
  await until(() => resolutions[0], { label: 'arbitrage du poste' })

  assert.equal(resolutions[0].by, 'desktop')
  assert.equal(resolutions[0].optionId, 'reject')
  assert.throws(
    () => bridge.respondPermission(zed.sessionId, demande.requestId, 'allow'),
    /permission_expired|déjà tranchée/,
  )
  await turn
})

test('permission tranchée du mobile : la réponse tardive du poste est avalée, l’agent n’en voit qu’une', async (t) => {
  const { bridge, zed, agent } = await boot(t, { zed: { answerPermission: 'reject', permissionDelayMs: 300 } })
  const erreurs = []
  agent.stderr.on('data', (c) => erreurs.push(c.toString()))
  const demandes = []
  bridge.on('permission', (p) => demandes.push(p))

  const turn = zed.prompt('permission: écrire un fichier')
  const demande = await until(() => demandes[0], { label: 'demande de permission' })

  bridge.respondPermission(zed.sessionId, demande.requestId, 'allow')
  await turn
  await wait(400) // laisse le temps à la réponse tardive du poste d'arriver

  // C'est le mobile qui a tranché, et l'agent n'a pas bronché.
  assert.equal(zed.updates.find((u) => u.sessionUpdate === 'tool_call_update').status, 'completed')
  assert.equal(erreurs.join(''), '')
})

test('permission : une option que l’agent n’a pas proposée est refusée', async (t) => {
  const { bridge, zed } = await boot(t, { zed: { answerPermission: null } })
  const demandes = []
  bridge.on('permission', (p) => demandes.push(p))
  const turn = zed.prompt('permission: écrire un fichier')
  const demande = await until(() => demandes[0], { label: 'demande de permission' })

  assert.throws(() => bridge.respondPermission(zed.sessionId, demande.requestId, 'inventée'), /proposée/)
  bridge.respondPermission(zed.sessionId, demande.requestId, 'reject')
  await turn
})

// ---------------------------------------------------------------------------
// Terminaux (protocole §5)
// ---------------------------------------------------------------------------

test('la sortie d’un terminal devient un zra/terminal_output', async (t) => {
  const { bridge, zed } = await boot(t)
  const published = []
  bridge.on('update', (e) => published.push(e.update))

  await zed.prompt('terminal: echo')
  const sortie = await until(
    () => published.find((u) => u.sessionUpdate === 'zra/terminal_output'),
    { label: 'sortie de terminal' },
  )
  assert.equal(sortie.terminalId, 'term-1')
  assert.equal(sortie.output, 'bonjour\n')
  assert.deepEqual(sortie.exitStatus, { exitCode: 0 })
})

// ---------------------------------------------------------------------------
// Agent sans loadSession
// ---------------------------------------------------------------------------

test('un agent sans loadSession est capté comme tel', async (t) => {
  const { bridge } = await boot(t, { env: { ZRA_FAKE_NO_LOAD_SESSION: '1' } })
  assert.notEqual(bridge.agentCapabilities.loadSession, true)
})

// ---------------------------------------------------------------------------
// Enregistrement des trames
// ---------------------------------------------------------------------------

test('ZRA_RECORD : les trames des deux sens finissent dans un JSONL', async (t) => {
  const dir = join(HERE, 'fixtures-record')
  rmSync(dir, { recursive: true, force: true })
  t.after(() => rmSync(dir, { recursive: true, force: true }))

  const recorder = createRecorder({ enabled: true, agentId: 'fake-acp', dir })
  recorder.write('zed→agent', Buffer.from('{"id":1,"method":"initialize"}\n'))
  recorder.write('agent→zed', Buffer.from('{"id":1,"result":{}}\n'))
  recorder.close()
  await wait(50)

  const lignes = readFileSync(recorder.file, 'utf8').trim().split('\n').map((l) => JSON.parse(l))
  assert.deepEqual(lignes.map((l) => l.direction), ['zed→agent', 'agent→zed'])
  assert.equal(lignes[0].frame, '{"id":1,"method":"initialize"}')
  assert.ok(lignes[0].at)
})

test('sans ZRA_RECORD, l’enregistreur ne touche à rien', () => {
  const recorder = createRecorder({ enabled: false, agentId: 'fake-acp' })
  assert.equal(recorder.file, null)
  recorder.write('zed→agent', Buffer.from('{}\n'))
  recorder.close()
})

test('record : les enregistrements sont purgés au démarrage du shim', () => {
  const dir = mkdtempSync(join(tmpdir(), 'zra-record-'))
  try {
    const vieux = join(dir, '2026-01-01T00-00-00-000Z-a-1.jsonl')
    const recent = join(dir, '2026-01-01T00-00-00-000Z-a-2.jsonl')
    const pasUnRecord = join(dir, 'notes.txt')
    writeFileSync(vieux, 'x'.repeat(10))
    writeFileSync(recent, 'x'.repeat(10))
    writeFileSync(pasUnRecord, 'x'.repeat(10))
    // `vieux` daté de 30 jours (mtime), `recent` d'aujourd'hui.
    const ilYATrenteJours = (Date.now() - 30 * 86_400_000) / 1000
    utimesSync(vieux, ilYATrenteJours, ilYATrenteJours)

    const recorder = createRecorder({ enabled: true, agentId: 'a', dir, maxAgeDays: 7 })
    recorder.close()

    assert.equal(existsSync(vieux), false, 'un JSONL plus vieux que maxAgeDays est purgé')
    assert.equal(existsSync(recent), true, 'un JSONL récent reste')
    assert.equal(existsSync(pasUnRecord), true, 'la purge ne touche que les *.jsonl')
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

// ---- confirmation d'un prompt injecté (mode auto) --------------------

test('prompt confirmé : accepté au premier update, refusé sur erreur, muet au délai', async () => {
  const { AcpBridge } = await import('../acp.js')
  const sent = []
  const bridge = new AcpBridge({ toAgent: (raw) => sent.push(JSON.parse(raw.toString())) })
  // Une session ouverte par Zed, vue passer par le shim.
  bridge.observeFromZed({ jsonrpc: '2.0', id: 1, method: 'session/new', params: { cwd: '/tmp' } })
  bridge.observeFromAgent({ jsonrpc: '2.0', id: 1, result: { sessionId: 's1' } })
  const failed = []
  bridge.on('prompt_failed', (e) => failed.push(e))

  // Accepté : le premier session/update tranche.
  const ok = bridge.prompt('s1', 'un', 'queue', { confirmMs: 1000 })
  await new Promise((r) => setImmediate(r))
  bridge.observeFromAgent({ jsonrpc: '2.0', method: 'session/update', params: { sessionId: 's1', update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'ok' } } } })
  assert.deepEqual(await ok, { queued: false, confirmed: true })
  bridge.observeFromAgent({ jsonrpc: '2.0', id: sent.at(-1).id, result: { stopReason: 'end_turn' } })

  // Refusé : l'erreur remonte à l'appelant, sans avis en double.
  const ko = bridge.prompt('s1', 'deux', 'queue', { confirmMs: 1000 })
  await new Promise((r) => setImmediate(r))
  bridge.observeFromAgent({ jsonrpc: '2.0', id: sent.at(-1).id, error: { code: -32000, message: 'non' } })
  await assert.rejects(ko, (e) => e.code === 'prompt_refused' && /non/.test(e.message))
  assert.equal(failed.length, 0)

  // Muet : envoyé, non confirmé — pas de repli qui doublerait le message.
  const mute = bridge.prompt('s1', 'trois', 'queue', { confirmMs: 50 })
  assert.deepEqual(await mute, { queued: false, confirmed: false })

  // Sans confirmation demandée, un refus reste un avis.
  bridge.observeFromAgent({ jsonrpc: '2.0', id: sent.at(-1).id, result: {} })
  await bridge.prompt('s1', 'quatre')
  bridge.observeFromAgent({ jsonrpc: '2.0', id: sent.at(-1).id, error: { code: -32000, message: 'refus' } })
  assert.equal(failed.length, 1)
})

// ---------------------------------------------------------------------------
// Agent muet — tour clos d'office (panne réelle du 2026-10-03)
//
// `turn` est déduit des seuls `session/prompt` en vol : un agent qui ne répond
// jamais laissait le tour `busy` pour toujours, le mobile en chargement infini,
// et Stop n'y changeait rien — il affichait « tour interrompu » sans refermer le
// tour. Ce qui suit verrouille les trois sorties : interruption non acquittée,
// garde-fou sur silence, et réponse tardive d'un tour déjà clos.
// ---------------------------------------------------------------------------

/** Pont nu, sans processus, avec une session `s1` ouverte : pour les tests d'horloge. */
function bareBridge(sent, opts = {}) {
  const bridge = new AcpBridge({
    toAgent: (raw) => sent.push(JSON.parse(raw.toString())),
    turnTimeoutMs: 1000,
    ...opts,
  })
  bridge.observeFromZed({ jsonrpc: '2.0', id: 1, method: 'session/new', params: { cwd: '/tmp' } })
  bridge.observeFromAgent({ jsonrpc: '2.0', id: 1, result: { sessionId: 's1' } })
  return bridge
}

const zedPrompt = (bridge, text, id = 2) =>
  bridge.observeFromZed({ jsonrpc: '2.0', id, method: 'session/prompt', params: { sessionId: 's1', prompt: [{ type: 'text', text }] } })

const agentChunk = () => ({
  jsonrpc: '2.0', method: 'session/update',
  params: { sessionId: 's1', update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: '.' } } },
})

const noticesOf = (bridge) => {
  const notices = []
  bridge.on('update', (e) => { if (e.update.sessionUpdate === 'zra/notice') notices.push(e.update) })
  return notices
}

test('stop sur un agent muet : le tour est clos d’office et le fil le dit', async (t) => {
  const { bridge, zed } = await boot(t, { shimOpts: { cancelTimeoutMs: 200 } })
  const notices = noticesOf(bridge)

  // L'agent accepte le prompt puis se tait : il n'acquittera pas le cancel.
  let rendu = false
  const turn = zed.prompt('muet: ne répondra jamais')
  turn.then(() => { rendu = true }, () => { rendu = true })
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'busy', { label: 'busy' })

  assert.deepEqual(await bridge.cancel(zed.sessionId), { interrupted: true })
  assert.equal(bridge.sessions.get(zed.sessionId).turn, 'idle')
  // Pas « tour interrompu » : ce serait mentir, l'agent n'a rien acquitté.
  assert.equal(notices.length, 1)
  assert.match(notices[0].text, /pas acquitté/)
  assert.match(notices[0].text, /Rouvre le thread dans Zed/)
  assert.equal(notices[0].level, 'warn')
  // Zed, lui, attend toujours sa réponse : on a cessé d'y croire, pas lui.
  assert.equal(rendu, false)
})

test('stop et envoie sur un agent muet : un seul prompt en vol, pas d’orphelin', async (t) => {
  const { bridge, zed } = await boot(t, { shimOpts: { cancelTimeoutMs: 200 } })

  zed.prompt('muet: premier tour')
  await until(() => bridge.sessions.get(zed.sessionId).turn === 'busy', { label: 'busy' })

  await bridge.prompt(zed.sessionId, 'muet: second tour', 'interrupt')
  // Sans clôture d'office, le tour non acquitté s'ajouterait au nouveau prompt :
  // `turn` ne reviendrait plus jamais à `idle`, même l'agent reparti.
  assert.equal(bridge.sessions.get(zed.sessionId).pendingPrompts.size, 1)
})

test('garde-fou : un tour sans signe de vie est clos, la file conservée', async () => {
  const sent = []
  const bridge = bareBridge(sent)
  const notices = noticesOf(bridge)
  const turns = []
  bridge.on('state', (s) => turns.push(s.turn))

  zedPrompt(bridge, 'bonjour')
  const st = bridge.sessions.get('s1')
  assert.equal(st.turn, 'busy')
  bridge.sessions.enqueue('s1', 'en attente')

  // Sous le délai : rien ne bouge.
  bridge.sessions.sweep(st.lastActivity + 999)
  assert.equal(st.turn, 'busy')
  assert.equal(notices.length, 0)

  // Délai atteint sans un seul `session/update` : clôture d'office.
  bridge.sessions.sweep(st.lastActivity + 1000)
  assert.equal(st.turn, 'idle')
  assert.equal(turns.at(-1), 'idle')
  // La file ne part pas dans le vide : elle reste visible et annulable.
  assert.equal(st.queue.length, 1)
  assert.equal(sent.length, 0, 'rien n’est écrit vers l’agent')
  assert.equal(notices.length, 1)
  assert.match(notices[0].text, /ne répond plus/)
  assert.match(notices[0].text, /1 message\(s\) en attente conservé/)
  bridge.shutdown()
})

test('garde-fou : le silence se mesure depuis le dernier signe de vie', () => {
  const bridge = bareBridge([])
  const st = bridge.sessions.get('s1')
  zedPrompt(bridge, 'un long tour')

  // Un tour long qui stream n'est pas un tour pendu : chaque `update` repousse
  // l'échéance. `lastActivity` est remis à une valeur synthétique pour balayer à
  // heure fixe, sans horloge simulée.
  for (const at of [10_000, 20_000, 30_000]) {
    const avant = st.lastActivity
    bridge.observeFromAgent(agentChunk())
    assert.ok(st.lastActivity >= avant, 'un update rafraîchit le dernier signe de vie')
    st.lastActivity = at
    bridge.sessions.sweep(at + 999)
    assert.equal(st.turn, 'busy', `tour coupé à tort après l'update de ${at}`)
  }

  st.lastActivity = 40_000
  bridge.sessions.sweep(41_000)
  assert.equal(st.turn, 'idle')
  bridge.shutdown()
})

test('une réponse tardive après clôture d’office ne dépile pas la file', async () => {
  const sent = []
  const bridge = bareBridge(sent)

  await bridge.prompt('s1', 'premier')
  bridge.sessions.enqueue('s1', 'second')
  const abandonne = sent.at(-1).id
  bridge.forceIdle('s1', 'agent muet')
  const avant = sent.length

  // L'agent se réveille et répond au prompt abandonné.
  bridge.observeFromAgent({ jsonrpc: '2.0', id: abandonne, result: { stopReason: 'end_turn' } })
  await wait(20)

  assert.equal(bridge.sessions.get('s1').turn, 'idle')
  assert.equal(bridge.sessions.get('s1').queue.length, 1, 'la file ne part pas toute seule')
  assert.equal(sent.length, avant, 'rien de plus n’est écrit vers l’agent')
  bridge.shutdown()
})

test('une réponse tardive ne confirme pas le verdict d’un autre prompt', async () => {
  const sent = []
  const bridge = bareBridge(sent)

  // Premier prompt, abandonné par une clôture d'office…
  const premier = bridge.prompt('s1', 'premier', 'queue', { confirmMs: 5000 })
  await new Promise((r) => setImmediate(r))
  const abandonne = sent.at(-1).id
  bridge.forceIdle('s1', 'agent muet')
  // …rendu à son appelant sans verdict, plutôt que de le laisser pendre.
  assert.deepEqual(await premier, { queued: false, confirmed: false })

  // Un second prompt, dont on attend le verdict.
  const second = bridge.prompt('s1', 'second', 'queue', { confirmMs: 5000 })
  await new Promise((r) => setImmediate(r))

  // La réponse du premier ne doit pas trancher pour le second.
  bridge.observeFromAgent({ jsonrpc: '2.0', id: abandonne, result: { stopReason: 'end_turn' } })
  await wait(20)
  assert.equal(bridge.sessions.get('s1').turn, 'busy', 'le second prompt est toujours en vol')

  bridge.observeFromAgent(agentChunk())
  assert.deepEqual(await second, { queued: false, confirmed: true })
  bridge.observeFromAgent({ jsonrpc: '2.0', id: sent.at(-1).id, result: { stopReason: 'end_turn' } })
  bridge.shutdown()
})

test('filet : une exception non rattrapée journalise sans tuer le processus', async (t) => {
  const { safetyNet } = await import('../index.js')
  const logs = []
  const before = {
    uncaught: process.listeners('uncaughtException'),
    rejection: process.listeners('unhandledRejection'),
  }
  safetyNet({ error: (m) => logs.push(m) })
  t.after(() => {
    for (const fn of process.listeners('uncaughtException')) if (!before.uncaught.includes(fn)) process.off('uncaughtException', fn)
    for (const fn of process.listeners('unhandledRejection')) if (!before.rejection.includes(fn)) process.off('unhandledRejection', fn)
  })
  process.listeners('uncaughtException').at(-1)(new Error('boom'))
  process.listeners('unhandledRejection').at(-1)(new Error('rejet'))
  assert.equal(logs.length, 2)
  assert.match(logs[0], /boom/)
  assert.match(logs[1], /rejet/)
})

test('sortie : stdout est vidé avant process.exit', async () => {
  const { flushThenExit } = await import('../index.js')
  const stream = { writableLength: 10 }
  const exits = []
  flushThenExit(stream, 7, (c) => exits.push(c))
  await new Promise((r) => setTimeout(r, 60))
  assert.deepEqual(exits, [], 'tant que le tampon est plein, on attend')
  stream.writableLength = 0
  await new Promise((r) => setTimeout(r, 60))
  assert.deepEqual(exits, [7])
})
