# zra-tray

Binaire natif Rust (Windows, Linux) qui supervise ZRA, affiche l'icône de zone
de notification et sert l'onboarding ainsi que la console de gestion locale.
Point d'entrée de l'exe standalone distribué en release (archive « app »
embarquée), optionnel en dépôt git (`npm run tray`).

## Exe standalone (un seul fichier par plateforme)

L'asset de release est un exe auto-extracteur : le binaire tray avec l'archive
« app » collée à sa suite (footer magique `ZRASTB01` + taille,
`standalone.rs` / `scripts/ci-package-app.mjs`). Pas de mode portable — la
config doit vivre dans le dossier utilisateur et l'exe nu ne trouverait pas
`app/` : l'installation est la seule vie, faite par le stub :

1. instance déjà installée → la lancer telle quelle — ou **re-run =
   upgrade** si la version embarquée est plus récente : elle est posée en
   pending (même mécanique que l'update, `update.rs::pose_pending`) et
   appliquée tout de suite si aucune instance ne vit (verrou libre), sinon
   à l'arrêt du tray ou depuis la console ;
2. sinon → extraire l'archive **directement à l'emplacement d'installation**
   (`install.rs::target`, racine du zip ignorée), puis lancer la copie : elle
   est installée par construction, l'onboarding qui suit configure et pose
   raccourci + clé d'applications.

Il n'existe plus d'asset « tray seul » en release, et la console n'a plus
de bouton « Installer sur ce poste » : l'état « layout app non installé » ne
peut plus exister. L'update (5.4) télécharge l'exe standalone et relit son
archive embarquée. Compat : l’archive zip de staging reste rattachée aux
releases (par la CI, à partir de 0.7.1 ; posée à la main pour 0.7.0) —
l’updater 0.6.0 télécharge encore ce format, l’exe embarque le même zip
(`scripts/extract-standalone-zip.mjs` sert de rattrapage manuel) ; à
retirer quand plus aucune 0.6.0 ne vit.

## Deux modes : poste et relais

Le mode est choisi au premier lancement (onboarding) et se bascule à tout
moment depuis le menu du tray ou la console de gestion (`.zra/tray.json`) :

| Mode | Rôle | Processus supervisé |
|---|---|---|
| **Poste** | Machine où tourne Zed | `zra-daemon/index.js` (`--log .zra/logs/daemon.log`) |
| **Relais** | Serveur du réseau local / homelab | `zra-relay/index.js` (écoute, port et TLS passés par variables d'environnement) |

Dans les deux modes :

- **Supervision** (`supervisor.rs`) : lancement avec le chemin absolu de Node
  figé à l'onboarding, arrêt propre puis kill, relance automatique avec backoff
  sur crash. Si un daemon ou un relais répond déjà sur le port au démarrage, le
  tray l'**adopte** et sonde son état sans le tuer à la sortie.
- **Headless** (`--headless`, ou automatique sous Linux sans `DISPLAY` ni
  `WAYLAND_DISPLAY`) : la supervision et la console locale tournent sans icône
  graphique (homelab sans bureau). L'URL de la console est écrite au journal.
- **Instance unique** : verrou `.zra/tray.lock`. Relancer l'exécutable pendant
  l'onboarding rouvre la page dans le navigateur.

## Onboarding et console de gestion

Un serveur HTTP **loopback uniquement** (`127.0.0.1`, port choisi par l'OS)
sert deux pages locales sans dépendance externe (tokens Gruvbox clair/sombre) :

- **Onboarding** (`onboarding.rs`, `onboarding.html`) : s'ouvre au premier
  lancement (tant que `.zra/tray.json` n'existe pas). Choix du mode :
  - *Poste* : détection de Node et de Zed, câblage des agents Zed (`setup.mjs`),
    démarrage automatique (`service.mjs`) et raccourci + clé « Applications
    installées » — l'installation elle-même précède : le stub du standalone a
    déjà extrait l'archive à l'emplacement fixe. Premier code d'appairage.
  - *Relais* : port, adresse d'écoute (`0.0.0.0` par défaut), certificat TLS
    optionnel, démarrage automatique.
- **Console de gestion** (`console.rs`, `console.html`) : ouverte depuis le
  menu (« Console de gestion… »). État du service en direct (threads live,
  clients connectés, URL, code d'appairage), bascule poste ↔ relais, case de
  démarrage automatique, fin du journal, vérification et application des mises
  à jour, désinstallation,
  arrêt du tray.

## Menu de l'icône

L'icône suit le thème clair/sombre de la barre des tâches sous Windows
(`SystemUsesLightTheme`, sondé toutes les 5 s ; variante sombre sous Linux).

- État en tête (`Poste — en ligne (2 live)` ou `Relais — :7777`)
- **Ouvrir ZRA** (ouvre la PWA locale dans le navigateur)
- **Console de gestion…**
- **Copier l'URL** / **Copier le code d'appairage** (mode poste ; sur Linux, le
  thread de presse-papiers X11/Wayland reste actif jusqu'au remplacement)
- **Ouvrir les journaux** (`.zra/logs/`)
- **Redémarrer** / **Passer en mode Relais / Poste** / **Quitter**

## Cycle de vie de l'application

En layout archive (`zra-tray` à côté de `app/`), le tray gère trois opérations
désactivées en layout dépôt git :

1. **Installation (standalone, `standalone.rs`)** : l'exe standalone extrait
   son archive embarquée directement à l'emplacement fixe —
   `%LOCALAPPDATA%\Programs\zra` (Windows) / `~/.local/share/zra` (Linux) —
   puis lance la copie installée ; l'onboarding qui suit configure (mode,
   Node, agents Zed, démarrage automatique, TLS) et pose raccourci Menu
   Démarrer + clé `HKCU\…\Uninstall\ZRA` sous Windows. Une instance déjà
   installée est relancée telle quelle : les mises à jour passent par le canal
   des releases, pas par un re-téléchargement.
2. **Mises à jour (`update.rs`)** : deux canaux, sur les releases Forgejo
   (GitHub en repli). **Stable** (défaut) : la dernière release sans suffixe.
   **Dev** (case des paramètres avancés de l'onboarding, ou bouton « Passer au
   canal dev » de la console) : la plus haute version semver, pré-versions
   `-dev.N` et `-rc.N` comprises. Changer de canal abandonne une version déjà
   téléchargée. Les mises à jour ne font que monter ; « Revenir à la version
   stable » télécharge la dernière stable, même plus ancienne, installée au
   prochain redémarrage. La CI marque en pré-version les tags à suffixe, que
   `releases/latest` exclut. Vérification au démarrage et toutes les 24 h (si
   activée, défaut), ou bouton « Vérifier ». L'exe standalone de la version est
   téléchargé en arrière-plan, son archive embarquée extraite dans
   `.zra/updates/`, puis appliquée à l'arrêt ou au clic sur « Installer et
   redémarrer ». Le code de `app/` est remplacé (`replace_app`) : les entrées
   livrées (ancienne et nouvelle version) sont déplacées dans
   `.zra/updates/old-<horodatage>/`, puis les nouvelles copiées, puis
   l'ancien code supprimé ; un échec (fichier verrouillé, copie) remet
   l'installation en place. `.zra`, `zra.config.json`, les fichiers ajoutés
   par l'utilisateur et le dossier config utilisateur ne sont pas touchés.
   Sous Windows l'exécutable vivant est renommé puis remplacé (nettoyé après
   sortie), sous Linux remplacé par `exec` en place (même PID).
3. **Désinstallation (`uninstall.rs`)** : arrête le service, retire le
   démarrage automatique (`service.mjs uninstall` / unité relais), dé-câble Zed
   (`setup.mjs uninstall`), retire le raccourci et la clé Windows, et supprime
   le dossier d'application. Deux choix : **garder mes paramètres** (défaut :
   conserve le dossier config utilisateur — réglages, appareils appairés,
   certificats) ou **tout désinstaller**.

## Démarrage automatique du relais sous Linux (`relay_unit.rs`)

En mode poste, le démarrage automatique délègue à `scripts/service.mjs`
(tâche planifiée Windows, `systemd --user` ou autostart XDG). En mode relais
sous Linux avec systemd, le tray pose sa propre unité utilisateur
`~/.config/systemd/user/zra-relay.service` et active `loginctl enable-linger`
(sans sudo) pour que le relais parte au boot même sans session ouverte. Une
entrée XDG autostart compagnon (`zra-relay-login.desktop`) relance l'unité avec
l'environnement graphique à l'ouverture de session pour faire apparaître
l'icône. La bascule poste ↔ relais migre automatiquement l'unité active.

## Langue (i18n)

Même mécanique que le daemon et la PWA : textes de référence en français dans
le code (`tr!` en Rust, `tr` et `data-i18n` dans les pages HTML), catalogue
anglais embarqué à la compilation (`zra-tray/i18n/en.json`), langue choisie par
`ZRA_LANG` ou la locale du système (`i18n.rs`). Vérifié par
`scripts/i18n-test.mjs`.

## Fichiers (`zra-tray/src/`)

L'icône de fichier de l'exe Windows (Explorateur, raccourci Menu Démarrer)
est une ressource Win32 embarquée à la compilation par `build.rs` (crate
`winresource`, Windows uniquement) depuis `zra-tray.ico` — généré par
`scripts/gen-icons.mjs`, distinct de l'icône tray posée au runtime.

| Fichier | Rôle |
|---|---|
| `main.rs` | boucle d'événements `tao`, icône et menu `tray-icon`, verrou d'instance, presse-papiers |
| `config.rs` | découverte de la racine (dépôt, installé), `tray.json`, séparation config / jetable |
| `supervisor.rs` | cycle de vie du sous-processus Node (daemon ou relais), adoption, journaux |
| `status.rs` | sonde HTTP `/status` (daemon) et TCP/HTTP (relais), lecture du code d'appairage |
| `orchestrate.rs` | exécution de `scripts/setup.mjs` et `scripts/service.mjs` en JSON |
| `onboarding.rs`, `onboarding.html` | serveur loopback et assistant de premier lancement |
| `console.rs`, `console.html` | serveur loopback et console de gestion |
| `install.rs` | emplacement d'installation, raccourci Menu Démarrer, clé HKCU (posés à l'onboarding) |
| `standalone.rs` | stub auto-extracteur (footer, extraction à l'emplacement d'installation, relance ou redirection) |
| `update.rs` | vérification des releases (Forgejo/GitHub), téléchargement de l'exe standalone, extraction, remplacement du binaire |
| `uninstall.rs` | dé-câblage complet et suppression du dossier d'application (avec ou sans config utilisateur) |
| `relay_unit.rs` | unité `systemd --user` du relais, linger, reprise graphique à l'ouverture de session |
| `node.rs` | détection du binaire `node` (≥ 24) sur le poste |
| `i18n.rs` | détection de la locale système, macro `tr!`, injection du catalogue dans les pages HTML |

## Tests

```bash
cargo test --manifest-path zra-tray/Cargo.toml   # tests unitaires Rust (config, install, update, relay_unit, i18n…)
node --test zra-tray/test/*.test.mjs             # pages onboarding et console en jsdom (inclus dans npm test)
```
