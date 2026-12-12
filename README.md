<div align="center">

<img src="zra-client/icons/icon.svg" alt="ZRA" width="88" height="88" />

# ZRA — Zed Remote Agent

**Suivre et piloter depuis un téléphone les threads d'agents [ACP](https://agentclientprotocol.com) de [Zed](https://zed.dev), sur un ou plusieurs postes.**

[![Release](https://img.shields.io/github/v/release/gdelaunay/zra?label=release&color=98971a)](https://forgejo.gdelaunay.fr/gdelaunay/zra/releases)
[![CI](https://forgejo.gdelaunay.fr/gdelaunay/zra/actions/workflows/ci.yml/badge.svg)](https://forgejo.gdelaunay.fr/gdelaunay/zra/actions)
[![Release workflow](https://forgejo.gdelaunay.fr/gdelaunay/zra/actions/workflows/release.yml/badge.svg)](https://forgejo.gdelaunay.fr/gdelaunay/zra/releases)
[![Node](https://img.shields.io/badge/node-%E2%89%A5%2024-b8bb26)](https://nodejs.org)
[![License: MIT](https://img.shields.io/badge/license-MIT-ebdbb2)](LICENSE)

[**English**](https://forgejo.gdelaunay.fr/gdelaunay/zra/src/branch/main/README.en.md) · [**Télécharger**](https://forgejo.gdelaunay.fr/gdelaunay/zra/releases) · [**Mise en service**](docs/fr/deploy.md) · [**Documentation**](docs/fr/README.md) · [**Changelog**](https://forgejo.gdelaunay.fr/gdelaunay/zra/src/branch/main/CHANGELOG.md)

</div>

---

ZRA observe et injecte directement dans le flux ACP entre Zed et l'agent — aucun adaptateur propriétaire par agent, aucun diff recalculé, relais **fail-open** qui ne bloque jamais Zed. Pour créer une session ou rouvrir un thread fermé, il pilote la fenêtre Zed au clavier.

- **Fil en direct et historique** : messages, réflexions, appels d'outils, diffs, terminaux, plans, commandes `/` et mentions `@` — interface calquée sur le panneau agent de Zed (8 thèmes Zed, français/anglais).
- **Contrôle complet** : envoi, file d'attente, interruption, choix du mode et du modèle, réponses aux permissions et aux questions de l'agent (`AskUserQuestion`), ouverture de projet et de thread, renommage et suppression.
- **Tous les agents ACP de Zed** : Claude, Codex, Gemini, Qwen, Pi, OpenCode, Goose, Kimi… Les agents npx passent par le shim via leur entrée d'origine : tous leurs threads, anciens compris, sont pilotables.
- **Multi-postes, en direct ou via relais** : bascule instantanée entre plusieurs machines, sur le Wi-Fi local, à travers un VPN ou via `zra-relay` (point d'entrée HTTPS unique sur un homelab).
- **Garde éveillé et notifications** : empêche le poste de se mettre en veille pendant un tour d'agent (ou pour une durée choisie) ; son de fin de tour (« tu-dum » de Zed) et notifications Web Push.
    
<div align="center">

<img src="docs/assets/screenshots/machines.png" alt="Postes et projets" width="260" />
<img src="docs/assets/screenshots/demo.gif" alt="Démo : un tour d’agent piloté depuis le téléphone" width="260" />
<img src="docs/assets/screenshots/pr.png" alt="Tests et description de PR" width="260" />

</div>

## Installation

**Prérequis** : [Zed](https://zed.dev) (installation native — Flatpak/Snap non supportés, voir [`docs/fr/limitations.md`](docs/fr/limitations.md)), [Node.js](https://nodejs.org) ≥ 24. Sous Linux : `xdotool` (`sudo apt install xdotool`).

### Depuis une release (recommandé — Windows 11, Linux x64)

1. Télécharger **`zra-<version>-<cible>.exe`** (Windows) / **`zra-<version>-<cible>`** (Linux) depuis les releases ([Forgejo](https://forgejo.gdelaunay.fr/gdelaunay/zra/releases) ou [GitHub](https://github.com/gdelaunay/zra/releases)) : l'archive « app » est embarquée dans le binaire, un seul fichier, rien à extraire.
2. Lancer le binaire : il s'installe à son emplacement fixe (`%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra`), puis l'assistant s'ouvre dans le navigateur, câble les agents de Zed, configure le démarrage automatique et affiche l'adresse ainsi que le code d'appairage.
3. Sur le téléphone (même Wi-Fi) : ouvrir l'adresse affichée (`http://192.168.x.x:7777`) et saisir le code à 6 chiffres.

> Pas de mode portable : la config vit dans le dossier utilisateur, l'exe ne fait qu'installer et lancer. Relancer l'exe d'une version plus récente met l'installation à jour (immédiatement si le tray ne tourne pas, sinon à son arrêt ou depuis la console) ; même version, il lance l'installée. Pas de binaire « tray seul » non plus : l'exe nu ne trouverait pas `app/`.

> **Mode Relais (homelab)** : le même binaire permet de choisir le mode **Relais** pour servir la PWA en HTTPS et relayer vers tous vos postes par leur IP privée ([`docs/fr/deploy.md`](docs/fr/deploy.md) §4.1).

### Depuis les sources (CLI)

```sh
git clone https://forgejo.gdelaunay.fr/gdelaunay/zra.git && cd zra   # aucun npm install requis
npm run build:client                 # compile le client (Rust + wasm-bindgen, voir docs/fr/client.md)
npm run setup install apply          # câble les agents dans Zed (+ xwayland --apply sous Linux/Wayland)
npm run daemon                       # démarre le daemon et affiche le code d'appairage
npm run service -- install --apply   # optionnel : démarrage automatique à l'ouverture de session
```

Mise en service complète (pare-feu Windows, Wayland, VPN, relais HTTPS, certificats, désinstallation et dépannage) : **[`docs/fr/deploy.md`](docs/fr/deploy.md)**. Toutes les commandes CLI : **[`docs/fr/README.md`](docs/fr/README.md)**.

## Sécurité et données locales

- **Un appareil appairé vaut un accès au poste** : ses prompts font exécuter des commandes à l'agent (dans la limite de ses permissions). Révoquer un appareil : console de `zra-tray` ou `npm run pair -- revoke <id>`.
- **Appairage obligatoire hors loopback** : code à 6 chiffres à usage unique, verrouillé après 10 échecs ; jetons stockés hachés dans `.zra/auth.json`.
- **Écoute réseau restreinte** : jamais `0.0.0.0`, jamais sur un réseau marqué « Public » par Windows (sous Linux, restreindre avec `lanCidrs` dans `zra.config.json`). En HTTP local le trafic est en clair ; hors du réseau local, utiliser un VPN ou `zra-relay` en HTTPS ([`docs/fr/deploy.md`](docs/fr/deploy.md) §3–4).
- **Pilotage clavier de Zed** : activé par défaut (averti au démarrage, vérifie la fenêtre au premier plan). Désactivable avec `"zedControl": { "enabled": false }` dans `zra.config.json` (désactive le « + » et la réouverture des threads fermés).
- **Traces sur disque** : réglages et appareils appairés dans `%APPDATA%\zra` / `~/.config/zra` ; installation dans `%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra` (dépôt cloné : `.zra/` local) ; sauvegardes de Zed dans `.zra/backups/` ; **chaque prompt envoyé depuis le mobile** est journalisé en clair dans `.zra/injections.log` (rotation à 5 Mo).

## Documentation

| Page | Contenu |
|---|---|
| **[`docs/fr/README.md`](docs/fr/README.md)** | **Index complet de la documentation et aide-mémoire des commandes CLI** |
| [`docs/fr/deploy.md`](docs/fr/deploy.md) | Mise en service : installation, réseau local, relais HTTPS, VPN, service, dépannage |
| [`docs/fr/architecture.md`](docs/fr/architecture.md) | Architecture : composants, flux de données, sécurité, emplacements sur disque, décisions |
| [`docs/fr/tray.md`](docs/fr/tray.md) | `zra-tray` : modes poste et relais, onboarding, console de gestion, mises à jour, self-install |
| [`docs/fr/daemon.md`](docs/fr/daemon.md) · [`shim.md`](docs/fr/shim.md) · [`client.md`](docs/fr/client.md) | Fiches par composant : rôle, fonctionnement, fichiers, tests |
| [`docs/fr/protocol.md`](docs/fr/protocol.md) · [`acp.md`](docs/fr/acp.md) · [`zed.md`](docs/fr/zed.md) | Contrats techniques : protocole WebSocket, méthodes ACP et compatibilité agents, sources Zed 1.28.1 |
| [`docs/fr/limitations.md`](docs/fr/limitations.md) | Limitations connues et choix assumés |

**Plateformes vérifiées** : Windows 11 et Linux (Ubuntu/GNOME/Wayland, Debian/KDE/X11, MX Linux/Xfce/X11), avec Android.  
**Licence** : [MIT](LICENSE), sauf le client `zra-gpui/` sous [GPL-3](zra-gpui/LICENSE) (contenus tiers : [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)).

---

<sub>Développé avec Qwen4-Max / Qwen3.8-Max / Qwen3.8-Flash dans [Pi](https://github.com/badlogic/pi-mono), et Opus 5.5 dans Claude Code.</sub>
