#!/usr/bin/env node
// Build du client GPUI (wasm) vers zra-gpui/dist/, servi par le daemon et le
// relais (`staticDir`).
//
//   node scripts/build-client.mjs              build release complet
//   node scripts/build-client.mjs --dev        profil wasm-dev : sans LTO, bien plus court
//   node scripts/build-client.mjs --no-cargo   reprend le .wasm déjà compilé (avec --dev : celui du profil dev)
//
// Prérequis : la toolchain de zra-gpui/rust-toolchain.toml (cible
// wasm32-unknown-unknown) et `wasm-bindgen` à la version du crate
// `wasm-bindgen` de zra-gpui/Cargo.lock.
//
// Chaque fichier lourd prend un nom hashé (`nom.<16 hex>.ext`) : le daemon le
// sert `immutable`, le téléphone ne le retélécharge qu'au changement de
// contenu. `index.html` garde son nom et pointe vers les noms du moment.

import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const GPUI = join(ROOT, 'zra-gpui')
const DIST = join(GPUI, 'dist')
const CRATE = 'zra_client'
const TARGET = 'wasm32-unknown-unknown'

const run = (cmd, args) => execFileSync(cmd, args, { cwd: GPUI, stdio: 'inherit' })
const hash = (bytes) => createHash('sha256').update(bytes).digest('hex').slice(0, 16)

const PROFILE = process.argv.includes('--dev') ? 'wasm-dev' : 'release'

if (!process.argv.includes('--no-cargo')) {
  run('cargo', ['build', '--profile', PROFILE, '--target', TARGET, '-p', CRATE])
}

const bindgen = join(GPUI, 'target', 'bindgen')
rmSync(bindgen, { recursive: true, force: true })
run('wasm-bindgen', [
  '--target', 'web', '--no-typescript', '--out-dir', bindgen,
  join(GPUI, 'target', TARGET, PROFILE, `${CRATE}.wasm`),
])

const wasm = readFileSync(join(bindgen, `${CRATE}_bg.wasm`))
const glue = readFileSync(join(bindgen, `${CRATE}.js`))
const names = {
  WASM: `${CRATE}.${hash(wasm)}.wasm`,
  GLUE: `${CRATE}.${hash(glue)}.js`,
}
const fill = (template) => template.replace(/\{\{(\w+)\}\}/g, (_, key) => names[key])
const boot = fill(readFileSync(join(GPUI, 'web', 'boot.js'), 'utf8'))
names.BOOT = `boot.${hash(boot)}.js`

rmSync(DIST, { recursive: true, force: true })
mkdirSync(DIST, { recursive: true })
writeFileSync(join(DIST, names.WASM), wasm)
writeFileSync(join(DIST, names.GLUE), glue)
writeFileSync(join(DIST, names.BOOT), boot)
writeFileSync(join(DIST, 'index.html'), fill(readFileSync(join(GPUI, 'web', 'index.html'), 'utf8')))

console.log(`zra-gpui/dist : ${names.WASM} (${(wasm.length / 1048576).toFixed(1)} Mo), ${names.GLUE}, ${names.BOOT}`)
