// Extraction ponctuelle : récupère le zip de staging embarqué dans l'exe
// standalone publié (footer ZRASTB01), pour le rattacher en asset de compat
// aux updaters 0.6.0 (qui cherchent zra-<version>-<cible>.zip).
// Usage : node scripts/extract-standalone-zip.mjs <exe> [out.zip]

import { readFileSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'

const MAGIC = Buffer.from('ZRASTB01')
const [exe, out] = process.argv.slice(2)
if (!exe) {
  console.error('Usage : node scripts/extract-standalone-zip.mjs <exe> [out.zip]')
  process.exit(1)
}

const src = resolve(exe)
const bytes = readFileSync(src)
if (bytes.length < 16 || !bytes.subarray(bytes.length - 8).equals(MAGIC)) {
  console.error('Pas de footer standalone.')
  process.exit(1)
}
const zipLen = Number(bytes.readBigUInt64LE(bytes.length - 16))
const zip = bytes.subarray(bytes.length - 16 - zipLen, bytes.length - 16)
if (zip.subarray(0, 2).toString('latin1') !== 'PK') {
  console.error('Le payload embarqué ne commence pas par PK (zip).')
  process.exit(1)
}
const dest = resolve(out || join(dirname(src), basename(src).replace(/\.exe$/, '') + '.zip'))
writeFileSync(dest, zip)
console.log(`✓ ${dest} (${zip.length} octets, zip de staging extrait)`)
