import { test } from 'node:test'
import assert from 'node:assert/strict'
import { renderMarkdown, markdownBlocks, inline } from '../js/markdown.js'

test('titres, paragraphes et listes', () => {
  const html = renderMarkdown('# Titre\n\ntexte\n\n- a\n- b\n')
  assert.match(html, /<h1>Titre<\/h1>/)
  assert.match(html, /<p>texte<\/p>/)
  assert.match(html, /<ul><li>a<\/li><li>b<\/li><\/ul>/)
})

test('liste ordonnée', () => {
  assert.match(renderMarkdown('1. un\n2. deux\n'), /<ol><li>un<\/li><li>deux<\/li><\/ol>/)
})

test('bloc de code fermé', () => {
  const html = renderMarkdown('```js\nconst a = 1\n```')
  assert.match(html, /<pre><code class="language-js">/)
  assert.doesNotMatch(html, /data-streaming/)
})

test('bloc de code non refermé : rendu quand même (flux en cours)', () => {
  const html = renderMarkdown('```js\nconst a = 1\n')
  assert.match(html, /data-streaming="1"/)
  assert.match(html, /const/)
})

test('le HTML est échappé', () => {
  const html = renderMarkdown('<img src=x onerror=alert(1)>')
  assert.doesNotMatch(html, /<img/)
  assert.match(html, /&lt;img/)
})

test('code inline échappé, hors markdown', () => {
  const html = inline('voir `a < b && *gras*`')
  assert.match(html, /<code>a &lt; b &amp;&amp; \*gras\*<\/code>/)
})

test('liens : schéma sûr accepté, javascript: et file: refusés', () => {
  assert.match(inline('[zed](https://zed.dev)'), /<a href="https:\/\/zed.dev"/)
  for (const url of ['javascript:alert(1)', 'file:///C:/secret.txt']) {
    assert.doesNotMatch(inline(`[x](${url})`), /<a /, url)
  }
})

test('gras et italique', () => {
  assert.match(inline('**gras** et *ital*'), /<strong>gras<\/strong> et <em>ital<\/em>/)
})

test('citation et règle horizontale', () => {
  const html = renderMarkdown('> cité\n\n---\n')
  assert.match(html, /<blockquote>/)
  assert.match(html, /<hr>/)
})

test('tableau', () => {
  const html = renderMarkdown('| a | b |\n|---|---|\n| 1 | 2 |\n')
  assert.match(html, /<table>/)
  assert.match(html, /<th>a<\/th>/)
  assert.match(html, /<td>2<\/td>/)
})

test('pas de curseur de frappe (absent du panel agent de Zed)', () => {
  assert.ok(!renderMarkdown('hop').includes('cursor'))
})

test('rendu incrémental : un préfixe ne casse jamais', () => {
  const full = '# T\n\ntexte **gras** et `code`\n\n```js\nconst a = 1\n```\n- item\n'
  for (let i = 1; i <= full.length; i++) {
    assert.doesNotThrow(() => renderMarkdown(full.slice(0, i)), `préfixe de ${i} caractères`)
  }
})

test('bloc de code : les chaînes survivent à la coloration des nombres (test réel, Read de package.json)', () => {
  const html = renderMarkdown('```\n1\t{\n2\t  "name": "zra",\n3\t  "private": true,\n4\t  "n": 12\n```')
  assert.match(html, /&quot;name&quot;/)
  assert.match(html, /&quot;zra&quot;/)
  assert.doesNotMatch(html, /\u0001/)
  assert.match(html, /<span class="tok-num">12<\/span>/)
})

test('rendu par blocs : un élément par bloc de premier niveau, même HTML au total', () => {
  const src = '# Titre\n\nUn paragraphe.\n\n- a\n- b\n\n```js\nconst x = 1\n```\n\nFin'
  const blocks = markdownBlocks(src)
  assert.equal(blocks.length, 5)
  assert.equal(blocks.join(''), renderMarkdown(src))
  // En streaming, écrire la suite ne change que le dernier bloc.
  const next = markdownBlocks(src + ' du message')
  assert.deepEqual(next.slice(0, 4), blocks.slice(0, 4))
  assert.notEqual(next[4], blocks[4])
})

// ---- chemins d'attaque de l'audit (A1) ------------------------------------

test('sécurité : lien + autolien imbriqués ne produisent pas d attribut événementiel', () => {
  // Charge de l'audit : l'autolien se déclenchait dans le href déjà écrit et
  // y injectait un guillemet, faisant du reste de l'URL des attributs.
  const url = 'https://a/(https://b/onmouseover=location=/javascript:alert%281%29/.source//'
  const html = inline(`[x](${url})`)
  assert.equal(html, `<a href="${url}" target="_blank" rel="noreferrer">x</a>`)
  const img = inline(`![x](${url})`)
  assert.equal(img, `<img class="md-img" src="${url}" alt="x" loading="lazy" decoding="async">`)
})

test('sécurité : un href produit n est jamais réanalysé (pas de lien imbriqué)', () => {
  const html = inline('[https://a](https://b)')
  assert.equal((html.match(/<a /g) ?? []).length, 1)
  assert.match(html, />https:\/\/a<\/a>/)
})

test('sécurité : les URL javascript: et file: restent refusées, échappées ou non', () => {
  for (const url of ['javascript:alert(1)', 'file:///etc/passwd', 'JaVaScRiPt:alert(1)', 'java\tscript:alert(1)']) {
    assert.doesNotMatch(inline(`[x](${url})`), /<a /, url)
  }
  assert.doesNotMatch(inline('[x](https://a/"onmouseover="alert(1))'), /onmouseover="alert/)
})

test('performance : des milliers de liens non refermés ne gèlent pas le rendu', () => {
  for (const hostile of ['[a]('.repeat(20_000), '`'.repeat(50_000), '[a](https://a/'.repeat(20_000)]) {
    const t0 = Date.now()
    inline(hostile)
    assert.ok(Date.now() - t0 < 1000, `rendu en ${Date.now() - t0} ms`)
  }
  const t0 = Date.now()
  renderMarkdown('```\n' + '"'.repeat(50_000) + '\n```')
  assert.ok(Date.now() - t0 < 1000, 'bloc de code hostile')
})

test('bloc démesuré : tronqué, pas de gel', () => {
  const html = renderMarkdown('x'.repeat(200_000))
  assert.match(html, /bloc tronqué/)
  assert.ok(html.length < 120_000)
})

test('URL avec esperluette : échappée une seule fois dans le href', () => {
  assert.match(inline('[x](https://a/?a=1&b=2)'), /href="https:\/\/a\/\?a=1&amp;b=2"/)
})

test('emphase dans le texte d un lien', () => {
  assert.match(inline('[**gras**](https://a)'), /<a href="https:\/\/a"[^>]*><strong>gras<\/strong><\/a>/)
})

// ---- images ---------------------------------------------------------------

const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAEgAAABICAYAAABV7bNHAAABDUlEQVR42u3asQ3CMBAFUBagpKSlYBRmYQVWYFa6lKFDFIl0YIzPzvvSNVGsxK9w7Ni7nYiMnuP5Ni8VGUCAvu7w+/XLdVqsSNsuQQEBKkOJdHjtnpK2qbEAAaqD0qpSYAECBAgQoGRAa7PYzEB/xQIEqP5Ysz+cmlSzsQkQoPpAkQ7cH/OratwfwQIEaDCgtU5GOl/SFhCgjoAiWK0+7RGgZksNQIByf+ZL2m5iHgRoS0AlWJHa3Goe0OhAmX+nptj5AASoPlAvuxqAAE25D1ytbcL1uHFYfR4ECJDjL84HAeoEqGRaUFLpzgQBApRjDPrVS7d6LiBAgAABGgno0wXtSM8FBEhEREREpCBPLGr6M/qpxJ8AAAAASUVORK5CYII='

test('image : URL externe rendue en <img>, texte de remplacement échappé', () => {
  const html = inline('![un \"schéma\" <x>](https://a/b.png?w=1&h=2)')
  assert.equal(html, '<img class="md-img" src="https://a/b.png?w=1&amp;h=2" alt="un &quot;schéma&quot; &lt;x&gt;" loading="lazy" decoding="async">')
})

test('image : data URI base64 rendue, bien au-delà de la borne d un lien', () => {
  const url = `data:image/png;base64,${PNG.repeat(12)}`
  assert.ok(url.length > 4096, 'charge de test plus longue que MAX_LINK_URL')
  const html = inline(`![sat](${url})`)
  assert.equal(html, `<img class="md-img" src="${url}" alt="sat" loading="lazy" decoding="async">`)
})

test('image : rendu dans un paragraphe et une liste', () => {
  assert.match(renderMarkdown('![a](https://a/b.png)'), /^<p><img class="md-img"/)
  assert.match(renderMarkdown('![a](https://a/b.png)'), /<\/p>$/)
  assert.match(renderMarkdown('- ![a](https://a/b.png)'), /<li><img class="md-img"/)
})

test('image : schéma non http(s) refusé, markdown laissé en texte', () => {
  for (const url of ['javascript:alert(1)', 'file:///etc/passwd', 'data:text/html;base64,PHNjcmlwdD4=',
    'data:image/png,QUJD', 'data:image/png;charset=utf-8;base64,QUJD']) {
    const html = inline(`![x](${url})`)
    assert.equal(html, `![x](${url})`, url)
    assert.doesNotMatch(html, /<img/, url)
  }
})

test('image : data URI trop lourde (plus de 2 Mio) refusée, source coupée', () => {
  const big = 'data:image/png;base64,' + 'A'.repeat(2 * 1024 * 1024 + 4)
  const t0 = Date.now()
  const html = inline(`![x](${big})`)
  assert.doesNotMatch(html, /<img/)
  assert.match(html, /^!\[x\]\(data:image\/png;base64,AAAA/)
  assert.ok(html.length < 400, `rendu de ${html.length} caractères`)
  assert.ok(Date.now() - t0 < 1000)
})

test('image : data URI en cours de flux (parenthèse non refermée) ne déverse pas le base64', () => {
  const full = `![x](data:image/png;base64,${PNG})`
  // Chaque préfixe du flux : jamais plus que le type et « … ».
  for (let i = 1; i < full.length; i++) {
    const html = inline(full.slice(0, i))
    assert.ok(html.length < 80, `préfixe de ${i} caractères → ${html.length} caractères rendus`)
    assert.ok(!/[A-Za-z0-9+/]{20}/.test(html), `base64 affiché au préfixe de ${i}`)
  }
  assert.equal(inline(full.slice(0, 40)), '![x](data:image/png;base64,…)')
  assert.match(inline(full), /^<img class="md-img" src="data:image\/png;base64,/)
})

test('image : data URI non canonique en cours de flux ne déverse pas non plus', () => {
  assert.equal(inline('![x](data:image/png,' + 'A'.repeat(5000)), '![x](data:image/png,…)')
  assert.equal(inline('![x](data:image/png;charset=utf-8;base64,' + 'A'.repeat(5000)), '![x](data:image/png;…)')
})

test('image : URL externe en cours de flux, littéral fermé et coupé', () => {
  assert.equal(inline('![x](https://a'), '![x](https://a)')
  const html = inline('![x](https://' + 'a'.repeat(200))
  assert.ok(html.startsWith('![x](https://a'), html)
  assert.ok(html.endsWith('…)'), html)
  assert.ok(html.length < 140, html)
})

test('image : imbriquée dans le texte d un lien, le jeton est substitué (pas de marqueur résiduel)', () => {
  assert.equal(inline('[![x](https://i.png)](https://a)'),
    '<a href="https://a" target="_blank" rel="noreferrer"><img class="md-img" src="https://i.png" alt="x" loading="lazy" decoding="async"></a>')
  // Le défaut préexistait pour le code dans un lien : jeton substitué aussi.
  assert.equal(inline('[`c`](https://a)'),
    '<a href="https://a" target="_blank" rel="noreferrer"><code>c</code></a>')
})

test('image : budget cumulé des data URI (8 Mio) — au-delà, la source reste du texte', () => {
  const one = `data:image/png;base64,${'A'.repeat(1024 * 1024)}`
  const msg = Array.from({ length: 9 }, (_, k) => `![${k}](${one})`).join(' ')
  const html = inline(msg)
  // 7 × 1 Mio et des poussières : la 8e dépasserait le budget de 8 Mio.
  assert.equal((html.match(/<img /g) ?? []).length, 7)
  assert.match(html, /!\[7\]\(data:image\/png;base64,A+…\)/)
  assert.match(html, /!\[8\]\(data:image\/png;base64,A+…\)/)
})

test('image : dans le code inline, elle reste du code', () => {
  assert.equal(inline('`![x](https://a/b.png)`'), '<code>![x](https://a/b.png)</code>')
})

test('performance : des milliers d images non refermées ne gèlent pas le rendu', () => {
  for (const hostile of ['![a](data:'.repeat(20_000), '![a]('.repeat(20_000), '!['.repeat(50_000)]) {
    const t0 = Date.now()
    inline(hostile)
    assert.ok(Date.now() - t0 < 1000, `rendu en ${Date.now() - t0} ms`)
  }
})
