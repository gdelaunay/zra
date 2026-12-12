# Changelog

[English](https://forgejo.gdelaunay.fr/gdelaunay/zra/src/branch/main/CHANGELOG.en.md)

## v0.7.2 — 2026-12-12 — Canal dev et remplacement propre de l'installation (`ee4386a`)

- **Canal dev** : en plus du canal stable (défaut), le tray peut suivre les versions de test (`1.0.0-dev.N`, `1.0.0-rc.N`), comparées en semver. Case dans les paramètres avancés de l'onboarding, bouton « Passer au canal dev » dans la console, avec une confirmation d'avertissement. La CI publie les tags à suffixe en pré-version, que les installations stables ne voient pas.
- **Retour au stable** : bouton « Revenir à la version stable » de la console. La dernière stable est téléchargée, même si elle est plus ancienne que la version de test, puis installée au prochain redémarrage. Les mises à jour automatiques, elles, ne font que monter.
- **Remplacement propre de `app/`** : à l'update, le code livré est remplacé au lieu d'être copié par-dessus, donc les fichiers retirés par la nouvelle version disparaissent. L'ancien code est d'abord mis de côté : un fichier verrouillé ou une copie ratée remet l'installation en place. `.zra`, `zra.config.json`, les fichiers ajoutés par l'utilisateur et le dossier config utilisateur ne sont pas touchés. L'exe et `app/` sont appliqués ensemble.

## v0.7.1 — 2026-12-06 — Bit exécutable des extractions zip (Linux) (`4bc109f`)

- **Bit exécutable perdu à l’extraction zip (Linux)** : l’extraction ne restituait pas les modes Unix — le binaire extrait perdait son `+x`, tuant l’update (rename puis `exec` en EACCES, tray mort après « Appliquer et redémarrer ») comme l’install standalone neuve. L’extraction restitue maintenant le mode porté par l’archive, et `0755` est forcé aux points qui posent le binaire (application du pending, install et upgrade par re-run du stub).
- **Zip de compat sur la release 0.7.0** : l’archive zip de staging (Windows, Linux) rattachée à la main — l’updater 0.6.0 télécharge encore ce format, l’exe standalone ne lui suffit pas. Extraite de l’exe publié (`scripts/extract-standalone-zip.mjs`, footer `ZRASTB01`). Update 0.6.0 → 0.7.0 validée en réel sous Windows (check → téléchargement → pending → application au restart) ; sous Linux, le binaire extrait perdait son bit exécutable (bug corrigé ci-dessus — rattrapage : `chmod +x ~/.local/share/zra/zra-tray`). À partir de 0.7.1, la CI rattache le zip automatiquement (asset de compat, à retirer quand plus aucune 0.6.0 ne vit).

## v0.7.0 — 2026-12-06 — Exe standalone, installation unique (`2273e51`)

- **Exe standalone** : un seul fichier par plateforme en release — le binaire tray avec l'archive « app » embarquée (footer `ZRASTB01`), assemblé par la CI (`ci-package-app.mjs`). Lancé tel quel, le stub **installe** : extraction directe de l'archive à l'emplacement fixe (`%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra`) puis lancement de la copie installée ; instance déjà installée → relance de celle-ci, ou **re-run = upgrade** si la version embarquée est plus récente (pending posé — même mécanique que l'update — appliqué immédiatement si aucune instance ne vit, sinon à l'arrêt ou depuis la console).
- **Fin du mode portable** : la notion disparaît avec l'exe autoportant. La case « Installer sur ce poste » de l'onboarding (info « Installé sur ce poste » à la place) et le bouton « Installer sur ce poste » de la console sont retirés — l'installation précède l'onboarding par construction, et l'état « layout app non installé » ne peut plus exister.
- **Un seul asset par plateforme** : plus d'archive zip ni de binaire tray nu en release — l'exe nu ne trouvait pas `app/` (« Racine ZRA introuvable »). L'update (5.4) télécharge l'exe standalone et relit son archive embarquée ; `npm run setup` ne propose plus le téléchargement du binaire (feature supprimée, `tray-download.mjs` retiré).

## v0.6.0 — 2026-11-28 — Tray natif et distribution (`697a5c1`)

- **`zra-tray/`** : binaire natif Rust (Windows, Linux) à deux modes — **poste** (supervise `zra-daemon`) et **relais** (supervise `zra-relay`), bascule depuis le menu ou la console. Icône de zone de notification adaptée au thème (clair/sombre sous Windows, SNI/XEmbed sous Linux) ou mode `--headless` automatique sans session graphique.
- **Onboarding et console de gestion** (serveur HTTP loopback, Gruvbox clair/sombre, bilingue fr/en via `zra-tray/i18n/en.json`) : assistant au premier lancement (détection Node/Zed, câblage des agents, démarrage automatique, code d'appairage, ou configuration écoute/TLS du relais) ; console de gestion ouverte depuis le menu (état en direct, bascule poste ↔ relais avec migration de l'autostart, journaux, mises à jour, désinstallation).
- **Distribution, installation et mises à jour** :
  - **Self-install** : option « Installer sur ce poste » à l'onboarding (ou mode portable) — copie vers `%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra`, recâblage des chemins absolus, raccourci Menu Démarrer et clé `HKCU\…\Uninstall\ZRA`.
  - **Config en deux emplacements** : en layout installé, réglages (`zra.config.json`, `tray.json`) et données précieuses (appairage, abonnements push, certificats TLS, garde éveillé, `thread-ops`) vivent dans `%APPDATA%\zra` / `~/.config/zra` et survivent aux mises à jour ; le jetable (journaux, `injections.log`, `records/`, verrou, `updates/`) reste dans le `.zra` d'installation.
  - **Auto-update et CI** : vérification des releases (Forgejo, GitHub en repli), téléchargement en arrière-plan et remplacement à l'arrêt ou au redémarrage ; workflow CI unique construisant et publiant les archives Windows/Linux x64 sur les deux forges ; `npm run setup -- install --apply` propose de télécharger le binaire précompilé.
  - **Désinstallation** : arrêt du service, retrait du démarrage automatique (dont l'unité `systemd --user` `zra-relay.service` + linger sous Linux), dé-câblage de Zed et suppression du dossier d'application, avec choix « garder mes paramètres » ou « tout désinstaller ».
- **Garde éveillé** : empêche la veille automatique du poste pendant un tour d'agent, plus bascule explicite par poste (1 h / 4 h / 12 h / continu) persistée côté daemon (`.zra/keep-awake.json`) ; helper résident (`keep-awake.ps1` / `systemd-inhibit`) relâché automatiquement si le daemon meurt ; indicateur café + décompte TTL sur la ligne du poste.
- **Interface PWA et protocole** :
  - Fenêtres de réglages (globaux et par poste) et modales (confirmations avec sévérité, nouveau projet, appairage) refondues sur le modèle de Zed (`settings_ui`, `ui_prompt`) à la place des feuilles du bas.
  - Écran de création de thread (`#/new/<poste>`) calqué sur Zed : label centré pulsé pendant l'ouverture, callout « Échec du lancement » avec bouton Réessayer sur `new_thread_failed`.
  - Durée de génération réelle : départ du tour daté par le shim à l'envoi du `session/prompt` (`turnSince` dans `thread_state`).
  - Auto-scroll en cours de tour : ne se coupe plus que sur un geste utilisateur avéré (molette, tactile, clavier, scrollbar), jamais sur un re-render ou repli de bloc.
  - Poste implicite détecté par le marqueur `GET /zra-daemon` sur tout port/adresse ; relais enrichi d'un port optionnel par poste (`/to/<ip>:<port>/ws`).

## v0.5.4 — 2026-11-21 — Relais HTTPS (`5d9583e`)

- `zra-relay/` : package Node optionnel, sans build — sert la PWA et relaie `wss://<hôte>/to/<ip>/ws` → `ws://<ip>:7777/ws`, pipe transparent octet par octet (appairage, ping/pong, fermetures de bout en bout) ; IPv4 privées uniquement (RFC 1918 + CGNAT), publique/hostname/loopback/link-local refusées ; requête vers le poste sans `Origin` → rien à configurer sur les postes
- HTTPS, deux formes : proxy du homelab devant (NPM/Caddy, relais en HTTP local) ou autonome (`ZRA_RELAY_TLS_CERT`/`KEY`, cert DNS-01, relecture à chaud, échéance au journal) ; une seule config HTTPS, un poste de plus = son IP
- Client : détection auto au boot (marqueur `GET /zra-relay`) ; mode relais = saisir une IP, route `/to/<ip>` sur l'origine, titre = alias ou IP, sous-titre `ws://IP:7777` ; diagnostics adaptés (502 poste éteint, 403 adresse refusée, relais injoignable) ; servi ailleurs : mode direct inchangé
- UI : permission en attente → icône warning en en-tête (au lieu de la pastille pulsante) ; blocs « Entrée/Sortie brute » réservés aux événements non gérés
- Simplification : `scripts/wireguard.mjs`, lib QR et piste Tailscale supprimés ; `deploy.md` réécrit (relais recommandé, exposition et sécurité à l'utilisateur), architecture/client/README/config examples bilingues ; tests launcher hermétiques (fuite `ZRA_SHIMMED` du shell de dev)
- Validation réelle : appairage LAN via NPM (HTTPS → relais → daemon), IP publique 403, relais coupé → daemon indépendant, journaux du relais muets ; `npm test` vert, i18n complet (550 textes daemon, 251 client)

## v0.5.3 — 2026-11-21 — Tous les threads par le shim (`3aff3ff`)

- L'entrée d'origine des agents npx (`claude-acp`, `pi-acp`, `qwen-code`…) passe par le shim : elle reste `registry` — Zed garde l'installation et les mises à jour — et son `env` porte un preload node (`NODE_OPTIONS --import data:` percent-encodé) qui lance le shim avant le code de l'agent. Tous les threads, anciens compris, deviennent pilotables : plus de cadenas (`not_zra_thread`) ni de deux familles d'agents ; les entrées `… (zra)` des agents npx sont dégagées à l'install (confirmation)
- Fail-open jusqu'au bout : ZRA supprimé sans uninstall, l'import dynamique échoue, le `catch` avale, l'agent démarre tel quel ; daemon absent ou planté, le relai continue ; dépôt déplacé, preload silencieux (`setup status` le signale). Le `NODE_OPTIONS` de l'utilisateur est conservé, l'`npm install` de Zed n'est pas affecté
- Launcher (`zra-shim/launcher.mjs`) : spawn le shim autour de la commande de Zed, stdio inherit, code de sortie transmis, `NODE_OPTIONS` retiré de l'env transmis (pas de cascade vers l'agent ni ses sous-process node), garde `ZRA_SHIMMED`, journal fichier uniquement
- Édition chirurgicale de l'env (`upsertAgentServerEnv`, `removeAgentServerEnv`) : seule la tranche env change, le reste du fichier reste octet pour octet ; uninstall rend l'env des entrées d'origine et retire l'entrée réduite à `{"type":"registry"}` ; agents binaires inchangés (entrée `… (zra)` à côté, `NODE_OPTIONS` sans effet sur un binaire)
- Résolution de commande sans preload ni `ZRA_*` (`withoutZraEnv`) : le daemon qui relit un thread fermé et le shim lancent l'agent sans re-preload ; entrée registry shimée reconnue (`isPreloadEntry`), `wraps` posé pour la PWA
- Tests : launcher en vrais processus (chaîne réelle, fail-open launcher/shim absents, double preload, pas de cascade), round-trip install→uninstall à l'octet, résolution et détection ; issue notée : erreurs de l'agent (détail `error.data` perdu, rendu legacy vs callout « An Error Happened » de Zed)
- Doc : lignes `zed.md` vérifiées dans v1.28.1 (`settings_env` appliqué en dernier, Install/Remove du panneau registry), `shim.md` (les deux cas, launcher), `architecture.md`, `deploy.md`, `limitations.md` (threads des binaires créés hors ZRA), README — bilingue

## v0.5.2 — 2026-11-21 — Composer : commandes `/`, mentions `@` (`0224107`)

- Commandes `/` : menu de complétion fuzzy ancré au caret (navigation ↑↓ stable, fermeture à l'espace), aparté de description, hint d'argument via le shim ; validation à l'envoi avec callout d'erreur ; Échap masque le menu jusqu'à la prochaine saisie
- Composer contenteditable : façade textarea, puces de mention atomiques ; le menu `/` et les mentions `@` vivent dans le même éditeur
- Mentions `@` : fichiers et dossiers du projet, menu fuzzy borné 100, listing daemon (git, borne 20 000, cache 30 s) ; blocs ACP resource/resource_link avec garde realpath, shim en blocs, rendu au rejeu (claude) ; écho local réconcilié, plus de doublon fantôme
- Jeu d'icônes de fichiers au choix (défaut, Colored Zed Dark/Light vendored) : port `FileIcons::get_icon`, associations générées depuis Zed (`npm run file-icons`), réglage dans la section Thème
- Fenêtres dupliquées corrigées : toujours `zed --classic` (MatchExact en 1.28.1) ; plomberie `newWindow` retirée
- Interface : scrollbar 6 px auto-masquée à fondu animé (Blink), pastille d'état effacée sous les actions, top bar ouvre les réglages globaux + rechargement de l'historique en bouton dédié, loupe pour les tool calls read, blocs réflexion alignés à 20 px, hitbox des boutons icônes 28 px, espacement 6 px des barres, plus de temps relatif dans la top bar
- Doc : fiches Zed/ACP du composer, conception (`reference/conception-composer.md`), galerie section 14 — bilingue

## v0.5.1 — 2026-11-20 — Threads : renommer, supprimer, push (`1f97b67`)

- Renommer et supprimer par ACP (`session/set_title`, `session/delete`, unstable), gatés par les capacités de l'agent : le shim émet si le thread est vivant, un client jetable sinon — sans rouvrir Zed, jamais d'écriture dans sa base (tombstones persistés, titre de l'agent superposé en attendant que Zed rattrape, `thread-ops.js`)
- Liste des threads : actions au survol sur desktop, à l'appui long sur mobile — crayon, stop teinté erreur, poubelle, fondu comme Zed ; renommage inline (Entrée/Échap), suppression avec confirmation ; boutons masqués quand l'agent ne sait pas faire
- Page agent : le titre est un input éditable sans changement d'apparence, tout le titre sélectionné au clic, taille ajustée au texte ; sélection au bleu clair d'accent de Zed
- Notifications push de fin de tour (Web Push sans dépendance : VAPID ES256, chiffrement aes128gcm), seulement quand aucun client connecté ne regarde le thread ; réglage « Notifications (fin de tour) » dans la PWA, clic sur la notification → le thread
- Doc : fiches ACP (`docs/fr/acp.md`), protocole (nouveaux messages, gating), client, daemon — bilingue

## v0.5 — 2026-11-20 — Coller au panneau agent de Zed (`3903bd9`)

- Fil du thread recopié sur le panel de Zed 1.28.1 : texte brut sans bulles, tool calls en ligne ou en carte, diff sans gouttière, carte terminal (dossier, durée, échec), permission dans la carte de son tool call, plan au-dessus du composer, callouts, spinner braille de Zed pour le tour en cours
- Composer et barres : jauge de contexte en anneau, sélecteurs de mode et de modèle, « + » présent mais désactivé, barre du bas commune aux deux écrans avec les icônes exactes de Zed, liste des threads en lignes indentées avec puce de worktree
- Hauteurs libres comme Zed : réflexions (défaut « auto »), sorties de terminal et entrées/sorties brutes sans plafond
- Thèmes : huit thèmes, tokens élargis (135), défaut One dark/light selon le navigateur, premier choix manuel figé ; réglages de langue (auto/fr/en) et de taille du texte
- Polices de Zed embarquées : IBM Plex Sans et Lilex (OFL 1.1)
- Icônes des agents du registre ACP : le daemon lit le cache de Zed
- Comportements : suivi du fil coupé au premier geste et repris en bas, pas de curseur de streaming dans le fil, envoi désactivé champ vide, filtre des threads persisté, messages de l'utilisateur non éditables (les agents ACP ne savent pas tronquer le fil)
- Licence MIT : fichier `LICENSE`, mention dans les deux README
- Doc : références visuelles de l'UI de Zed (`reference/zed-ui/agent-panel`, `reference/zed-ui/threads-sidebar`, `reference/zed-ui/bottom-bar`), spécification ACP v1 en lecture seule (`_upstream/acp`), fiches de conception (`reference/`)

## v0.4 — 2026-11-19 — Audit, sécurité, conformité à Zed (`bd6ca86`)

- Sécurité : XSS markdown corrigée, canaux loopback, connexions non appairées plafonnées, appairage verrouillable, réseaux publics écartés (profils réseau relus à chaque tour)
- Durcissement : rotation du journal, file hors ligne, filet du shim, Wayland explicite, CI
- Connexion mobile : diagnostic lisible pendant les retries (poste injoignable, proxy sans poste, refus 403), reconnexion temporisée au retour réseau, backoff préservé entre les réveils automatiques
- Alignement sur Zed 1.28.1 : index des threads, lancement des agents (focus rendu à l'éditeur), canaux stable/preview/nightly/dev ; relecture des threads fermés lancée comme Zed (capacités, environnement du projet), sorties de terminal comprises
- Shim : sessions reprises et fermées suivies, mode et options synchronisés avec Zed, permission tranchée sur le mobile retirée de Zed ; questions de l’agent (élicitation) répondues depuis le mobile, comme dans Zed
- Fil comme dans Zed : `session/update`, sortie des terminaux, dépliage par défaut ; permission dans la carte de son tool call, plan au-dessus du composer ; Stop met la file en pause, « envoyer maintenant »
- Liste des threads comme le sidebar de Zed : tour en cours, permission en attente, fin non lue, tri, dates et noms, titre vide comme Zed ; projets et ordre du sidebar, autres sous « Projets récents »
- Français et anglais : messages du daemon, du shim, des scripts et de la PWA ; doc bilingue regroupée dans `docs/`
- Setup : entrées nommées d'après le registry de Zed ; licence et `THIRD_PARTY_NOTICES.md`

## v0.3 — 2026-10-19 — Portage Linux & tests de régression (`e752972`)

- Portage Linux complet : Ubuntu 24.04/GNOME/Wayland (poste de portage), Debian 13/KDE/X11, MX Linux 23/Xfce/X11 vérifiés en réel
- Détection de plateforme unifiée, chemins Zed/ZRA par OS
- Backends service : systemd --user, XDG autostart
- Pilotage clavier via xdotool (X11 & XWayland)
- Campagne de tests de régression (764 tests verts)
- Correction des shims fantômes (FIN écouté, sonde de vie)

## v0.2 — 2026-09-28 — HTTPS & accès distant (`ab9d00e`)

- Round 3 validé : HTTPS derrière reverse proxy, port 443 par défaut
- Accès distant via VPN (WireGuard)
- Appairage des appareils en réseau local
- Déploiement automatisé (tâche planifiée, TLS à chaud, journal sur disque)
- Compatibilité : Node 24, Windows PowerShell 5.1, installation passe-partout
- Streaming fiable (désync mobile corrigée, backoff + timeout handshake)
- Threads regroupés par projet, cadenas lecture seule, auto-scroll à l'envoi
- Permissions propres, hiérarchie visuelle poste/projet/thread

## v0.1 — 2026-09-22 — Client multi-agents (`b8e577a`)

- Architecture daemon / shim / client en place
- Protocole ZRA, index des threads, plomberie ACP
- Installation dans Zed, pilotage clavier
- Regroupement des threads par projet
- Streaming fluide (révélation régulière, dernier bloc seul repeint)
- Surcouches empilables, réglages génériques de l'agent
