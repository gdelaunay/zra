// Génère le jeu d'icônes de la PWA depuis le mark « Z deux triangles »
// (deux triangles ouverts, trait arrondi 76, pattes courtes). Source unique :
// un SVG (mark bicolore neutre gruvbox + accent), décliné en PNG pour les
// usages qui n'acceptent pas le SVG (Safari, iOS, badge Android).
// Lancer depuis la racine du repo : node scripts/gen-icons.mjs
// Dépendance : sharp (résolu depuis le harness pi, aucune dep runtime du projet).
import { createRequire } from 'node:module'
import { writeFile, mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { homedir } from 'node:os'

const require = createRequire(import.meta.url)
const sharp = require(join(homedir(), '.pi/agent/npm/node_modules/sharp'))

const OUT = 'zra-client/icons'
const NEUTRE = '#ebdbb2' // gruvbox dark fg
const ACCENT_DARK = '#b8bb26' // gruvbox dark green (mode sombre)
const ACCENT_LIGHT = '#98971a' // gruvbox neutral green (mode clair, plus lisible)
const FOND = '#282828' // gruvbox dark bg

// Géométrie du mark (viewBox 512) : deux triangles ouverts tracés au trait
// arrondi, cadre 80..432, pattes 95. Le mark est centré sur (256, 256).
const Z_TOP = 'M80 175 V80 H432 L296 216'
const Z_BOT = 'M432 337 V432 H80 L216 296'
const TRAIT = 76

// Boîte englobante trait compris : carré de côté 428 (42..470), demi-côté 214.
// RMAX = point peint le plus éloigné du centre (arrondi des coins haut-droit /
// bas-gauche du cadre) : distance centre→coin + demi-trait. Sert à dimensionner
// les variantes.
const CX = 256, CY = 256, RMAX = 176 * Math.SQRT2 + TRAIT / 2 // 286.9
// BIG : marges ~42 px/côté (~8 %) — favicon, header, badge, tray ; le mark a
// déjà cette marge à l'échelle 1. SAFE : cercle sûr « web » (Ø 80 %, rayon 205)
// pour les icônes sans masque lanceur (iOS, fallback any).
const BIG = (256 - 42) / 214 // 1.0
const SAFE = 205 / RMAX // 0.7145
// MASKABLE : Android convertit l'icône maskable en adaptive icon — canvas
// 108 dp, cercle garanti Ø 66 dp (~61 %), plus strict que le cercle web Ø 80 %.
// C'est lui qui gouverne : sinon les pointes du Z sont rognées par le masque
// du lanceur (constaté sur l'icône Android). Docs Android « Adaptive icons »,
// web.dev « maskable icon », progressivewebapps.com (guide icônes).
const MASKABLE = (512 * 33 / 108) / RMAX // 0.5453

function markInner(topAttr, accAttr) {
  return `
  <g fill="none" stroke-width="${TRAIT}" stroke-linecap="round" stroke-linejoin="round">
    <path ${topAttr} d="${Z_TOP}"/>
    <path ${accAttr} d="${Z_BOT}"/>
  </g>`
}

// Recentre le mark sur (256,256) et le met à l'échelle voulue.
function place(inner, scale) {
  return `<g transform="translate(256 256) scale(${scale.toFixed(4)}) translate(${-CX} ${-CY})">${inner}</g>`
}

function doc(inner, bg = null, rx = 0) {
  const rect = bg ? `<rect width="512" height="512" rx="${rx}" fill="${bg}"/>` : ''
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">${rect}${inner}</svg>`
}

// Mark couleur (accent sombre) pour les PNG sur fond sombre.
const markColor = markInner(`stroke="${NEUTRE}"`, `stroke="${ACCENT_DARK}"`)
// Variante claire du mark (neutre sombre + accent foncé), pour fonds clairs.
const markLight = markInner(`stroke="${FOND}"`, `stroke="${ACCENT_LIGHT}"`)
const markWhite = markInner('stroke="#fff"', 'stroke="#fff"')
// Favicon : classes .n (neutre) / .a (accent) pilotées par prefers-color-scheme.
const markFav = markInner('class="n"', 'class="a"')
const FAVICON = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512"><style>.n{stroke:${NEUTRE}}.a{stroke:${ACCENT_DARK}}@media (prefers-color-scheme:light){.n{stroke:${FOND}}.a{stroke:${ACCENT_LIGHT}}}</style>${place(markFav, BIG)}</svg>`

async function png(svgStr, size, file) {
  await sharp(Buffer.from(svgStr)).resize(size, size).png().toFile(join(OUT, file))
  console.log(`  ${file} (${size}²)`)
}

// ICO Windows (entrées PNG, aucun outil tiers) : header ICONDIR + une entrée
// 16 o par taille + les PNG concaténés. Larg./haut. à 256 → octet 0.
async function ico(sizes, file) {
  const svg = Buffer.from(doc(place(markColor, BIG), FOND))
  const pngs = []
  for (const s of sizes) pngs.push(await sharp(svg).resize(s, s).png().toBuffer())
  const out = Buffer.alloc(6 + 16 * sizes.length + pngs.reduce((n, p) => n + p.length, 0))
  out.writeUInt16LE(1, 2) // type : icône
  out.writeUInt16LE(sizes.length, 4)
  let offset = 6 + 16 * sizes.length
  sizes.forEach((s, i) => {
    const e = 6 + 16 * i
    out.writeUInt8(s === 256 ? 0 : s, e)
    out.writeUInt8(s === 256 ? 0 : s, e + 1)
    out.writeUInt16LE(1, e + 4) // plans
    out.writeUInt16LE(32, e + 6) // profondeur
    out.writeUInt32LE(pngs[i].length, e + 8)
    out.writeUInt32LE(offset, e + 12)
    pngs[i].copy(out, offset)
    offset += pngs[i].length
  })
  await writeFile(file, out)
  console.log(`  ${file} (ICO ${sizes.join('/')}²) ${Math.round(out.length / 1024)} Kio`)
}

await mkdir(OUT, { recursive: true })
console.log('Génération des icônes ZRA →', OUT)

// Favicon SVG adaptatif clair/sombre (neutre + accent), mark au max.
await writeFile(join(OUT, 'icon.svg'), FAVICON)
console.log('  icon.svg (favicon adaptatif)')

// Badge de notification (barre de statut mobile) : silhouette monochrome
// blanche sur transparent.
await writeFile(join(OUT, 'badge.svg'), doc(place(markWhite, BIG)))
await png(doc(place(markWhite, BIG)), 96, 'badge.png')

// Tray système : mark couleur sur transparent, embarqué dans zra-tray (pas
// servi par la PWA). Variante sombre : Linux (fixe) + Windows barre sombre ;
// variante claire : Windows barre claire (swap selon le thème système).
await png(doc(place(markColor, BIG)), 64, 'tray.png')
await png(doc(place(markLight, BIG)), 64, 'tray-light.png')

// Icône « any » PNG (fallback lanceur) : fond sombre arrondi, mark en zone
// sûre (visible sur fond clair, pas de pointes rognées par un masque).
await png(doc(place(markColor, SAFE), FOND, 96), 192, 'icon-192.png')
await png(doc(place(markColor, BIG), FOND), 32, 'favicon-32.png')

// Écran d'accueil iOS : fond plein, mark au cercle sûr web (iOS ne masque pas
// au-delà des coins arrondis, on garde le mark grand).
await png(doc(place(markColor, SAFE), FOND), 180, 'apple-touch-icon.png')
// Maskable Android : fond plein, mark au cercle Ø 66 dp — visible en entier
// quel que soit le masque du lanceur (cercle, squircle, etc.).
await png(doc(place(markColor, MASKABLE), FOND), 512, 'icon-maskable.png')

// Icône de fichier de l'exe Windows (Explorateur, raccourci Menu Démarrer) :
// ressource Win32 embarquée à la compilation par zra-tray/build.rs (winresource).
await ico([16, 32, 48, 256], join('zra-tray', 'zra-tray.ico'))

console.log('Terminé.')
