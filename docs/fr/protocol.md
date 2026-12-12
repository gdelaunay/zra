# ZRA — contrat technique client ↔ daemon

Ce document est **suffisant pour écrire `zra-daemon` sans lire le code du client**.
Il décrit le seul point de contact entre les deux : un WebSocket JSON sur `:7777`.

- `docs/fr/architecture.md` dit *pourquoi* et *comment* côté poste (shim, index SQLite, injection).
- Ce document dit *quoi exactement* passe sur le fil, et ce que le front fait de
  chaque message.
- Implémentation de référence exécutable : `zra-client/tools/mock-server.mjs` +
  `zra-client/js/mock/mock-link.js`. Ce qu'ils font est, par construction, ce que
  la PWA attend — les tests de `zra-client/test/mock-daemon.test.mjs` verrouillent
  ce comportement.
- Client GPUI : `zra-gpui/crates/zra_core` (`protocol.rs`, `link.rs`, `store.rs`),
  testé par `cargo test -p zra_core`.
- Implémentation réelle : `zra-daemon/`, avec `zra-daemon/test/protocol.test.mjs`
  comme suite de conformité (§8).

Statut : **v1**. Tout changement ici doit être répercuté dans le bouchon.

---

## 1. Transport

| | |
|---|---|
| API | un seul WebSocket : `ws://<hôte>:7777/ws`, ou `wss://` si le daemon a un certificat |
| Statiques | le daemon sert `zra-gpui/dist` tel quel sur `GET http://<hôte>:7777/` (`serveStatic: false` pour le servir ailleurs) |
| Écoute | `127.0.0.1` + réseau local + tunnel éventuel, **jamais** `0.0.0.0` |
| Origine | allowlist stricte sur le handshake ; une requête sans `Origin` est acceptée |
| Auth | appairage hors loopback : `hello.token`, sinon `auth_required` puis `pair` (§3) |
| Encodage | JSON UTF-8, une trame WebSocket texte = un message |

**Client et daemon sont décorrélés.** Le navigateur télécharge les statiques d'un
hébergeur quelconque, puis ouvre le WebSocket **directement** vers chaque poste à
travers le tunnel : rien ne transite par l'hébergeur. Conséquences pour le
daemon :

- il ne peut pas supposer que l'origine de la page est la sienne ;
- il doit déclarer les origines légitimes (`allowedOrigins`), sinon le
  navigateur — qui n'applique pas la same-origin policy aux WebSockets — laisse
  n'importe quelle page du tunnel piloter le poste ;
- si le client est servi en HTTPS, le daemon **doit** offrir `wss://` : une page
  `https://` a interdiction d'ouvrir un `ws://` (contenu mixte).

**Types MIME** à servir correctement quand les statiques sont activées, sinon les
modules ne chargent pas : `.js → text/javascript`, `.css → text/css`,
`.webmanifest → application/manifest+json`, `.svg → image/svg+xml`,
`.wasm → application/wasm`, `.ttf → font/ttf`.

### Cycle de vie de la connexion

1. La PWA ouvre le WS et envoie `hello` immédiatement.
2. Le daemon répond `machine`, puis `threads`, puis un `thread_state` par thread
   connu, puis `keep_awake` (état du garde éveillé). Ce trio est le **bootstrap** ;
   la PWA n'affiche rien tant qu'il n'est pas arrivé. `keep_awake` est absent
   d'un poste ancien : la PWA le dit dans les réglages du poste.
3. À toute coupure, la PWA reconnecte avec backoff (1 s → 30 s, puis plateau
   60 s, jitter), et un handshake WS qui traîne est abandonné au bout de 15 s. À la
   reconnexion elle renvoie `hello`, puis `list_threads`, puis un `subscribe`
   et un `load_history` pour chaque thread qu'elle avait ouvert : ce qui est
   passé pendant la coupure n'est pas rejoué autrement. Le retour réseau
   (`online`) attend 1 s avant de retenter — la pile réseau vient de changer.
   Les réveils automatiques (refocus, réseau) préservent le backoff ; seul le
   bouton « réessayer » le remet à zéro. Après trois échecs consécutifs, un GET
   sur l'adresse du poste diagnostique la cause (réseau coupé, proxy sans poste,
   refus 403) et le message s'affiche à la place de « Connexion impossible. ».
4. Toutes les 15 s, et au retour au premier plan, la PWA envoie `ping`. Sans
   aucune trame en retour (6 s, 3 s au premier plan), elle tient la connexion
   pour morte et reconnecte : sur mobile, une socket peut rester ouverte sans
   que plus rien ne passe. Les envois attendent la réponse à ce `ping`.
5. Le daemon **coupe un client qui ne lit pas** : si le tampon d'écriture de la
   socket dépasse sa ligne d'eau (4 Mo) et que le client ne le draine pas, la
   connexion est détruite plutôt que de gonfler la mémoire du daemon. Côté PWA,
   c'est une coupure ordinaire : reconnexion + `subscribe`, point 3.
6. Le daemon **sonde la vie de chaque connexion** : un PING de la RFC 6455 toutes
   les 20 s, et une connexion coupée après 75 s sans aucun signe du pair. Tout
   client WebSocket répond au PING de lui-même, au niveau protocole — la PWA n'a
   rien à faire, et le `ping` applicatif du point 4 reste son propre garde-fou.
   Sans cette sonde, un pair disparu sans fermer (mobile endormi, tunnel coupé,
   shim tué par Zed) laisse une connexion morte au registre : c'était le bug des
   shims fantômes.

> **Le daemon ne conserve aucun état par client.** Un client qui revient doit
> pouvoir tout reconstruire avec `hello` + `list_threads` + `subscribe`.

Les messages envoyés alors que le socket est coupé sont **mis en file côté PWA**
et rejoués à la reconnexion (sauf `hello`). Le daemon doit donc tolérer un
`subscribe` ou un `send` qui arrive une seconde fois : voir §6 (idempotence).

---

## 2. Forme des messages

```ts
type Message = { type: string } & Record<string, unknown>
```

Règles :

- `type` est le seul discriminant. Un message de type inconnu est **ignoré et
  tracé** par la PWA, jamais fatal. Le daemon doit faire pareil : ajouter un
  message au protocole ne doit jamais casser l'autre bout.
- Champs inconnus : conservés, jamais rejetés.
- `threadId` est **l'identifiant ZRA d'un thread** : l'hexadécimal du BLOB
  `sidebar_threads.thread_id`. Il est stable dans le temps et sert de clé partout.
  Le `session_id` ACP reste interne au daemon — la PWA ne le voit jamais.
- Les dates sont des chaînes ISO 8601. La PWA tolère aussi le format SQLite
  `YYYY-MM-DD HH:MM:SS` (interprété en UTC).

---

## 3. Mobile → daemon

### `hello`
```ts
{ type: 'hello', clientId: string, token?: string }
```
Premier message. `clientId` est un identifiant stable stocké en `localStorage`
(utile pour les logs et, plus tard, Web Push). Le daemon répond le bootstrap —
ou, pour un client hors loopback sans jeton valide, `auth_required`.

### `pair`
```ts
{ type: 'pair', code: string, label?: string }
```
Appairage : `code` est celui que le daemon affiche (6 chiffres,
espaces tolérés), `label` nomme l'appareil (« Android · Chrome »). Réponse :
`paired` puis le bootstrap, ou `error` `pair_failed` (code faux) /
`pair_locked` (trop d'essais depuis cette adresse, le message dit quand
réessayer ; ou 10 échecs au total, tous appareils confondus : appairage
verrouillé jusqu'à `npm run pair` sur le poste).

**Avant l'appairage**, le daemon ignore tout sauf `hello` et `pair`, sans
répondre (la file rejouée par la PWA à la connexion ne produit pas une rafale
d'erreurs), et n'envoie aucune diffusion. La loopback est exemptée.

### `ping`

```ts
{ type: 'ping' }
```

Heartbeat (§1). Le daemon répond `{ type: 'pong' }`, appairé ou non, sans rien
d'autre.

### `list_threads`
```ts
{ type: 'list_threads' }
```
Demande un rafraîchissement complet. Le daemon répond `threads`. Envoyé au
bootstrap, à la reconnexion, au retour au premier plan et sur le bouton
« rafraîchir ».

### `subscribe` / `unsubscribe`
```ts
{ type: 'subscribe', threadId: string, since?: number }
{ type: 'unsubscribe', threadId: string }
```
Abonnement au flux d'un thread. Après `subscribe`, le daemon envoie :

1. le `thread_state` courant (obligatoire) ;
2. le contenu du **ring buffer** de ce thread (2000 événements max), en
   `acp_event`, dans l'ordre ;
3. puis les événements en temps réel.

`since` : la PWA revient sur un thread dont elle a déjà la timeline, à jour
jusqu'à ce `seq`. Le daemon n'envoie alors du ring que les événements
postérieurs. S'il en a perdu depuis (ring évincé, session rechargée par Zed,
daemon redémarré), il envoie à la place un `history`, comme sur
`load_history` : la PWA repart de là.

`unsubscribe` est envoyé quand l'utilisateur quitte l'écran. Le daemon peut
continuer à bufferiser, il ne doit plus pousser.

### `load_history`
```ts
{ type: 'load_history', threadId: string }
```
Demande le replay complet (`session/load`, §5.2). Réponse : `history`, ou
`error`. Opération coûteuse : la PWA ne l'appelle qu'à l'ouverture d'un thread
et sur action explicite « recharger l'historique ».

### `send`
```ts
{ type: 'send', threadId: string, text: string, mode: 'queue' | 'interrupt' }
```
- `queue` : si le tour est `busy`, mettre en file (→ `thread_state.queue`) ;
  sinon envoyer tout de suite.
- `interrupt` : `session/cancel`, attendre l'acquittement, **puis** envoyer.

`text` est **toujours** traité comme un prompt d'agent. Jamais d'interpolation
shell, jamais d'`eval` (§9).

`text` peut contenir des liens de mention `[@nom](file:///…)` (sérialisation
des puces du composer, conception 0.5.2 D3). Le daemon les parse **au départ**
vers le shim ACP et construit les blocs (D1, `zra-daemon/mentions.js`) :
fichier texte ≤ 1 Mo et agent `embeddedContext` → `resource` embarqué (contenu
lu par le daemon) ; sinon `resource_link` ; dossier, binaire, non-UTF-8,
> 1 Mo → `resource_link`. **Garde de sécurité (§9)** : seuls les chemins dont
le `realpath` est contenu dans les `folderPaths` réels du thread sont
lus/embarqués ; hors périmètre → le lien reste en texte littéral. File
d'attente : même texte, parsé au départ. Repli clavier (backend `uia`) : le
texte part tel quel, liens littéraux dans le composer de Zed.

La PWA affiche le message immédiatement (écho local optimiste). Si l'agent le
rejoue en `user_message_chunk`, l'écho est retiré pour éviter le doublon : le
daemon n'a rien à faire pour ça, mais **ne doit pas réécrire le texte**.

### `files`
```ts
{ type: 'files', threadId: string }
```
Listing des fichiers et dossiers du projet pour les mentions `@` (conception
D5) → réponse `files` (§4). Depôt git : `git ls-files --cached --others
--exclude-standard` (trackés + non trackés non ignorés) ; hors git : parcours
récursive, exclusions Zed + `node_modules`. Borne 20 000 entrées, cache 30 s
côté daemon ; la PWA re-demande à l'ouverture du menu si périmé.

### `interrupt`
```ts
{ type: 'interrupt', threadId: string }
```
Couper le tour en cours **sans rien envoyer** (`session/cancel` seul). C'est ce
que fait le bouton Stop ; comme dans Zed, la file reste en pause jusqu'au prochain
envoi. Le texte en cours de saisie côté mobile n'est jamais envoyé par Stop. Si le tour est déjà `idle`, ne rien faire.
Émettre ensuite `thread_state` avec `turn: 'idle'` et, idéalement, un
`zra/notice` « tour interrompu ».

`turn: 'idle'` est dû **même si l'agent n'acquitte pas** le `session/cancel` : le
tour est alors clos d'office et le notice dit ce qui s'est vraiment passé plutôt
que « tour interrompu » (§5). Sans ça, Stop afficherait une
interruption sur un chargement qui ne s'arrête jamais.

### `cancel_queued`
```ts
{ type: 'cancel_queued', threadId: string, queueId: string }
```
Retire une entrée de la file. Réponse : `thread_state` à jour. `queueId` inconnu
⇒ ignorer silencieusement (la file a pu partir entre-temps).

### `set_option`
```ts
{ type: 'set_option', threadId: string, key: 'mode' | 'model' | string, value: string | boolean }
```
Change une option de session ACP. Mêmes contraintes de file qu'un message : si le
tour est en cours, appliquer à la fin. Réponse : `thread_state` à jour, et — si
l'agent l'émet — l'`acp_event` correspondant (`current_mode_update`).

### `respond_permission`
```ts
{ type: 'respond_permission', threadId: string, requestId: string, optionId: string }
```
Répond à une demande de permission (§6.6). `requestId` est celui transporté par
l'`acp_event` de la demande ; `optionId` vient des `options` de l'agent, la PWA ne
l'invente pas. Réponses possibles :

- `permission_resolved` avec `by: 'mobile'` — la réponse a été transmise ;
- `permission_resolved` avec `by: 'desktop'` — le poste avait déjà tranché ;
- `error` `permission_expired` — requête inconnue ou trop tardive.

### `respond_elicitation`
```ts
{
  type: 'respond_elicitation', threadId: string, requestId: string,
  action: 'accept' | 'decline' | 'cancel',
  content?: Record<string, string | number | boolean | string[]>, // avec `accept`
}
```
Répond à une question de l'agent (`zra/elicitation`, §5) : boutons Envoyer,
Refuser, Annuler de Zed. `content` porte une valeur par champ du schéma ; le
shim ne transmet que les champs du schéma. Même course que `respond_permission` :
le premier qui répond gagne, et Zed retire son formulaire. Réponses possibles :

- `elicitation_resolved` avec `by: 'mobile'` — la réponse a été transmise ;
- `error` `elicitation_expired` — question inconnue, déjà répondue ou retirée.

### `new_thread`
```ts
{ type: 'new_thread', agentId: string, folderPaths?: string[] }
```
Ouvre une nouvelle session d'agent sur ce poste (§6.7). Réponse : `threads` à
jour puis `thread_created`, ou `error` `new_thread_failed` (timeout 30 s).

`folderPaths` : le projet où l'ouvrir — les `folderPaths` d'un thread existant,
comparés sans casse ni séparateur. Le daemon refuse (`new_thread_failed`) des
dossiers qu'aucun thread de son index ne porte : le mobile ne fait ouvrir à Zed
que ce que Zed a déjà ouvert. Absent ⇒ la fenêtre Zed active.

### `new_project`
```ts
{ type: 'new_project', name: string, parent: string }
```
Crée un dossier de projet sur ce poste et l'ouvre dans Zed (CLI `--classic`).
`name` : un seul segment de chemin (ni `/` ni `\`, ni `.` ni `..`, 100 caractères
max) ; `parent` : chemin absolu, toujours envoyé par la PWA (pré-rempli,
éditable). Le daemon fait le `mkdir` lui-même — Zed ne crée jamais les dossiers
manquants — puis ouvre le dossier. Aucun thread créé : le projet remonte au
`threads` suivant (poll de l'index), son « + » devient actif.
Réponse : `project_created`, ou `error` `new_project_failed` (dossier déjà
existant, parent inexistant, pilotage de Zed désactivé, échec de la CLI —
auquel cas le dossier créé reste).

### `rename_thread`
```ts
{ type: 'rename_thread', threadId: string, title: string }
```
Renomme le thread (`docs/fr/acp.md`). `session/set_title` d'abord : thread
vivant, le shim émet la requête ; thread fermé, client jetable, sans rouvrir
Zed. Agent sans la capacité (ou qui refuse) et thread ouvert dans Zed : repli,
le shim donne le titre à Zed directement (`session_info_update` synthétique) —
la base de Zed le porte, l'agent l'ignore. Réponse : `threads` à jour, le titre
y est superposé en attendant que l'index de Zed rattrape. Titre vide ⇒ ignoré ;
thread fermé que l'agent ne sait pas nommer ⇒ `error` `capability_missing`.

### `delete_thread`
```ts
{ type: 'delete_thread', threadId: string }
```
Supprime la session côté agent (`session/delete`, unstable), puis masque le
thread de l'index (tombstone persisté : la ligne de Zed reste, mais ne
ressuscite pas). Réponse : `threads` sans le thread. Zed ouvert, son entrée
fantôme reste jusqu'au redémarrage, plus ouvrable — accepté (`docs/fr/acp.md`).
La confirmation est côté PWA. Agent sans la capacité ⇒ `error`
`capability_missing`.

### `push_subscribe` / `push_unsubscribe`
```ts
{ type: 'push_subscribe', machineId: string, subscription: PushSubscriptionJSON }
{ type: 'push_unsubscribe', endpoint: string }
```
Abonnement Web Push du navigateur (`PushSubscription.toJSON()`), rattaché au
poste tel que la PWA le nomme (`machineId`, pour l'URL de la notification).
Réponse : `push_subscribed` / `push_unsubscribed`, ou `error` (abonnement
invalide). Le daemon notifie la fin d'un tour qu'aucun client connecté ne
regarde en direct (§4 `machine.pushKey`).

### `set_keep_awake`
```ts
{ type: 'set_keep_awake', mode: 'off' | '1h' | '4h' | '12h' | 'on' }
```
Bascule « garder éveillé » du poste (`keep-awake.js`,
`reference/conception-zra-veille.md`). `1h`/`4h`/`12h` : durée à partir de
maintenant ; `on` : jusqu'à désactivation. L'état (TTL compris) vit côté daemon
et survit aux déconnexions de la PWA ; il est persisté (`keepAwakeFile`).
Réponse : le `keep_awake` rediffusé à tous les clients reconnus, ou `error`
`invalid_mode` (mode inconnu). Écriture journalisée (§9). L'inhibition
automatique pendant les tours d'agent ne dépend pas de cette bascule.

### `zra/trigger` *(mode bouchon uniquement)*
```ts
{ type: 'zra/trigger', name: string, threadId?: string }
```
Déclencheur de scénario, utilisé par la barre mock de la PWA. **Un daemon réel
doit répondre `error` `unknown_message`** — c'est justement ce qui distingue les
deux, et la barre mock ne s'affiche que si `machine.version` se termine par
`-mock`.

---

## 4. Daemon → mobile

### `auth_required` / `paired`
```ts
{ type: 'auth_required', name: string, reason?: string | null }
{ type: 'paired', token: string, clientId: string }
```
`auth_required` : ce client doit s'appairer — `name` pour l'afficher, `reason`
si un jeton a été présenté et refusé (révoqué) ; la PWA oublie alors ce jeton.
`paired` : le jeton à garder et à présenter dans chaque `hello` ; `clientId` est
l'identifiant de l'appareil côté poste (`npm run pair -- revoke <id>`).
Révoqué, un appareil voit sa connexion fermée (code 4401).

### `machine`
```ts
{
  type: 'machine',
  name: string,            // nom du poste, affiché en tête de groupe
  os?: string,
  zedRunning?: boolean,    // false => bandeau « Zed fermé »
  version?: string,        // suffixe `-mock` => la PWA active sa barre de dev
  agents?: Array<{ id: string, name?: string }>,  // registry agent_servers
  agentIcons?: Record<string, string>,  // SVG bruts du registre ACP (cache de Zed), par id d'agent
  urls?: string[],         // adresses du poste hors loopback (IP locales, ou noms du certificat)
  pushKey?: string | null, // clé VAPID publique (base64url) : abonnement Web Push de la PWA
  home?: string,           // dossier home du poste : parent par défaut d'un nouveau projet
}
```
Envoyé au bootstrap, et à chaque changement notable (Zed lancé/fermé).
`agents` alimente le menu du bouton **+**. Absent ⇒ la PWA déduit les agents des
threads existants.
`agentIcons` : les icônes que Zed a téléchargées du registre ACP
(`external_agents/registry/icons/`), pour les agents configurés et ceux des
threads. La PWA les affiche telles quelles (monochrome `currentColor`) ; un id
sans icône retombe sur les glyphes embarqués, puis sur l'icône générique.

### `threads`
```ts
{ type: 'threads', threads: ThreadSummary[], projects?: ZedProject[] | null }

type ZedProject = {
  folderPaths: string[]     // dossiers du groupe, dans l'ordre d'affichage de Zed
  open: boolean             // un espace de travail de ce projet est chargé dans une fenêtre
}

type ThreadSummary = {
  threadId: string          // hex du BLOB sidebar_threads.thread_id
  sessionId: string | null
  agentId: string | null    // "claude-acp", … — sert à choisir l'icône
  title: string             // title_override ?? title, lus comme Zed (vide ou « New Agent Thread » : absent) ; '' si absent. Un renommage ZRA par ACP est superposé en attendant que Zed rattrape
  titleOverridden?: boolean // renommé dans Zed : prime sur le titre annoncé par l'agent
  folderPaths: string[]     // UTF-8 décodé, séparateurs libres, dans l'ordre d'affichage de Zed (folder_paths_order)
  mainPaths?: string[]      // dépôt principal d'un worktree git lié (main_worktree_paths) ; absent si identique
  updatedAt: string
  interactedAt?: string | null // dernière interaction dans Zed : ordonne et date la liste, à défaut updatedAt
  createdAt?: string | null // informatif, la PWA ne s'en sert pas en v1
  archived: boolean
  remote?: boolean          // projet distant (SSH, WSL : remote_connection)
  turn?: 'busy'             // tour en cours (absent au repos)
  waiting?: boolean         // une permission ou une question attend une réponse
  state: 'live' | 'closed' | 'unknown'
  projectOpen?: boolean | null // projet du thread ouvert dans une fenêtre Zed ; null : inconnu
  canRename?: boolean       // l'agent sait `session/set_title`, ou son thread est ouvert dans Zed (repli) ; absent : inconnu, la PWA tente et découvre
  canDelete?: boolean       // l'agent sait `session/delete` ; même règle
}
```
**Liste complète à chaque fois**, pas un delta : la PWA remplace. À envoyer au
bootstrap, sur `list_threads`, et spontanément quand l'index change (poll 2 s sur
`updated_at`) ou qu'un shim apparaît/disparaît.

`state` : `live` = un shim est connecté pour ce `session_id` ; `closed` = connu
de l'index sans shim ; `unknown` = `session_id` NULL (brouillon de Zed). `turn` et `waiting` : l'activité du thread, rediffusée quand
elle change ; la PWA les montre sur la ligne du thread et de son projet, avec
une pastille de fin de tour non lue. Comme le
sidebar de Zed, la PWA ne liste ni les brouillons, ni les threads sans `agentId`
(agent natif de Zed, illisible par ACP), ni les `remote`.

`projects` : les groupes du sidebar de Zed, toutes fenêtres, dans son ordre.
Relevés dans sa base : `kv_store.session_id` est la session en cours (la
dernière si Zed est fermé) ; chaque espace de travail chargé est une ligne de
`workspaces` qui la porte, avec sa fenêtre ; les groupes d'une fenêtre sont dans
`scoped_kv_store` (`multi_workspace_state`, clé `window_id`). Les fenêtres se
suivent de la plus récemment touchée à la plus ancienne. Une entrée périmée
(identifiant de fenêtre réutilisé d'une session précédente) est ignorée : la
fenêtre ne compte que ses espaces chargés. Zed fermé : la dernière session, tout
à `open: false`. `null` si la base n'a pas ces tables. La PWA montre ces projets
dans cet ordre, même sans thread, et range les autres sous « Projets récents » ;
`null` : tous les projets, par récence.

`projectOpen` : les dossiers du thread sont chargés dans une fenêtre Zed (mêmes
sources ; Zed fermé : `false`). Un projet fermé reste utilisable, le daemon
l'ouvre dans Zed à la demande, dans une nouvelle fenêtre.

### `files`
```ts
{
  type: 'files', threadId: string,
  entries: Array<{ path: string, label: string, name: string, dir: boolean }>,
  truncated: boolean,   // borne 20 000 atteinte
}
```
Réponse à `files` (§3) : fichiers **et dossiers** des `folderPaths` du thread.
`path` absolu (la PWA en fait l'URI `file://` de la mention), `label` relatif
pour l'affichage et le fuzzy — préfixé du nom de la racine si multi-projets.
Dossiers déduits des chemins (git ne liste pas les dossiers vides).

### `thread_state`
```ts
{
  type: 'thread_state',
  threadId: string,
  state: 'live' | 'closed' | 'unknown',
  turn: 'idle' | 'busy',
  turnSince?: number,
  queue: Array<{ queueId: string, text: string, at?: string }>,
  modes?: Array<{ id: string, name?: string }>,
  models?: Array<{ id: string, name?: string }>,
  options?: Array<
    | { id: string, name: string, description?: string, category: string | null,
        type: 'select', values: Array<{ id: string, name?: string }>, currentValue: string | null }
    | { id: string, name: string, description?: string, category: string | null,
        type: 'boolean', currentValue: boolean }
  >,
  commands?: Array<{ name: string, description?: string, input?: { hint: string } }>,
  currentModeId?: string | null,
  currentModelId?: string | null,
}
```
L'état vivant d'un thread. À envoyer : au bootstrap, sur `subscribe`, et à
**chaque** transition `idle ⇄ busy`, changement de file, d'option ou d'état.

`turnSince` : départ du tour en ms (epoch), présent seulement quand `turn` est
`busy`. Daté par le shim à l'envoi réel du premier `session/prompt` du tour
(l'ACP ne date pas les tours) ; sans shim, par la transition vers `busy` vue
par le daemon. La PWA l'utilise pour la durée de génération ; absent (ancien
daemon), elle part de sa propre observation.

C'est ce message qui pilote l'UI : bouton Stop, entrées en file annulables,
sélecteurs de mode/modèle. `modes`/`models` absents ou vides ⇒ pas de sélecteur, ce n'est
pas une erreur : tant qu'aucun shim n'a lu l'`initialize` de l'agent, le daemon
ne connaît pas les options de la session. `commands` alimente le menu `/` du
composer (complétion ; `input.hint` = hint d'argument de la commande) ; absent
ou vide ⇒ pas de menu, ce n'est pas une erreur. Thread fermé : claude-acp
rejoue ses commandes au `session/load`, la PWA les reçoit par `history`.

`options` porte **tous les autres** sélecteurs de l'agent (`configOptions` ACP :
effort, mode rapide…). Le mode et le modèle — les réglages de base — n'y figurent
jamais, ils ont leurs champs dédiés. Liste complète à chaque fois : l'agent peut
en retirer (l'effort disparaît avec un modèle qui ne le gère pas). Seuls les types
`select` et `boolean` passent ; un type inconnu est écarté par le shim. `category`
est indicative (`thought_level`, `model_config`, …), jamais requise. On les change
par `set_option` avec `key` = `id` de l'option (booléen pour un `boolean`).

Règle de Zed : si l'agent annonce `configOptions`, ses `modes` sont ignorés ; les
modes sont ceux du sélecteur de catégorie `mode`, changés par
`session/set_config_option`. Sinon, `modes` et `session/set_mode`.

### `acp_event`
```ts
{ type: 'acp_event', threadId: string, update: object, at?: string, seq?: number }
```
**Le cœur.** `update` est le payload `session/update` de l'agent, **verbatim** :
le daemon ne le relit pas, ne le normalise pas, ne le complète pas.

`seq` : numéro d'ordre attribué par le daemon, croissant pour tous ses threads,
et d'une instance du daemon à la suivante. Il sert à reconnaître un événement
reçu deux fois — par le rejeu du `subscribe` et par l'`history` (voir
`until`) —, et à ne recevoir que la suite en revenant sur un thread (`since`).

**Le message de l'utilisateur.** L'agent ne le renvoie pas en direct
(`claude-agent-acp` ne le rejoue qu'au `session/load`).
Le shim publie donc lui-même un `user_message_chunk` pour chaque prompt qu'il
voit passer, qu'il vienne de Zed ou du mobile, en reprenant les blocs du prompt
tels quels. C'est la seule trame fabriquée par ZRA, et elle le dit :
`update._meta.zra = { synthetic: true, origin: 'zed' | 'mobile' }`. Elle n'est
jamais envoyée à Zed.

La PWA sait rendre :

| `update.sessionUpdate` | rendu |
|---|---|
| `user_message_chunk` | bulle utilisateur, markdown streamé ; un `messageId` différent ouvre un nouveau message |
| `agent_message_chunk` | réponse de l'agent, markdown streamé ; idem pour `messageId` |
| `agent_thought_chunk` | bloc « réflexion », repliable d'un clic ; par défaut, comme Zed, déplié pendant son écriture puis replié |
| `tool_call` / `tool_call_update` | carte repliable (dépliée d'office pour un diff, un terminal ou une autorisation en attente, comme Zed), icône par `kind`, couleur par `status` ; un `tool_call` d'id connu met la carte à jour, un `tool_call_update` d'id inconnu donne un appel en échec (comme Zed) ; `_meta.terminal_*` : sortie du terminal tenu par l'agent (`terminal_info.cwd` quand l'agent le donne ; durée de la carte calculée sur les dates `at` des événements) |
| `plan` | carte de plan, mise à jour en place |
| `notice` | ligne d'avis (`title` — `description`) |
| `compaction_update` / `compaction_summary_chunk` | ligne de compaction, résumé repliable |
| `current_mode_update` | mode courant, lu dans la command bar — pas dans le fil |
| `config_option_update` | ignoré : les options (mode compris) arrivent déjà par `thread_state` — pas dans le fil |
| `available_commands_update` | commandes de l'agent : menu `/` du composer (aussi par `thread_state`) — pas dans le fil |
| `usage_update` | consommation du contexte : jauge anneau dans la barre du composer (texte si pas de maximum connu), coût en infobulle — pas dans le fil |
| `session_info_update` | titre de la top bar (sauf thread renommé dans Zed, `titleOverridden`) et date — pas dans le fil |
| *(autre)* | **bloc brut repliable** — jamais une erreur |

`ToolCallContent` géré : `{type:'content'}`, `{type:'diff', path, oldText, newText}`
(le diff ligne à ligne est calculé côté PWA), `{type:'terminal', terminalId}`.

**Demande de permission.** Elle n'est pas une notification ACP mais une requête.
Le daemon la relaie dans un `acp_event` dont l'`update` porte au minimum :
```ts
{ requestId: string, toolCall: { toolCallId?, title, kind? }, options: Array<{ optionId, name, kind? }> }
```
La PWA la reconnaît à la présence simultanée de `toolCall` et `options`.

### `history`
```ts
{ type: 'history', threadId: string, updates: object[], complete: boolean, until?: number }
```
Réponse à `load_history` (ou à un `subscribe` dont le `since` ne peut plus être
rattrapé), dans l'ordre, au même format que `acp_event.update`.
La PWA **remet la timeline à zéro** et rejoue tout, puis applique les
événements live reçus entre-temps (elle les tamponne) — **sauf** ceux dont le
`seq` est inférieur ou égal à `until`, que l'historique contient déjà.
`complete: false` = historique partiel (l'UI le signale).

D'où vient l'historique :

- **thread fermé** : le replay de `session/load`, par une instance jetable de
  l'agent ;
- **thread live** dont toute la session est passée par le daemon : le ring
  buffer lui-même. On ne relance pas l'agent sur une session que Zed tient
  ouverte. `complete: false` si le ring a évincé son début.

Envoyé aussi **sans demande**, vide, quand Zed recharge une session que le
mobile regarde : l'agent va tout rejouer en direct, la timeline repart de zéro
pour ne pas afficher la conversation deux fois.

### `thread_created`
```ts
{ type: 'thread_created', threadId: string, agentId?: string }
```
Réponse à `new_thread`. À envoyer **après** le `threads` qui contient le nouveau
thread, sinon la PWA ouvre un écran sans titre. La PWA affiche d'abord un écran
de création (`#/new/<poste>`, label pulsé de Zed) dès l'envoi de `new_thread` :
`thread_created` remplace cet écran par le thread. Hors de cet écran, elle ne
navigue que si aucune création n'était suivie (recharge pendant la création) —
pas de focus volé si l'utilisateur est parti ailleurs.

### `project_created`
```ts
{ type: 'project_created', folderPaths: string[] }
```
Réponse à `new_project` : le dossier créé, ouvert dans Zed. Le projet lui-même
remonte au `threads` suivant (poll de l'index de Zed).

### `permission_resolved`
```ts
{
  type: 'permission_resolved', threadId: string, requestId: string,
  optionId: string, optionName?: string, by: 'mobile' | 'desktop',
}
```
Verrouille l'encart. `optionName` est le libellé affiché (repris des `options`
de l'agent) ; absent, la PWA retombe sur `optionId`.

### `elicitation_resolved`
```ts
{
  type: 'elicitation_resolved', threadId: string, requestId: string,
  action: 'accept' | 'decline' | 'cancel', by: 'mobile' | 'desktop' | 'agent',
}
```
La question est close : répondue du mobile ou dans Zed, ou retirée par l'agent
(`by: 'agent'`, tour annulé ou agent arrêté). Comme dans Zed, sa carte quitte
le fil.

### `push_subscribed` / `push_unsubscribed`
```ts
{ type: 'push_subscribed', endpoint: string }
{ type: 'push_unsubscribed', endpoint: string | null }
```
Accusés des abonnements Web Push. Le réglage côté PWA est déjà à jour ; ces
messages ne font que confirmer.

### `keep_awake`
```ts
{ type: 'keep_awake', mode: 'off' | '1h' | '4h' | '12h' | 'on',
  until: number | null, active: boolean, reason: 'turn' | 'manual' | null,
  supported: boolean }
```
État du garde éveillé, au bootstrap puis à chaque changement (bascule,
expiration du TTL, début/fin de tour, mécanisme indisponible). `until` :
échéance ms de la bascule, `null` si `on`/`off`. `active` : l'inhibition est
réellement posée ; `reason` : `turn` (au moins un agent travaille) ou `manual`
(bascule). `supported: false` : le poste ne sait pas inhiber la veille (pas de
logind, macOS…) — la PWA le dit, sans proposer de réglage. Un poste ancien
n'envoie pas ce message.

### `error`
```ts
{ type: 'error', code: string, message: string, threadId?: string }
```
`message` est affiché tel quel — le rédiger pour un humain, dans la langue du
poste (français ou anglais). Le plus souvent en toast ; certains codes ont leur
propre encart (callout de l'écran de création, modale « nouveau projet »…). Codes
attendus par la PWA (les autres passent aussi) :

| `code` | sens | effet côté PWA |
|---|---|---|
| `no_session` | thread sans `session_id` | historique refusé, écran en lecture |
| `no_load_session` | agent sans capacité `loadSession` (§12.2) | « historique indisponible », composer actif |
| `history_unavailable` | le poste ne sait pas relire une session fermée | idem, composer actif |
| `unknown_thread` | `threadId` absent de l'index du poste | toast |
| `index_degraded` | `sidebar_threads` illisible ou au schéma inattendu | toast ; le poste n'expose que les threads live |
| `inject_failed` | l'agent a refusé le prompt (§12.1) | toast, le message reste affiché |
| `permission_expired` | demande déjà tranchée | toast, encart verrouillé |
| `elicitation_expired` | question déjà répondue ou retirée | toast, la carte quitte le fil |
| `new_thread_failed` | Zed n'a pas ouvert de session | callout « Échec du lancement » sur l'écran de création (`#/new/<poste>`) : Réessayer, copier, fermer |
| `new_project_failed` | dossier de projet non créé ou non ouvert | message affiché dans la modale « nouveau projet » |
| `not_zra_thread` | thread fermé d'un agent sans entrée ZRA : Zed le rouvrirait sans shim | toast, lecture seule |
| `capability_missing` | l'agent ne supporte pas la méthode ACP demandée (`session/delete` ; `session/set_title` a un repli quand le thread est ouvert dans Zed, seul le renommage d'un thread fermé échoue) | toast ; le bouton est masqué quand la capacité est connue |
| `prompt_refused` | l'agent a refusé le prompt injecté (mode `auto`, avant le repli clavier) | toast |
| `zed_control_failed` | le pilotage de Zed (CLI, clavier) a échoué ou expiré | toast |
| `internal_error` | erreur inattendue du daemon sur ce message | toast |
| `unknown_message` | message non supporté | toast |
| `pair_failed` | code d'appairage faux | toast, la saisie reste ouverte |
| `pair_locked` | trop d'essais depuis cette adresse, ou appairage verrouillé | toast (le message dit quoi faire) |

---

## 5. Extensions ZRA dans `acp_event`

L'ACP ne couvre pas tout ce que la PWA sait afficher. Les manques passent par des
`sessionUpdate` **préfixés `zra/`** — préfixe réservé, pour qu'on ne les confonde
jamais avec de l'ACP et qu'ils ne cassent rien si l'agent évolue.

### `zra/terminal_output`
```ts
{
  sessionUpdate: 'zra/terminal_output',
  terminalId: string,
  output: string,
  append?: boolean,                       // true = concaténer, false/absent = remplacer
  exitStatus?: { exitCode: number | null, signal?: string },
  truncated?: boolean,
}
```
Le `tool_call` porte `{type:'terminal', terminalId}` ; c'est ce message qui remplit
le bloc. La PWA repeint tous les tool calls qui référencent ce `terminalId`.

### `zra/notice`
```ts
{ sessionUpdate: 'zra/notice', text: string, level?: 'info' | 'warn', untilSend?: boolean }
```
Message du daemon : « tour interrompu », « Zed a fermé l'agent : file
d'attente perdue »… Rendu : warn/error en callout fermable, info en ligne
système discrète. `untilSend` (info éphémère) : callout info, effacé à l'envoi
suivant — c'est le cas de « Tour interrompu. » (interruption acquittée par
l'agent).

Un tour clos **sans** l'agent le dit aussi, avec la marche à suivre : « l'agent
n'a pas acquitté l'interruption : tour clos. Rouvre le thread dans Zed pour
relancer l'agent », « l'agent ne répond plus depuis 12 min : tour clos —
2 message(s) en attente conservé(s). … ». Sans cet avis, le mobile ne verrait
qu'un chargement qui s'arrête.

### `zra/permission_resolved`
```ts
{
  sessionUpdate: 'zra/permission_resolved', requestId: string,
  optionId: string, optionName?: string, by: 'mobile' | 'desktop',
}
```
Double de `permission_resolved`, inscrit dans le ring buffer à la suite de la
demande. Le message direct verrouille l'encart sur le moment ; celui-ci le
verrouille aussi au rejeu d'un `subscribe` et dans l'historique d'un thread
vivant, sans quoi une PWA rechargée réafficherait la demande comme ouverte.
Les deux sont idempotents.

### `zra/elicitation`
```ts
{
  sessionUpdate: 'zra/elicitation', requestId: string, mode: 'form' | 'url',
  toolCallId: string | null, message: string,
  requestedSchema?: { type: 'object', properties: Record<string, object>, required?: string[], title?: string, description?: string }, // mode `form`
  url?: string,             // mode `url`
}
```
Question de l'agent : requête ACP `elicitation/create`, republiée par le shim
telle quelle, dans le thread de sa session — ou, rattachée à une requête de Zed
(`requestId` ACP), dans le thread de cette requête, là où Zed l'affiche aussi.

Mode `form` (chez Claude Agent, l'outil `AskUserQuestion`) : comme Zed, la PWA
en fait une carte du fil — choix unique (`oneOf`/`enum`), choix multiple (`array`), case à cocher (`boolean`), texte ou
nombre. Elle valide les réponses comme Zed avant de les envoyer : champs
requis, longueurs, `pattern`, formats `email`, `uri`, `date`, `date-time`,
bornes des nombres, nombre de choix. Le thread passe en attente (`waiting`)
jusqu'à la réponse.

Mode `url` (émis par un serveur MCP, relayé par Claude Agent, ex. une connexion) : la carte
montre la destination et l'adresse, comme Zed, mais « Ouvrir » reste grisé.
La connexion revient au `localhost` du poste et n'aboutirait pas depuis le
téléphone ; on peut seulement refuser ou annuler du mobile (le shim refuse un
`accept`).

### `zra/elicitation_resolved`
```ts
{ sessionUpdate: 'zra/elicitation_resolved', requestId: string, action: 'accept' | 'decline' | 'cancel', by: 'mobile' | 'desktop' | 'agent' }
```
Double de `elicitation_resolved` dans le ring buffer, pour la même raison que
`zra/permission_resolved`.

---

## 6. Invariants attendus du daemon

1. **Verbatim.** `acp_event.update` et `history.updates` sont les payloads de
   l'agent, non réécrits. C'est le principe de ZRA (`docs/fr/architecture.md`), qui le rend
   immune aux évolutions du protocole.
2. **Ordre.** Les `acp_event` d'un thread arrivent dans l'ordre d'émission. Pas de
   garantie inter-threads.
3. **Ring buffer.** 2000 événements par thread live, rejoués à `subscribe`
   (à partir de `since` s'il est donné), chacun avec son `seq`.
4. **Idempotence.** `subscribe`, `unsubscribe`, `interrupt`, `cancel_queued`
   doivent tolérer d'être reçus deux fois (rejeu à la reconnexion).
5. **Pas d'état client.** Aucun besoin de retenir qui est connecté au-delà du
   socket lui-même.
6. **`thread_state` systématique.** Toute action qui change la file, le tour ou
   une option est suivie d'un `thread_state`. La PWA ne devine rien.
7. **Fail-open côté shim.** Rappel du §3.1 : si le daemon est injoignable ou
   lent, Zed continue de fonctionner normalement. Aucun message de ce protocole
   ne doit pouvoir bloquer l'IDE.
8. **Journalisation.** Toute écriture venue du mobile (`send`, `set_option`,
   `respond_permission`, `respond_elicitation`, `new_thread`, `set_keep_awake`)
   est tracée dans `.zra/injections.log`.

### Ce que la PWA ne fait jamais

- Elle ne réessaie pas un `send` d'elle-même (hors rejeu de reconnexion) : pas de
  double envoi accidentel à un agent.
- Elle n'interprète pas le contenu ACP : pas de parsing de format d'agent, pas de
  calcul de diff sémantique, pas de reconstruction d'état à partir du texte.
- Elle ne devine pas l'état d'un thread : `state` et `turn` viennent du daemon.

---

## 7. Séquences de référence

**Ouvrir un thread live**
```
mobile                          daemon
  | subscribe(threadId)          |
  |                              |-- thread_state (turn, queue, modes…)
  |                              |-- acp_event × N   (ring buffer)
  | load_history(threadId)       |
  |                              |-- history(updates, complete)
  |                              |-- acp_event …     (temps réel)
```

**Envoyer pendant un tour**
```
  | send(text, mode='queue')     |
  |                              |-- thread_state(turn='busy', queue=[{queueId,…}])
  |                              |   … fin du tour …
  |                              |-- thread_state(turn='idle', queue=[])
  |                              |-- acp_event(user_message_chunk)  [si l'agent le rejoue]
  |                              |-- acp_event(agent_message_chunk) …
```

**Stop** — on coupe, rien d'autre ; la file attend le prochain envoi. Le texte en cours de saisie dans la
PWA n'est jamais envoyé par Stop.
```
  | interrupt(threadId)          |
  |                              |-- acp_event(zra/notice "tour interrompu")
  |                              |-- thread_state(turn='idle')
```

**Envoyer maintenant** (un message en file) — le tour est coupé, le message part.
```
  | cancel_queued(queueId)       |
  | send(text, mode='interrupt') |
  |                              |-- acp_event(zra/notice "tour interrompu")
  |                              |-- thread_state(turn='idle', queue=[])
  |                              |-- acp_event(user_message_chunk) …
```

**Permission**
```
  |                              |-- acp_event({requestId, toolCall, options})
  |                              |   (turn reste 'busy' : l'agent attend)
  | respond_permission(optionId) |
  |                              |-- permission_resolved(by='mobile')
  |                              |-- acp_event(tool_call_update …) — le tour reprend
```

**Nouvelle session**
```
  | new_thread(agentId)          |
  |                              |   … UIA : Zed ouvre un thread, un shim se connecte …
  |                              |-- threads(… + le nouveau)
  |                              |-- thread_created(threadId, agentId)
```

---

## 8. Vérifier une implémentation

- `zra-daemon/test/protocol.test.mjs` : check-list de ce document, message par message, contre le vrai daemon.
- `zra-daemon/test/e2e-shim.test.mjs` : la chaîne réelle (daemon, shim, agent bouchon) — verbatim, file tenue par le shim, `session/load`, permissions, perte du shim.
- `zra-client/test/mock-daemon.test.mjs` : le bouchon (`npm run mock`), pour les cas durs à provoquer avec un vrai agent.
