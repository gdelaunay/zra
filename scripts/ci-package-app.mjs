// CI (release.yml) : assemble l'exe standalone grand public par plateforme
// (le seul asset de release — l'archive « app » y est embarquée).
//
//   node scripts/ci-package-app.mjs --target x86_64-pc-windows-msvc
//
// Layout (reference/conception-zra-tray.md, Distribution) :
//
//   zra-<version>-<target>/
//    ├── zra-tray[.exe]   ← point d'entrée (superviseur + onboarding)
//    └── app/             ← daemon + client (zra-gpui/dist) + shim + relay + i18n + package.json,
//                           même version que le tray (gate tag == Cargo.toml)
//
// `app/` est la racine vue du daemon (config.js : ROOT = parent de
// zra-daemon/) : le code y vit, le `.zra` jetable y est régénéré au runtime.
// La config utilisateur (réglages + données précieuses) est créée à l'onboarding
// dans le dossier config (installé : XDG/APPDATA) ou la racine (dépôt) — voir
// config.js/config.rs. `.zra` est exclu de l'archive (PRUNE).
// Zéro dépendance runtime : les dossiers Node sont 100 % stdlib, pas
// de node_modules. Les scripts d'orchestration (setup/service) arrivent
// avec l'onboarding grand public (étape 5.2).
//
// Le zip (intermédiaire) est produit par l'outil de l'OS (Compress-Archive /
// zip) — pas de dépendance JS — puis collé derrière le binaire avec le
// footer standalone. Outil de dev : français only.

import { spawnSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')

/** Dossiers runtime embarqués dans app/ (même version, zéro dépendance).
 *  Toute entrée ajoutée à app/ se reporte dans SHIPPED (zra-tray/src/update.rs). */
export const APP_DIRS = ['zra-daemon', 'zra-shim', 'zra-relay']

/** Client GPUI buildé (`npm run build:client`), au même chemin relatif que
 *  dans le dépôt : `staticDir` vaut `zra-gpui/dist` des deux côtés. */
export const CLIENT_DIST = join('zra-gpui', 'dist')

/** Dev-only, exclu de l'archive utilisateur (tests, fixtures, outils). */
const PRUNE = new Set(['test', 'tools', 'node_modules', '.zra'])

/** Scripts d'orchestration embarqués dans app/scripts/ (setup/service + libs,
 *  repli PowerShell Windows). Le tray les spawn en non interactif (étape 5.2). */
export const SCRIPT_FILES = ['setup.mjs', 'service.mjs', 'daemon-task.ps1']
export const SCRIPT_DIRS = ['lib']

/** Version du tray — source unique (le gate CI exige tag == cette version). */
export function trayVersion(root = ROOT) {
  const cargo = readFileSync(join(root, 'zra-tray', 'Cargo.toml'), 'utf8')
  const m = /^version = "([^"]+)"/m.exec(cargo)
  if (!m) throw new Error('Version introuvable dans zra-tray/Cargo.toml.')
  return m[1]
}

/** Nom de l'archive (intermédiaire de build) pour la plateforme. */
export function archiveName(version, target) {
  return `zra-${version}-${target}.zip`
}

/** Magie du footer standalone (contrat avec zra-tray/src/standalone.rs). */
const STANDALONE_MAGIC = Buffer.from('ZRASTB01')

/** Footer : [taille du zip u64 LE][magie], en fin de fichier. */
export function standaloneFooter(zipLen) {
  const footer = Buffer.alloc(16)
  footer.writeBigUInt64LE(BigInt(zipLen), 0)
  STANDALONE_MAGIC.copy(footer, 8)
  return footer
}

/** Nom de l'exe standalone — l'asset de release, un seul fichier par plateforme. */
export function standaloneName(version, target) {
  return `zra-${version}-${target}${target.includes('windows') ? '.exe' : ''}`
}

/**
 * Exe standalone : binaire + zip (staging) + footer [taille u64 LE][magie].
 * Sous Linux le standalone porte le nom du staging (sans extension) : le
 * staging est lu puis remplacé par l'assemblé. Lancé tel quel, le stub lit
 * son footer et **installe** : extraction directe à l'emplacement fixe,
 * puis lancement de la copie installée — ou relance de l'instance déjà
 * installée (standalone.rs). Le zip de staging reste en sortie : asset de
 * compat pour les updaters 0.6.0 (ils téléchargent encore ce format).
 */
export function buildStandalone({ staging, target, version = trayVersion(), outDir = join(ROOT, 'dist') } = {}) {
  if (!staging || !target) throw new Error('--target requis (ex. x86_64-pc-windows-msvc).')
  const exe = target.includes('windows') ? '.exe' : ''
  const binary = join(staging, `zra-tray${exe}`)
  if (!existsSync(binary)) throw new Error(`Binaire absent : ${binary}`)
  const zipPath = join(outDir, archiveName(version, target))
  zipStaging(staging, zipPath)
  // Sous Linux, standaloneName == nom du staging (pas d'extension) : tout est
  // lu avant la suppression — le staging est consommé par l'assemblage.
  const bin = readFileSync(binary)
  const zip = readFileSync(zipPath)
  // Le zip reste en sortie : asset de compat rattaché à la release — les
  // updaters 0.6.0 téléchargent encore ce format (à retirer quand plus
  // aucune 0.6.0 ne vit).
  const out = join(outDir, standaloneName(version, target))
  rmSync(out, { recursive: true, force: true })
  writeFileSync(out, Buffer.concat([bin, zip, standaloneFooter(zip.length)]))
  return out
}

/**
 * Assemble le dossier `zra-<version>-<target>/` (binaire + app/) dans outDir.
 * Renvoie son chemin. Le binaire doit être buildé (cargo build --release
 * --target …) en amont.
 */
export function stageApp({ root = ROOT, target, version = trayVersion(root), outDir = join(root, 'dist') } = {}) {
  if (!target) throw new Error('--target requis (ex. x86_64-pc-windows-msvc).')
  const exe = target.includes('windows') ? '.exe' : ''
  const binary = join(root, 'zra-tray', 'target', target, 'release', `zra-tray${exe}`)
  if (!existsSync(binary)) throw new Error(`Binaire absent : ${binary} (cargo build --release --target ${target}).`)
  const client = join(root, CLIENT_DIST)
  if (!existsSync(join(client, 'index.html'))) throw new Error(`Client absent : ${client} (npm run build:client).`)

  const staging = join(outDir, `zra-${version}-${target}`)
  rmSync(staging, { recursive: true, force: true })
  mkdirSync(join(staging, 'app'), { recursive: true })

  // Point d'entrée à la racine, app/ à côté (discover() vise app/zra-daemon).
  cpSync(binary, join(staging, `zra-tray${exe}`))
  for (const dir of APP_DIRS) {
    cpSync(join(root, dir), join(staging, 'app', dir), {
      recursive: true,
      filter: (src) => !PRUNE.has(basename(src)),
    })
  }
  cpSync(client, join(staging, 'app', CLIENT_DIST), { recursive: true })
  // Catalogue i18n : zra-daemon/i18n.js le lit à ROOT/i18n/en.json (app/i18n/).
  cpSync(join(root, 'i18n'), join(staging, 'app', 'i18n'), { recursive: true })
  // Le daemon lit ROOT/package.json pour sa version ; les exemples de config
  // servent de référence à l'utilisateur (la config réelle est créée à l'onboarding).
  cpSync(join(root, 'package.json'), join(staging, 'app', 'package.json'))
  for (const f of ['zra.config.example.json', 'zra.config.example.en.json']) {
    if (existsSync(join(root, f))) cpSync(join(root, f), join(staging, 'app', f))
  }
  // Orchestration : setup/service + libs (imports ../zra-daemon/* depuis app/scripts/).
  mkdirSync(join(staging, 'app', 'scripts'), { recursive: true })
  for (const f of SCRIPT_FILES) cpSync(join(root, 'scripts', f), join(staging, 'app', 'scripts', f))
  for (const d of SCRIPT_DIRS) cpSync(join(root, 'scripts', d), join(staging, 'app', 'scripts', d), { recursive: true })
  return staging
}

/** Zip le dossier staging (le zip contient le dossier nommé à sa racine). */
export function zipStaging(staging, zipPath) {
  rmSync(zipPath, { force: true })
  if (process.platform === 'win32') {
    const q = (s) => `'${s.replace(/'/g, "''")}'`
    const r = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
      `Compress-Archive -LiteralPath ${q(staging)} -DestinationPath ${q(zipPath)} -Force`], { encoding: 'utf8' })
    if (r.status !== 0) throw new Error(`Compress-Archive : ${r.stderr || r.stdout}`)
  } else {
    const r = spawnSync('zip', ['-r', '-q', zipPath, basename(staging)], { cwd: dirname(staging), encoding: 'utf8' })
    if (r.status !== 0) throw new Error(`zip : ${r.stderr || r.stdout} (zip installé ?)`)
  }
  return zipPath
}

function main() {
  const target = process.argv[process.argv.indexOf('--target') + 1]
  const outIdx = process.argv.indexOf('--out')
  const outDir = outIdx > -1 ? resolve(process.argv[outIdx + 1]) : join(ROOT, 'dist')
  const version = trayVersion()
  const staging = stageApp({ target, version, outDir })
  const standalone = buildStandalone({ staging, target, version, outDir })
  console.log(`✓ ${standaloneName(version, target)} (${basename(staging)}/ + app/ embarquée, un seul fichier)`)
  console.log(standalone)
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main()
}