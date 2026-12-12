# Documentation ZRA

[English](../en/README.md)

Index de la documentation technique et des commandes de ZRA.

## Pages

| Page | Contenu |
|---|---|
| [`deploy.md`](deploy.md) | Mise en service : installation (exe standalone ou CLI), réseau local, relais HTTPS, VPN, démarrage automatique, dépannage |
| [`architecture.md`](architecture.md) | Vue d'ensemble : composants, modes poste et relais, échanges, flux de données, emplacements sur disque, fragilités et décisions |
| [`tray.md`](tray.md) | `zra-tray` : binaire natif, modes poste et relais, onboarding, console de gestion, mises à jour, self-install et désinstallation |
| [`daemon.md`](daemon.md) | `zra-daemon` : serveur du poste, index des threads, canal `/shim`, pilotage clavier de Zed |
| [`shim.md`](shim.md) | `zra-shim` : proxy stdio ACP, preload des agents npx, entrées binaires, variables d'environnement |
| [`client.md`](client.md) | Clients : `zra-gpui` (GPUI wasm, en cours) et `zra-client` (PWA de référence), mock, ossature de l'interface, thèmes, icônes, Web Push |
| [`protocol.md`](protocol.md) | Contrat WebSocket entre le client et le daemon (messages, séquences, invariants) |
| [`acp.md`](acp.md) | Fiches ACP : méthodes v1 utilisées par ZRA et Zed, matrice de compatibilité des agents |
| [`zed.md`](zed.md) | Correspondance avec Zed 1.28.1 : base SQLite, fichiers, clavier, ACP, audit de l'interface |
| [`limitations.md`](limitations.md) | Ce qui n'est pas supporté, pourquoi, et pistes si le besoin apparaît |

Fichiers de travail à la racine (en français) : `ROADMAP.md` et `ISSUES.md`. Références d'interface et de conception : `reference/`.

## Commandes CLI (dépôt git / développement)

Avec l'archive distribuée, tout se pilote depuis `zra-tray` (onboarding et console de gestion). Depuis un clone git :

```sh
# Installation dans Zed et service
npm run setup                        # état : entrées Zed, agents, daemon
npm run setup install apply          # shime les agents de Zed + raccourcis « nouveau thread »
npm run setup -- xwayland --apply    # Linux/Wayland : force Zed sous XWayland pour xdotool
npm run setup -- uninstall --apply   # retire ZRA de Zed (env, entrées … (zra), raccourcis)
npm run service -- install --apply   # démarrage automatique (start, stop, status, logs, uninstall)

# Lancement manuel
npm run daemon                       # daemon du poste (loopback + réseau local + tunnel)
npm run daemon:dev                   # daemon en loopback seule
npm run relay                        # relais homelab (PWA + relais vers les postes par IP)
npm run tray                         # compile et lance zra-tray (cargo run)

# Appairage et diagnostic
npm run pair                         # code d'appairage et appareils appairés (rotate, revoke <id>)
npm run zed -- probe | recipes | try <recette> [--apply]   # mise au point du pilotage clavier
npm run probe:agent <agent>          # poignée de main ACP avec un agent à travers le shim

# Développement et tests
npm run build:client [-- --dev]      # compile le client GPUI (zra-gpui/dist), --dev : profil rapide
npm run mock                         # deux daemons bouchons (:7777 et :7778) pour tester le client sans Zed
npm test                             # suite complète (daemon, shim, PWA, relais, tray, i18n) — npm install requis pour jsdom
```

Configuration : copier `zra.config.example.json` (anglais : `zra.config.example.en.json`) en `zra.config.json` (dossier config utilisateur en layout installé, racine sinon).
