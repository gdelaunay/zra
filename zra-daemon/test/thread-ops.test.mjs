// Opérations ACP sur les threads : rename/delete, tombstones, titres
// superposés, gating par capacités — contre la fixture SQLite et des
// doublures de shim/host/loader.

import { test } from 'node:test'
import assert from 'node:assert/strict'
import { EventEmitter } from 'node:events'
import { mkdtempSync, rmSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { ThreadOps } from '../thread-ops.js'
import { ThreadsIndex } from '../threads-index.js'
import { ShimRegistry } from '../shim-registry.js'
import { ensureFixture, FIXTURE } from '../../scripts/make-fixture.mjs'

ensureFixture(FIXTURE)

const A = '0000000000000000000000000000000a'
const B = '0000000000000000000000000000000b'
const SESS_A = 'aaaaaaaa-0000-4000-8000-000000000001'
const SESS_B = 'aaaaaaaa-0000-4000-8000-000000000002'

/** Index réel sur la fixture, branché sur les tombstones et titres de `ops`. */
function open(t, ops, { shims = null } = {}) {
  const index = new ThreadsIndex({
    file: FIXTURE, pollMs: 50, shims,
    isDeleted: (sessionId) => ops.deleted.has(sessionId),
    renameOverlay: (sessionId) => ops.renames.get(sessionId) ?? null,
  })
  t.after(() => index.stop())
  index.refresh({ force: true })
  return index
}

function doubles() {
  const calls = []
  return {
    calls,
    host: { command: async (sessionId, cmd, payload) => { calls.push({ via: 'shim', sessionId, cmd, payload }); return { title: payload.title } } },
    loader: { operate: async (threadId, method, params, capability) => { calls.push({ via: 'loader', threadId, method, params, capability }); return { title: params.title } } },
  }
}

function tempFile(t) {
  const dir = mkdtempSync(join(tmpdir(), 'zra-ops-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  return join(dir, 'thread-ops.json')
}

test('rename : thread vivant par le shim, thread fermé par client jetable', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  shims.register({ shimId: 's1', agentId: 'claude-acp', capabilities: { sessionCapabilities: { title: {}, delete: {} } }, sessions: [SESS_A] })
  const index = open(t, ops, { shims })
  const { calls, host, loader } = doubles()
  ops.bind({ threads: index, shims, host, loader })

  const live = await ops.rename(A, '  Titre vivant  ')
  assert.equal(live.title, 'Titre vivant')
  assert.deepEqual(calls[0], { via: 'shim', sessionId: SESS_A, cmd: 'set_title', payload: { title: 'Titre vivant' } })

  await ops.rename(B, 'Titre fermé')
  assert.equal(calls[1].via, 'loader')
  assert.equal(calls[1].method, 'session/set_title')
  assert.equal(calls[1].capability, 'title')

  // Le titre est superposé dès la projection, sans attendre Zed.
  assert.equal(index.get(A).title, 'Titre vivant')
  assert.equal(index.get(B).title, 'Titre fermé')
})

test('delete : tombstone masque la ligne, et survit au redémarrage', async (t) => {
  const file = tempFile(t)
  const ops = new ThreadOps({ file })
  const shims = new ShimRegistry()
  const index = open(t, ops, { shims })
  const { calls, host, loader } = doubles()
  ops.bind({ threads: index, shims, host, loader })

  await ops.delete(B)
  assert.equal(calls[0].via, 'loader')
  assert.equal(calls[0].method, 'session/delete')
  assert.equal(calls[0].capability, 'delete')
  assert.equal(index.get(B), null, 'la ligne de Zed reste, mais l’index la masque')
  assert.ok(index.threads.length === 5)

  // Redémarrage : le tombstone est relu, la ligne ne ressuscite pas.
  const ops2 = new ThreadOps({ file })
  const index2 = open(t, ops2, { shims })
  assert.equal(index2.get(B), null)
})

test('delete : un titre superposé part avec le thread', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  const index = open(t, ops, { shims })
  const { host, loader } = doubles()
  ops.bind({ threads: index, shims, host, loader })
  await ops.rename(B, 'Avant suppression')
  assert.ok(ops.renames.has(SESS_B))
  await ops.delete(B)
  assert.ok(!ops.renames.has(SESS_B))
})

test('reconcile : un renommage fait dans Zed prime, un titre rattrapé retire la superposition', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const raw = new Map()
  const threads = {
    rawOf: (sessionId) => raw.get(sessionId) ?? null,
    refresh: () => {},
  }
  ops.bind({ threads, shims: new ShimRegistry(), host: null, loader: null })
  ops.renames.set(SESS_A, 'Titre ZRA')
  ops.renames.set(SESS_B, 'Titre ZRA 2')

  // Zed n'a rien écrit : les superpositions tiennent.
  raw.set(SESS_A, { title: 'Ancien', override: null })
  raw.set(SESS_B, { title: 'Ancien', override: null })
  ops.reconcile()
  assert.equal(ops.renames.size, 2)

  // La base a rattrapé le titre A ; l'utilisateur a renommé B dans Zed.
  raw.set(SESS_A, { title: 'Titre ZRA', override: null })
  raw.set(SESS_B, { title: 'Titre ZRA 2', override: 'Choix dans Zed' })
  ops.reconcile()
  assert.equal(ops.renames.size, 0)
})

test('capacités : apprises à l’initialize, le shim vivant fait foi', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  const index = open(t, ops, { shims })
  ops.bind({ threads: index, shims, host: null, loader: null })

  // Un shim pas encore initialisé n'apprend rien.
  ops.noteCaps('claude-acp', {})
  assert.equal(ops.capsFor(index.get(A)), null)

  ops.noteCaps('claude-acp', { loadSession: true, sessionCapabilities: { title: {}, delete: {} } })
  assert.deepEqual(ops.capsFor(index.get(A)), { title: true, delete: true, embedded: false })
  assert.deepEqual(ops.capsFor(index.get(B)), { title: true, delete: true, embedded: false }, 'cache par agent pour les threads fermés')

  // Agent sans capacités de session : connu, donc masqué.
  ops.noteCaps('gemini-acp', { loadSession: true })
  const gemini = { agentId: 'gemini-acp', sessionId: 'x' }
  assert.deepEqual(ops.capsFor(gemini), { title: false, delete: false, embedded: false })

  // embeddedContext (mentions D1) est appris aussi.
  ops.noteCaps('qwen-acp', { promptCapabilities: { embeddedContext: true } })
  assert.deepEqual(ops.capsFor({ agentId: 'qwen-acp', sessionId: 'x' }), { title: false, delete: false, embedded: true })

  // Le shim vivant prime sur le cache.
  shims.register({ shimId: 's1', agentId: 'claude-acp', capabilities: { sessionCapabilities: { title: {} } }, sessions: [SESS_A] })
  assert.deepEqual(ops.capsFor(index.get(A)), { title: true, delete: false, embedded: false })
})

test('rename : erreurs du protocole (thread inconnu, sans session, titre vide)', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  const index = open(t, ops, { shims })
  const { host, loader } = doubles()
  ops.bind({ threads: index, shims, host, loader })

  await assert.rejects(() => ops.rename('inexistant', 'x'), (err) => err.code === 'unknown_thread')
  await assert.rejects(() => ops.rename('0000000000000000000000000000000d', 'x'), (err) => err.code === 'no_session')
  await assert.rejects(() => ops.rename(A, '   '), (err) => err.code === 'inject_failed')
})

test('état persisté : tombstones, titres et capacités relus au démarrage', async (t) => {
  const file = tempFile(t)
  const ops = new ThreadOps({ file })
  ops.deleted.add(SESS_A)
  ops.renames.set(SESS_B, 'Titre')
  ops.caps.set('claude-acp', { title: true, delete: false })
  ops.save()

  const ops2 = new ThreadOps({ file })
  assert.ok(ops2.deleted.has(SESS_A))
  assert.equal(ops2.renames.get(SESS_B), 'Titre')
  assert.deepEqual(ops2.caps.get('claude-acp'), { title: true, delete: false })
})

// ---------------------------------------------------------------------------
// Titre de repli : l'agent ne sait pas `session/set_title` (docs/fr/acp.md)
// ---------------------------------------------------------------------------

test('rename : sans capacité côté agent, le shim donne le titre à Zed', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  shims.register({ shimId: 's1', agentId: 'claude-acp', capabilities: {}, sessions: [SESS_A] })
  const index = open(t, ops, { shims })
  const { calls, host, loader } = doubles()
  ops.bind({ threads: index, shims, host, loader })
  ops.noteCaps('claude-acp', { loadSession: true })

  // Capacité connue à faux : rien ne part vers l'agent, tout va à Zed.
  const live = await ops.rename(A, 'Titre de repli')
  assert.equal(live.title, 'Titre de repli')
  assert.deepEqual(calls, [{ via: 'shim', sessionId: SESS_A, cmd: 'set_title_local', payload: { title: 'Titre de repli' } }])
  assert.equal(index.get(A).title, 'Titre de repli', 'superposé sans attendre Zed')
})

test('rename : un refus de l’agent bascule sur le shim, thread vivant', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  shims.register({ shimId: 's1', agentId: 'claude-acp', capabilities: { sessionCapabilities: { title: {} } }, sessions: [SESS_A] })
  const index = open(t, ops, { shims })
  const calls = []
  const host = {
    command: async (sessionId, cmd, payload) => {
      calls.push(cmd)
      if (cmd === 'set_title') throw Object.assign(new Error('Method not found'), { code: 'inject_failed' })
      return { title: payload.title }
    },
  }
  ops.bind({ threads: index, shims, host, loader: null })

  assert.equal((await ops.rename(A, 'Malgré le refus')).title, 'Malgré le refus')
  assert.deepEqual(calls, ['set_title', 'set_title_local'])
})

test('rename : thread fermé, agent sans capacité ⇒ dit d’ouvrir le thread dans Zed', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  const index = open(t, ops, { shims })
  const { host, loader } = doubles()
  ops.bind({ threads: index, shims, host, loader })
  ops.noteCaps('claude-acp', { loadSession: true })

  await assert.rejects(
    () => ops.rename(B, 'Sans Zed'),
    (err) => err.code === 'capability_missing' && /ouvrez-le/.test(err.message),
  )
})

test('titre de repli : armé à l’envoi, injecté après le tour et le délai de grâce', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  shims.register({ shimId: 's1', agentId: 'opencode', capabilities: {}, sessions: [SESS_A] })
  const calls = []
  const host = { command: async (sessionId, cmd, payload) => { calls.push({ cmd, payload }); return { title: payload.title } } }
  const state = { turn: 'busy' }
  const threads = { rawOf: () => null, refresh: () => {}, get: () => null }
  ops.bind({ threads, shims, host, loader: null, states: { get: () => state } })

  // Le titre vient du premier message, blocs ACP compactés (mention = @nom).
  ops.armTitle({ threadId: A, sessionId: SESS_A, agentId: 'opencode' }, [
    { type: 'text', text: '  Corrige\n  le   bug ' },
    { type: 'resource_link', uri: 'file:///a.js', name: 'a.js' },
  ])
  assert.equal(ops.titleWatch.get(SESS_A).title, 'Corrige le bug @a.js')

  // Tour en cours : rien ne part, même après le délai.
  ops.titleWatch.get(SESS_A).since -= 120_000
  ops.noteStatesChange(A)
  assert.equal(calls.length, 0)

  // Tour fini : injection par le shim, titre superposé en attendant Zed.
  state.turn = 'idle'
  ops.noteStatesChange(A)
  await new Promise((r) => setTimeout(r, 0))
  assert.deepEqual(calls, [{ cmd: 'set_title_local', payload: { title: 'Corrige le bug @a.js' } }])
  assert.equal(ops.renames.get(SESS_A), 'Corrige le bug @a.js')
  assert.equal(ops.titleWatch.size, 0)
})

test('titre de repli : effacé si l’agent ou Zed nomme entre-temps', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  shims.register({ shimId: 's1', agentId: 'opencode', capabilities: {}, sessions: [SESS_A] })
  const calls = []
  const host = { command: async (sessionId, cmd, payload) => { calls.push(cmd); return { title: payload.title } } }
  const raw = new Map()
  const threads = { rawOf: (s) => raw.get(s) ?? null, refresh: () => {}, get: () => null }
  ops.bind({ threads, shims, host, loader: null, states: { get: () => ({ turn: 'idle' }) } })

  // L'agent publie un titre : son travail, le repli tombe.
  ops.armTitle({ threadId: A, sessionId: SESS_A, agentId: 'opencode' }, 'Un message')
  ops.noteAgentTitle({ threadId: A, update: { sessionUpdate: 'session_info_update', title: 'Nommé par l’agent' } })
  assert.equal(ops.titleWatch.size, 0)

  // Zed a le titre en base : rien à armer.
  raw.set(SESS_A, { title: 'Déjà nommé', override: null })
  ops.armTitle({ threadId: A, sessionId: SESS_A, agentId: 'opencode' }, 'Un autre message')
  assert.equal(ops.titleWatch.size, 0)
  assert.deepEqual(calls, [])
})

test('titre de repli : un message sans texte n’arme rien', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  shims.register({ shimId: 's1', agentId: 'opencode', capabilities: {}, sessions: [SESS_A] })
  ops.bind({
    threads: { rawOf: () => null, refresh: () => {}, get: () => null },
    shims,
    host: { command: async () => ({}) },
    loader: null,
    states: { get: () => ({ turn: 'idle' }) },
  })
  ops.armTitle({ threadId: A, sessionId: SESS_A, agentId: 'opencode' }, [{ type: 'image', data: 'x', mimeType: 'image/png' }])
  assert.equal(ops.titleWatch.size, 0)
})

test('titre de repli : le minuteur d’un tour en cours n’injecte pas', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  shims.register({ shimId: 's1', agentId: 'opencode', capabilities: {}, sessions: [SESS_A] })
  const calls = []
  const host = { command: async (sessionId, cmd, payload) => { calls.push(cmd); return { title: payload.title } } }
  const state = { turn: 'busy' }
  ops.bind({
    threads: { rawOf: () => null, refresh: () => {}, get: () => null },
    shims, host, loader: null, states: { get: () => state },
  })

  ops.armTitle({ threadId: A, sessionId: SESS_A, agentId: 'opencode' }, 'Long tour')
  // Délai écoulé mais tour toujours en cours : le minuteur passe, sans injecter.
  ops.titleWatch.get(SESS_A).since -= 120_000
  await ops.flushTitle(SESS_A)
  assert.deepEqual(calls, [])
  assert.ok(ops.titleWatch.has(SESS_A), 'la surveillance reste armée')

  // Fin de tour : l'injection part, une seule fois.
  state.turn = 'idle'
  ops.noteStatesChange(A)
  await new Promise((r) => setTimeout(r, 0))
  assert.deepEqual(calls, ['set_title_local'])
  state.turn = 'idle'
  ops.noteStatesChange(A)
  assert.deepEqual(calls, ['set_title_local'], 'une seule tentative par session')
})

// ---------------------------------------------------------------------------
// Titres uniques dans le projet : le titre est la clé du sidebar (limitations)
// ---------------------------------------------------------------------------

/** Index minimal : deux threads du même projet, un troisième ailleurs. */
function indexOf(rows) {
  const byId = new Map(rows.map((r) => [r.threadId, r]))
  return {
    rows,
    threads: rows,
    get: (id) => byId.get(id) ?? null,
    rawOf: (sessionId) => {
      const row = rows.find((r) => r.sessionId === sessionId)
      return row ? { title: row.rawTitle ?? '', override: row.override ?? null } : null
    },
    refresh: () => {},
  }
}

const PROJET = ['C:\p']
const AUTRE = ['C:\q']

test('titre unique : suffixe quand un homonyme existe dans le projet, pas ailleurs', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  shims.register({ shimId: 's1', agentId: 'pi-acp', capabilities: {}, sessions: [SESS_A, SESS_B] })
  const calls = []
  const index = indexOf([
    { threadId: A, sessionId: SESS_A, agentId: 'pi-acp', title: 'coucou', folderPaths: PROJET },
    { threadId: B, sessionId: SESS_B, agentId: 'pi-acp', title: '', folderPaths: PROJET },
    { threadId: 'c', sessionId: 'sess-c', agentId: 'pi-acp', title: 'coucou', folderPaths: AUTRE },
  ])
  const host = { command: async (sessionId, cmd, payload) => { calls.push({ cmd, title: payload.title }); return { title: payload.title } } }
  ops.bind({ threads: index, shims, host, loader: null, states: { get: () => ({ turn: 'idle' }) } })

  assert.equal(ops.uniqueTitle(index.get(B), 'coucou'), 'coucou (2)', 'même projet : sufixé')
  assert.equal(ops.uniqueTitle(index.get(B), 'autre chose'), 'autre chose')

  // L'agent nomme le thread B comme le A : Zed reçoit le titre suffixé.
  ops.noteAgentTitle({ threadId: B, update: { sessionUpdate: 'session_info_update', title: 'coucou' } })
  await new Promise((r) => setTimeout(r, 0))
  assert.deepEqual(calls, [{ cmd: 'set_title_local', title: 'coucou (2)' }])
  assert.equal(ops.renames.get(SESS_B), 'coucou (2)')

  // Rejoué tel quel (publication au chargement) : rien de neuf à écrire.
  index.rawOf = (sessionId) => (sessionId === SESS_B ? { title: 'coucou (2)', override: null } : { title: 'coucou', override: null })
  ops.noteAgentTitle({ threadId: B, update: { sessionUpdate: 'session_info_update', title: 'coucou' } })
  await new Promise((r) => setTimeout(r, 0))
  assert.equal(calls.length, 1)

  // Un titre choisi dans Zed prime : on n'y touche pas.
  const renamed = indexOf([
    { threadId: A, sessionId: SESS_A, agentId: 'pi-acp', title: 'coucou', folderPaths: PROJET },
    { threadId: B, sessionId: SESS_B, agentId: 'pi-acp', title: 'coucou', folderPaths: PROJET, titleOverridden: true },
  ])
  ops.bind({ threads: renamed, shims, host, loader: null, states: { get: () => ({ turn: 'idle' }) } })
  ops.noteAgentTitle({ threadId: B, update: { sessionUpdate: 'session_info_update', title: 'coucou' } })
  await new Promise((r) => setTimeout(r, 0))
  assert.equal(calls.length, 1)
})

test('titre de repli : le suffixe s’applique aussi à l’injection', async (t) => {
  const ops = new ThreadOps({ file: tempFile(t) })
  const shims = new ShimRegistry()
  shims.register({ shimId: 's1', agentId: 'opencode', capabilities: {}, sessions: [SESS_A, SESS_B] })
  const calls = []
  const index = indexOf([
    { threadId: A, sessionId: SESS_A, agentId: 'opencode', title: 'coucou', folderPaths: PROJET },
    { threadId: B, sessionId: SESS_B, agentId: 'opencode', title: '', folderPaths: PROJET },
  ])
  const host = { command: async (sessionId, cmd, payload) => { calls.push(payload.title); return { title: payload.title } } }
  ops.bind({ threads: index, shims, host, loader: null, states: { get: () => ({ turn: 'idle' }) } })

  ops.armTitle(index.get(B), 'coucou')
  ops.titleWatch.get(SESS_B).since -= 120_000
  ops.noteStatesChange(B)
  await new Promise((r) => setTimeout(r, 0))
  assert.deepEqual(calls, ['coucou (2)'])
})
