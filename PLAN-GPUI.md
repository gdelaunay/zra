# Plan de dev — client GPUI (branche `gpui-client`)

Phase 1 de `etapes-zra-extension.md` : réécrire `zra-client` en GPUI, compilé
en wasm (`gpui_platform_web`). Le protocole `/ws` ne change pas ; daemon, shim,
tray, relais et Web Push non plus. Le même code servira l'app Android (phase 4).

## Décisions prises

- **Code** : `zra-gpui/`, workspace Cargo, licence GPL-3 (`ui`, `theme`,
  `markdown` de Zed le sont). Le reste de ZRA reste MIT.
- **Crates Zed** : `ui`, `theme`, `rope`, `collections` en dépendance git sur
  `zed-industries/zed`, à un commit fixé, compatible avec le commit de `gpui`.
- **`markdown`** : copie adaptée (module `compat` pour le wasm), reprise du
  spike ; le rendu mermaid est retiré (un bloc mermaid s'affiche en code).
- **Remplacement direct** : pas de `/legacy`. Le daemon et le relais servent
  `zra-gpui/dist/`. `zra-client/` reste en référence jusqu'à la parité, puis
  est supprimé.
- **Cache** : wasm au nom hashé, `Cache-Control: immutable` ; `index.html`
  jamais en cache. Le service worker ne sert plus qu'au push (contexte HTTPS).
- **Distribution** : mêmes workflows CI et release sur la branche ; les tags
  `v1.0.0-dev.N` publient des pré-versions (canal dev du tray, 0.7.2).
- **Release** : `1.0.0-dev.1` à la parité fonctionnelle avec la PWA.
- **Mode mock** : le daemon bouchon Node (`tools/mock-server.mjs`) sert
  `zra-gpui/dist` ; le mock intégral dans le client est reporté (lot 7, ou
  jamais).
- **Découpage** : `zra_core` (protocole, connexion, état, réduction ACP,
  réglages, textes ; sans GPUI, testé en natif) et `zra_client` (plateforme
  navigateur, vues).
- **Pratiques** : `rust-gpui-pratiques.md` (racine du projet).

## Principe de reprise

- **De `zra-client`** : les fonctionnalités, l'interface, le layout, les
  comportements visibles.
- **De Zed** : la mécanique — liste virtualisée (`ListState`), suivi du bas
  (`FollowMode::Tail`), mise à jour incrémentale des entrées, rendu markdown,
  cartes d'outils, blocs repliables, composer.
- **Exception, le spécifique web/mobile** (Zed n'a pas d'équivalent) : on part
  de `zra-client` — transport, clavier virtuel, tactile, push, cache.

### Défilement du thread : ce qui ne doit pas se perdre

Zed : `ListState::new(0, Top, 2048 px)` + `set_follow_mode(FollowMode::Tail)`,
`scroll_to_end()` si `is_following_tail()` (`conversation_view.rs`,
`thread_view.rs`). Par-dessus, à garder de `zra-client` (`views/thread.js`
§ défilement, `vfeed.js`) :

- bouton « Dernier message » (flèche bas) quand le suivi est coupé ;
- suivi coupé **seulement sur un geste avéré** : molette vers le haut, doigt
  qui descend, flèche haut / Page haut / Début, pouce de scrollbar tiré vers le
  haut ; jamais sur un rétrécissement de mise en page (repli d'une réflexion) ;
- reprise du suivi en revenant près du bas (60 px) par un geste vers le bas ;
- envoi d'un message = retour en bas et suivi réactivé ;
- rotation / redimensionnement / clavier qui s'ouvre : en suivi, on reste en bas ;
- scrollbar révélée seulement sur geste, pas à chaque chunk ;
- carte de permission épinglée : elle rejoint la barre d'activité quand elle
  sort de la vue ; saut vers une carte centré ;
- ouverture d'un thread déjà en mémoire : directement en bas ;
- pas de focus auto du composer sur mobile (le clavier surgirait).

À vérifier en premier sur téléphone : ce que `FollowMode::Tail` fait déjà de
lui-même, ce qu'il faut ajouter.

## Références par écran

| Écran / brique | `zra-client` | Zed (`zed/crates/…`) |
|---|---|---|
| Fil du thread | `views/thread.js`, `vfeed.js` | `agent_ui/src/conversation_view.rs`, `conversation_view/thread_view.rs` |
| Entrées (message, réflexion, outil, diff, terminal, plan) | `views/entry.js`, `acp.js`, `diff.js`, `markdown.js` | `thread_view.rs`, `entry_view_state.rs`, `markdown` |
| Permissions, questions de l'agent | `views/thread.js`, `elicitation.js` | `thread_view.rs`, `conversation_view/elicitation.rs` |
| Composer, `/`, `@` | `editor.js`, `completion.js`, `mentions.js` | `message_editor.rs`, `completion_provider.rs`, `mention_set.rs` |
| Mode, modèle, options | `views/thread.js` (composer) | `mode_selector.rs`, `model_selector.rs`, `config_options.rs` |
| Liste des threads | `views/threads.js` | `sidebar`, `threads_archive_view.rs` |
| Nouveau thread / projet / session | `views/new-*.js` | `agent_panel.rs` |
| Réglages, modales | `settings-window.js`, `views/settings.js`, `views/machine-settings.js`, `ui.js` | `settings_ui`, `ui_prompt` ; `reference/zed-ui/` |
| Barres haut / bas | `views/thread.js`, `views/bottombar.js` | `title_bar`, `workspace` (status bar) |
| Transport, état | `link.js`, `store.js`, `settings.js` | — (spécifique ZRA, `docs/fr/protocol.md`) |
| Push, sons, appairage | `push.js`, `sound.js`, `views/pair.js` | — (spécifique ZRA) |

## Lots

Chaque lot est validé avant le suivant.

### Lot 0 — fondation

- `zra-gpui/` depuis le spike : workspace, dépendances git, profil release
  taille, toolchain 1.100.0, `markdown` sans mermaid.
- Script de build : cargo + `wasm-bindgen`, nom hashé, `index.html`, sortie
  dans `dist/`.
- Daemon et relais servent `dist/` ; en-têtes de cache.
- Packaging : `ci-package-app.mjs` + `SHIPPED` (`update.rs`).
- CI : `ci.yml` et `release.yml` sur la branche, job wasm + clippy
  `--deny warnings`.
- Boucle de dev : `npm run build:client -- --dev` (profil `wasm-dev`, sans
  LTO) + `npm run mock`.

### Lot 1 — transport et modèle

- Types du protocole (serde), `link` (WebSocket par poste, reconnexion à
  backoff), `store` (postes, threads, timelines), réduction ACP (port d'`acp.js`,
  sessionUpdate inconnu = bloc brut).
- Réglages persistés (localStorage), i18n fr/en (même mécanique que le tray :
  `tr!` + catalogue `en.json` + `i18n-test.mjs`).
- Tests natifs de `zra_core` (`cargo test -p zra_core`).

### Lot 2 — cadre et liste

- Thèmes de Zed (clair/sombre), polices IBM Plex Sans + Lilex (italique
  compris), échelle de texte.
- Routage par hash (`#/`, thread, `#/new/<poste>`) : retour Android, liens des
  notifications.
- Top bar, bottom bar, appairage, liste des threads (recherche, actions au
  survol / appui long, renommer, supprimer), icônes d'agents et de fichiers.

### Lot 3 — le thread

- Fil en `list` + suivi du bas (section défilement ci-dessus).
- Toutes les entrées, indicateur de tour, barre d'activité, plan, permissions,
  élicitations, notices ZRA, sortie terminal.

### Lot 4 — composer

- Saisie multiligne (base : l'input du spike), Entrée / Maj+Entrée,
  collage texte brut, hauteur jusqu'à 40 %.
- Commandes `/`, mentions `@` en puces, sélecteurs, jauge de tokens, envoi,
  Stop, file d'attente, brouillons.

### Lot 5 — le reste

- Nouveau thread, nouveau projet, nouvelle session ; fenêtre de réglages
  (globaux, poste, garde éveillé) ; modales ; push ; sons.

### Lot 6 — coloration syntaxique

- tree-sitter comme Zed : mesurer la taille des grammaires, trancher entre
  tout embarquer et charger à la demande.

### Lot 7 — parité et sortie

- Passe de parité écran par écran contre `zra-client`, tests sur téléphone
  (perf, clavier, tactile).
- Suppression de `zra-client/` : ses icônes (`icons/`, incluses par le tray
  à la compilation) et le daemon bouchon (`tools/mock-server.mjs`) déménagent
  avant ; `scripts/test.mjs`, `i18n-test.mjs`, `gen-*.mjs` mis à jour ; docs `client.md` fr/en réécrites, README, `THIRD_PARTY_NOTICES.md`,
  CHANGELOG.
- Tag `v1.0.0-dev.1`.

## Questions ouvertes

- Clavier virtuel qui couvre la page (`interactive-widget` sans effet
  constaté, peut-être le cache) : à reprendre au lot 3.
- Sélection et copie de texte dans les messages, ouverture des liens : ce que
  `gpui_platform_web` sait faire.
- Budget de taille du wasm (12 Mo / 4,2 Mo gzip au spike) avec tout le client
  et tree-sitter.
