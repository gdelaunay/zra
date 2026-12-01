// Scénario vitrine (`?mock=vitrine`, `?mock=vitrine-en` pour le README anglais) :
// données propres pour les captures. Un agent corrige une issue (fictive) du
// dépôt Zed depuis le mobile.

import {
  agentChunk, userChunk, thought, toolCall, toolUpdate, diff, terminal, content,
  termOut, plan, usage, sessionInfo, permission, stream,
} from './scenarios.js'

const now = Date.now()
const ago = (ms) => new Date(now - ms).toISOString()
const MIN = 60_000, HOUR = 3_600_000, DAY = 86_400_000

const EN = typeof location !== 'undefined' && new URLSearchParams(location.search).get('mock') === 'vitrine-en'
const L = (fr, en) => (EN ? en : fr)

const DEV = 'C:/Users/gd/dev'
export const SHOWCASE_THREAD = 'z1e7d001'
const TITLE = L('Git panel : le raccourci ne referme pas le panneau', 'Git panel: the shortcut never closes the panel')

export const MACHINES = {
  'mock-desk': {
    name: L('BUREAU', 'DESKTOP'),
    os: 'Windows 11',
    zedRunning: true,
    version: '0.1.0',
    home: 'C:/Users/gd',
    projects: [
      { folderPaths: [`${DEV}/zed`], open: true },
      { folderPaths: [`${DEV}/zra`], open: true },
      { folderPaths: [`${DEV}/blog`], open: false },
    ],
    threads: [
      {
        threadId: SHOWCASE_THREAD, sessionId: 'sess-zed-1', agentId: 'claude-zra',
        title: TITLE,
        folderPaths: [`${DEV}/zed`], projectOpen: true,
        updatedAt: ago(20_000), archived: false, state: 'live',
      },
      {
        threadId: 'z1e7d002', sessionId: 'sess-zed-2', agentId: 'claude-zra',
        title: L('Revue de la PR #4 : tests du project panel', 'Review PR #4: project panel tests'),
        folderPaths: [`${DEV}/zed`], projectOpen: true,
        updatedAt: ago(2 * HOUR), archived: false, state: 'closed',
      },
      {
        threadId: 'z1e7d003', sessionId: 'sess-zra-1', agentId: 'claude-zra',
        title: L('Notifications push en fin de tour', 'Push notifications at end of turn'),
        folderPaths: [`${DEV}/zra`], projectOpen: true,
        updatedAt: ago(35 * MIN), archived: false, state: 'live',
      },
      {
        threadId: 'z1e7d004', sessionId: 'sess-zra-2', agentId: 'codex-acp',
        title: L('Audit des dépendances', 'Dependency audit'),
        folderPaths: [`${DEV}/zra`], projectOpen: true,
        updatedAt: ago(5 * HOUR), archived: false, state: 'closed',
      },
      {
        threadId: 'z1e7d005', sessionId: 'sess-blog-1', agentId: 'claude-zra',
        title: L('Article : piloter Zed depuis son téléphone', 'Blog post: driving Zed from your phone'),
        folderPaths: [`${DEV}/blog`], projectOpen: false,
        updatedAt: ago(1 * DAY), archived: false, state: 'closed',
      },
    ],
  },
  'mock-laptop': {
    name: L('PORTABLE', 'LAPTOP'),
    os: 'Windows 11',
    zedRunning: true,
    version: '0.1.0',
    home: 'C:/Users/gd',
    threads: [
      {
        threadId: 'z1e7d101', sessionId: 'sess-lap-1', agentId: 'gemini-acp',
        title: L('Migration du site vers Astro 5', 'Migrate the site to Astro 5'),
        folderPaths: ['D:/src/site'], projectOpen: true,
        updatedAt: ago(4 * MIN), archived: false, state: 'live',
      },
      {
        threadId: 'z1e7d102', sessionId: 'sess-lap-2', agentId: 'claude-zra',
        title: L('Script de sauvegarde du NAS', 'NAS backup script'),
        folderPaths: ['D:/src/homelab'], projectOpen: true,
        updatedAt: ago(3 * DAY), archived: false, state: 'closed',
      },
    ],
  },
}

// Projet hors sidebar : apparaît sous « Projets récents ».
MACHINES['mock-desk'].threads.push({
  threadId: 'z1e7d006', sessionId: 'sess-cli-1', agentId: 'claude-zra',
  title: L('Prototype de CLI en Rust', 'Rust CLI prototype'),
  folderPaths: [`${DEV}/prototypes/cli`], projectOpen: false,
  updatedAt: ago(3 * DAY), archived: false, state: 'closed',
})

// Poste éteint : reste hors ligne.
MACHINES['mock-nas'] = { name: L('SERVEUR-MAISON', 'HOME-SERVER'), offline: true, threads: [] }

export const HISTORIES = {
  z1e7d002: [
    userChunk(L('Relis la PR #4 et dis-moi si les tests couvrent le renommage.', 'Review PR #4 and tell me if the tests cover renaming.')),
    agentChunk(L('Les tests couvrent le renommage simple, pas le conflit de nom. Je propose un cas en plus.\n', 'They cover a simple rename, not a name clash. I suggest one more case.\n')),
  ],
  z1e7d004: [
    userChunk(L('Fais un audit rapide des dépendances.', 'Run a quick dependency audit.')),
    agentChunk(L('Aucune vulnérabilité connue. `ws` peut passer en 8.18 sans changement d’API.\n', 'No known vulnerabilities. `ws` can move to 8.18 with no API change.\n')),
  ],
  z1e7d005: [
    userChunk(L('Écris le plan d’un article sur ZRA.', 'Outline a blog post about ZRA.')),
    agentChunk(L('1. Le problème : l’agent bosse, on est loin du clavier\n2. ACP en deux mots\n3. Démo\n', '1. The problem: the agent works while you are away\n2. ACP in a nutshell\n3. Demo\n')),
  ],
  z1e7d102: [
    userChunk(L('Un script rsync pour sauvegarder le NAS chaque nuit.', 'An rsync script to back up the NAS every night.')),
    agentChunk(L('Voilà `backup.sh`, avec rotation sur 7 jours.\n', 'Here is `backup.sh`, with 7-day rotation.\n')),
  ],
}

const FILE = 'crates/git_ui/src/git_panel.rs'

const OLD = `ws.register_action(|ws, _: &ToggleFocus, w, cx| {
    ws.focus_panel::<GitPanel>(w, cx);
});
`

const NEW = `ws.register_action(|ws, _: &ToggleFocus, w, cx| {
    ws.toggle_panel_focus::<GitPanel>(w, cx);
});
`

const steps = (str, start, step = 45) =>
  stream(str).map((frag, i) => ({ at: start + i * step, update: agentChunk(frag) }))

const PLAN = (s) => plan([
  { content: L('Trouver le handler de git_panel::ToggleFocus', 'Find the git_panel::ToggleFocus handler'), priority: 'high', status: s[0] },
  { content: L('Aligner sur toggle_panel_focus', 'Switch to toggle_panel_focus'), priority: 'high', status: s[1] },
  { content: L('Lancer les tests de git_ui', 'Run the git_ui tests'), priority: 'medium', status: s[2] },
])

export const PERM_OPTIONS = [
  { optionId: 'allow-once', name: L('Autoriser une fois', 'Allow once'), kind: 'allow_once' },
  { optionId: 'allow-always', name: L('Toujours autoriser cargo test dans ce projet', 'Always allow cargo test in this project'), kind: 'allow_always' },
  { optionId: 'reject', name: L('Refuser', 'Reject'), kind: 'reject_once' },
]

/** Première moitié du tour : recherche, diff, puis permission pour `cargo test`. */
export function showcaseTurn() {
  const requestId = 'perm-vitrine'
  const tcSearch = 'tc-v-search', tcRead = 'tc-v-read', tcEdit = 'tc-v-edit', tcTest = 'tc-v-test'
  const title = L('Exécuter `cargo test -p git_ui`', 'Run `cargo test -p git_ui`')
  return {
    requestId,
    toolCallId: tcTest,
    steps: [
      { at: 80, update: usage(41_200) },
      { at: 150, update: thought(L('Les autres panneaux (project, outline) utilisent toggle_panel_focus. Le Git panel appelle sans doute focus_panel.', 'The other panels (project, outline) use toggle_panel_focus. The Git panel probably calls focus_panel.')) },
      { at: 500, update: PLAN(['in_progress', 'pending', 'pending']) },
      ...steps(L('Je cherche où l’action est enregistrée.\n\n', 'Looking for where the action is registered.\n\n'), 650),
      { at: 1100, update: toolCall({
        id: tcSearch, title: L('Rechercher `ToggleFocus` dans `crates/git_ui`', 'Search `ToggleFocus` in `crates/git_ui`'), kind: 'search', status: 'in_progress',
      }) },
      { at: 1600, update: toolUpdate(tcSearch, {
        status: 'completed', content: [content(`${FILE}:212\ncrates/git_ui/src/git_ui.rs:48`)],
      }) },
      { at: 1800, update: toolCall({
        id: tcRead, title: L(`Lire \`${FILE}\``, `Read \`${FILE}\``), kind: 'read', status: 'in_progress',
        locations: [{ path: FILE, line: 212 }],
      }) },
      { at: 2200, update: toolUpdate(tcRead, { status: 'completed', content: [content(L('40 lignes lues', 'Read 40 lines'))] }) },
      { at: 2300, update: PLAN(['completed', 'in_progress', 'pending']) },
      ...steps(L('Trouvé : le Git panel appelle `focus_panel`, qui ne fait que donner le focus. ' +
        'Les autres panneaux passent par `toggle_panel_focus`, qui referme le panneau s’il a déjà le focus.\n\n',
      'Found it: the Git panel calls `focus_panel`, which only gives it focus. ' +
        'The other panels use `toggle_panel_focus`, which closes the panel when it already has focus.\n\n'), 2400),
      { at: 4300, update: toolCall({
        id: tcEdit, title: L(`Modifier \`${FILE}\``, `Edit \`${FILE}\``), kind: 'edit', status: 'in_progress',
        locations: [{ path: FILE, line: 212 }],
      }) },
      { at: 4800, update: toolUpdate(tcEdit, { status: 'completed', content: [diff(FILE, OLD, NEW)] }) },
      { at: 5000, update: PLAN(['completed', 'completed', 'in_progress']) },
      { at: 5200, update: toolCall({ id: tcTest, title, kind: 'execute', status: 'pending' }) },
      { at: 5400, update: permission({ requestId, toolCall: { toolCallId: tcTest, title, kind: 'execute' }, options: PERM_OPTIONS }) },
    ],
  }
}

/** Seconde moitié, une fois `cargo test` autorisé. */
export function showcaseFollowUp(toolCallId, allowed) {
  if (!allowed) return steps(L('Compris, je te laisse lancer les tests.\n', 'Got it, I will let you run the tests.\n'), 200)
  const term = 'term-vitrine'
  return [
    { at: 150, update: toolUpdate(toolCallId, { status: 'in_progress', content: [terminal(term)] }) },
    { at: 400, update: termOut(term, '   Compiling git_ui v0.1.0\n') },
    { at: 1400, update: termOut(term, '    Finished `test` in 38.21s\n     Running src/git_ui.rs\n\n') },
    { at: 1800, update: termOut(term, 'test tests::toggle_closes_panel ... ok\ntest tests::entry_selection ... ok\ntest tests::stage_all ... ok\n') },
    { at: 2200, update: termOut(term, '\ntest result: ok. 47 passed; 0 failed\n', { exitStatus: { exitCode: 0 } }) },
    { at: 2300, update: toolUpdate(toolCallId, { status: 'completed' }) },
    { at: 2400, update: PLAN(['completed', 'completed', 'completed']) },
    ...steps(
      L('Corrigé, les 47 tests passent.\n\n**Description de PR proposée**\n\n',
        'Fixed, all 47 tests pass.\n\n**Suggested PR description**\n\n') +
      '> **git_ui: close the Git panel when toggling focus**\n>\n' +
      '> `git_panel::ToggleFocus` used `focus_panel`, so the shortcut could open the panel but never close it. ' +
      'It now uses `toggle_panel_focus`, like the other dock panels.\n>\n' +
      '> Release Notes:\n> - Fixed the Git panel toggle shortcut not closing the panel.\n\n' +
      L('Je crée la branche et j’ouvre la PR ?\n', 'Shall I create the branch and open the PR?\n'), 2600, 30),
    { at: 5200, update: usage(58_930, 1_000_000, 0.1124) },
    { at: 5250, update: sessionInfo(TITLE) },
  ]
}

// Icônes de poste figées pour les captures (pas de réglage dans l'app) :
// le rendu de la liste est refait à chaque update, on repasse derrière.
const MACHINE_ICONS = {
  'mock-desk': 'M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8 21h8M12 17v4',
  'mock-laptop': 'M6 4h12a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM2 20h20',
}

export function patchMachineIcons() {
  const apply = () => {
    for (const [id, d] of Object.entries(MACHINE_ICONS)) {
      const path = document.querySelector(`.machine__head[data-machine="${id}"] .group__icon path`)
      if (path && path.getAttribute('d') !== d) path.setAttribute('d', d)
    }
  }
  new MutationObserver(apply).observe(document.body, { childList: true, subtree: true })
  apply()
}
