// Exe standalone : le contrat de format entre le builder (ci-package-app.mjs)
// et le stub Rust (zra-tray/src/standalone.rs, mêmes tests en Rust). Outil de
// dev : français only.

import { test } from 'node:test'
import assert from 'node:assert/strict'

import { standaloneFooter, standaloneName } from './ci-package-app.mjs'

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
