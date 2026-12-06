// Exe standalone : le contrat de format entre le builder (ci-package-app.mjs)
// et le stub Rust (zra-tray/src/standalone.rs, mêmes tests en Rust). Outil de
// dev : français only.

import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { buildStandalone, standaloneFooter, standaloneName } from './ci-package-app.mjs'

/** zipStaging dépend d'un outil OS (zip Linux / Compress-Archive Windows) :
 *  l'assemblage ne se teste que si l'outil est présent (skip sinon). */
const zipToolOk = process.platform === 'win32'
  || spawnSync('zip', ['-v'], { stdio: 'ignore' }).status === 0

test('footer : taille u64 LE puis magie ZRASTB01 (8+8 octets)', () => {
  const footer = standaloneFooter(0x1122334455667788n)
  assert.equal(footer.length, 16)
  assert.equal(footer.readBigUInt64LE(0), 0x1122334455667788n)
  assert.equal(footer.subarray(8).toString('latin1'), 'ZRASTB01')
})

test('footer : la taille relue depuis un fichier assemblé vise le zip', () => {
  const exe = Buffer.from('MZ'.padEnd(64, '\0'))
  const zip = Buffer.from('PK emulate un zip'.padEnd(128, '\0'))
  const file = Buffer.concat([exe, zip, standaloneFooter(zip.length)])
  // Lecture côté Rust : magie sur les 8 derniers, taille sur les 8 précédents.
  const n = file.length
  assert.equal(file.subarray(n - 8).toString('latin1'), 'ZRASTB01')
  assert.equal(file.readBigUInt64LE(n - 16), BigInt(zip.length))
})

test('nom : exe sous Windows, binaire nu sous Linux', () => {
  assert.equal(standaloneName('0.7.0', 'x86_64-pc-windows-msvc'), 'zra-0.7.0-x86_64-pc-windows-msvc.exe')
  assert.equal(standaloneName('0.7.0', 'x86_64-unknown-linux-gnu'), 'zra-0.7.0-x86_64-unknown-linux-gnu')
})

test('assemblage : sous Linux le standalone remplace le staging de même nom (pas d’extension)', { skip: !zipToolOk }, () => {
  // Régression CI : rmSync sans recursive tombait sur le dossier staging.
  const outDir = mkdtempSync(join(tmpdir(), 'zra-standalone-'))
  try {
    const target = 'x86_64-unknown-linux-gnu' // pas d'extension → collision
    const staging = join(outDir, standaloneName('0.7.0', target))
    mkdirSync(join(staging, 'app'), { recursive: true })
    const bin = Buffer.alloc(64, 7) // binaire factice, lu avant suppression
    writeFileSync(join(staging, 'zra-tray'), bin)
    writeFileSync(join(staging, 'app', 'zra-daemon.js'), 'ok')

    const out = buildStandalone({ staging, target, version: '0.7.0', outDir })
    assert.equal(out, staging) // le dossier est devenu le fichier standalone
    assert.equal(existsSync(join(staging, 'app')), false) // staging consommé
    // Contrat compat : le zip de staging reste en sortie (asset pour l'updater 0.6.0)
    assert.equal(existsSync(join(outDir, 'zra-0.7.0-x86_64-unknown-linux-gnu.zip')), true)

    const file = readFileSync(out)
    assert.ok(file.subarray(0, 64).equals(bin)) // binaire en tête
    assert.equal(file.subarray(file.length - 8).toString('latin1'), 'ZRASTB01')
  } finally {
    rmSync(outDir, { recursive: true, force: true })
  }
})
