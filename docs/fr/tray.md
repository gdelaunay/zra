# zra-tray

Binaire natif Rust (Windows, Linux) qui supervise ZRA, affiche l'icône de zone
de notification et sert l'onboarding ainsi que la console de gestion locale.
Point d'entrée de l'archive prête à l'emploi (« app »), optionnel en dépôt git
(`npm run tray` ou binaire téléchargé dans `.zra/bin/` par `npm run setup`).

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
  - *Poste* : détection de Node et de Zed, installation dans sur le poste
    (self-install, cochée par défaut), câblage des agents Zed (`setup.mjs`),
    démarrage automatique (`service.mjs`), premier code d'appairage.
  - *Relais* : port, adresse d'écoute (`0.0.0.0` par défaut), certificat TLS
    optionnel, démarrage automatique.
- **Console de gestion** (`console.rs`, `console.html`) : ouverte depuis le
  menu (« Console de gestion… »). État du service en direct (threads live,
  clients connectés, URL, code d'appairage), bascule poste ↔ relais, case de
  démarrage automatique, fin du journal, vérification et application des mises
  à jour, installation sur le poste (si resté en portable), désinstallation,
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

## Cycle de vie de l'archive « app »

En layout archive (`zra-tray` à côté de `app/`), le tray gère trois opérations
désactivées en layout dépôt git :

1. **Installation sur le poste (self-install, `install.rs`)** : copie le
   binaire et `app/` dans `%LOCALAPPDATA%\Programs\zra` (Windows) ou
   `~/.local/share/zra` (Linux), déplace la config dans le dossier config
   utilisateur (`%APPDATA%\zra` / `~/.config/zra`), recâble les chemins absolus
   dans Zed et dans le démarrage automatique, pose le raccourci Menu Démarrer
   et la clé `HKCU\…\Uninstall\ZRA` sous Windows, puis relance l'instance
   installée. Décocher l'option à l'onboarding garde ZRA en **portable** (tout
   reste à côté de l'exécutable).
2. **Mises à jour (`update.rs`)** : canal stable unique (dernière release
   Forgejo, GitHub en repli). Vérification au démarrage et toutes les 24 h (si
   activée, défaut), ou bouton « Vérifier ». L'archive est téléchargée en
   arrière-plan dans `.zra/updates/` et appliquée à l'arrêt ou au clic sur
   « Installer et redémarrer » : `app/` est mis à jour en préservant le `.zra`
   jetable et la config utilisateur ; sous Windows l'exécutable vivant est
   renommé puis remplacé (nettoyé après sortie), sous Linux remplacé par `exec`
   en place (même PID).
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
| `config.rs` | découverte de la racine (dépôt, portable, installé), `tray.json`, séparation config / jetable |
| `supervisor.rs` | cycle de vie du sous-processus Node (daemon ou relais), adoption, journaux |
| `status.rs` | sonde HTTP `/status` (daemon) et TCP/HTTP (relais), lecture du code d'appairage |
| `orchestrate.rs` | exécution de `scripts/setup.mjs` et `scripts/service.mjs` en JSON |
| `onboarding.rs`, `onboarding.html` | serveur loopback et assistant de premier lancement |
| `console.rs`, `console.html` | serveur loopback et console de gestion |
| `install.rs` | self-install vers `%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra`, Menu Démarrer, clé HKCU |
| `update.rs` | vérification des releases (Forgejo/GitHub), téléchargement, extraction zip, remplacement du binaire |
| `uninstall.rs` | dé-câblage complet et suppression du dossier d'application (avec ou sans config utilisateur) |
| `relay_unit.rs` | unité `systemd --user` du relais, linger, reprise graphique à l'ouverture de session |
| `node.rs` | détection du binaire `node` (≥ 24) sur le poste |
| `i18n.rs` | détection de la locale système, macro `tr!`, injection du catalogue dans les pages HTML |

## Tests

```bash
cargo test --manifest-path zra-tray/Cargo.toml   # tests unitaires Rust (config, install, update, relay_unit, i18n…)
node --test zra-tray/test/*.test.mjs             # pages onboarding et console en jsdom (inclus dans npm test)
```
