# ZRA — mise en service

Le chemin **téléphone ↔ poste**, dans l'ordre.

## Deux modes : en direct ou avec relais

```
 en direct (réseau local / VPN)           avec relais (homelab)
 téléphone ── Wi-Fi ──► poste             téléphone ── https ──► zra-relay ── ws ──► poste A
            http://192.168.1.20:7777                             └────────── ws ──► poste B
```

- **En direct (mode poste seul)** : le daemon du poste écoute le **réseau
  local** (ses IPv4 privées), en plus de la loopback, et sert lui-même la PWA —
  page et WebSocket ont la même origine. Sur le même Wi-Fi, le téléphone s'y
  connecte avec une seule adresse. À distance, un tunnel VPN « tout le trafic »
  (WireGuard, Tailscale… §3.1) fait arriver le téléphone sur ce même réseau.
- **Avec relais (mode poste + mode relais, §4.1)** : un serveur sur le homelab
  fait tourner `zra-relay`, sert la PWA en HTTPS et relaie vers chaque poste par
  son IP privée. Une seule config HTTPS — celle du relais — et aucun VPN requis
  sur le téléphone : ajouter un poste = saisir son IP dans la PWA.

Le réseau local est tenu pour un lieu de confiance, sauf s'il est marqué
« Public » sous Windows : le daemon n'y écoute pas (§1). **Chaque appareil
s'appaire tout de même une fois** avec un code à 6 chiffres (§2) — y compris à
travers le relais (appairage de bout en bout entre la PWA et le poste).

---

## 1. Installer et lancer le poste

Deux voies équivalentes (elles exécutent les mêmes étapes sous le capot) :

- **Avec l'exe standalone (recommandé)** : télécharger l'exe de la release
  (un seul fichier, archive « app » embarquée) et le lancer — il s'installe à
  son emplacement fixe. Au premier lancement, l'assistant s'ouvre dans le
  navigateur : choisir le mode **Poste**, valider le câblage des agents Zed et
  le démarrage automatique. L'icône apparaît dans la zone de notification et
  affiche l'URL du poste ainsi que le code d'appairage (`docs/fr/tray.md`).
- **Depuis le dépôt git (CLI)** : les scripts affichent ce qui serait fait par
  défaut et n'agissent qu'avec `apply` / `--apply`. Le client se compile une
  fois (toolchain Rust de `zra-gpui/rust-toolchain.toml` et `wasm-bindgen`,
  voir `docs/fr/client.md`).
  ```bash
  npm run build:client                 # compile le client dans zra-gpui/dist
  npm run setup install apply          # shime les agents dans Zed + raccourcis clavier
  npm run daemon                       # écoute loopback + réseau local (+ tunnel)
  npm run daemon:dev                   # loopback seule (développement)
  ```

Le daemon affiche où il écoute et le code d'appairage :

```
écoute http://192.168.1.20:7777
réseau local : Wi-Fi (192.168.1.20)
appairage : 0 appareil(s) appairé(s) — code : npm run pair

  code d'appairage : 482 913
```

Il suit les changements d'adresse (Wi-Fi maison puis bureau, bail DHCP) sans
redémarrer. Pour restreindre l'écoute à un sous-réseau précis :
`"lanCidrs": ["192.168.1.0/24"]` dans `zra.config.json`.

**Pare-feu et réseau Windows** :
- Au premier lancement, autoriser Node sur les **réseaux privés** si Windows le
  demande ; sinon, en PowerShell **administrateur** :
  ```powershell
  New-NetFirewallRule -DisplayName "ZRA daemon" -Direction Inbound -Protocol TCP -LocalPort 7777 -Profile Private,Domain -Action Allow
  ```
- Le Wi-Fi doit être en profil **Privé** (Paramètres › Réseau › Wi-Fi ›
  Propriétés). Sur un réseau **Public**, le daemon n'écoute pas et le signale au
  démarrage (les interfaces de tunnel WireGuard/Tailscale, marquées « Public »
  par Windows, restent écoutées).

**Sous Linux** :
- Pas de profil réseau Public/Privé : utiliser `lanCidrs` dans `zra.config.json`
  sur un réseau partagé.
- Pilotage clavier : installer `xdotool` (`sudo apt install xdotool`). Sous
  Wayland, forcer Zed sous XWayland (§5.2).

**Vérification** — depuis le téléphone, sur le même Wi-Fi :
`http://<IP locale du poste>:7777` affiche la PWA avec « appairage requis ».

---

## 2. Appairer le téléphone

Une fois par appareil. La PWA affiche **« Saisir le code »**. Le code à
6 chiffres se lit dans le menu ou la console de `zra-tray` (« Copier le code
d'appairage »), sur le terminal du daemon, ou en CLI :

```bash
npm run pair                 # affiche le code et les appareils appairés
npm run pair -- rotate       # génère un nouveau code
npm run pair -- revoke <id>  # révoque un appareil (connexion coupée immédiatement)
```

- **Usage unique** : la PWA reçoit un jeton qu'elle conserve pour les
  connexions suivantes.
- **Limites** : 5 essais par minute par IP ; verrouillage après 10 échecs tous
  appareils confondus (`npm run pair` ou la console du tray rouvre avec un
  nouveau code).
- **Loopback** : le poste lui-même (`localhost`) est dispensé d'appairage.
- **Via le relais (§4.1)** : le relais transporte les trames sans terminer
  l'appairage ni lire les échanges ; chaque poste s'appaire de bout en bout.

---

## 3. Connecter le téléphone (un ou plusieurs postes)

- **En direct** :
  1. Ouvrir `http://<IP locale du poste>:7777` : le poste s'ajoute tout seul.
     Saisir le code (§2).
  2. À distance : activer le VPN (§3.1), même adresse.
  3. Ajouter un autre poste : Réglages › Ajouter un poste › son IP (port 7777
     déduit en `http://`, 443 en `https://`), puis l'appairer.
- **Avec le relais (§4.1)** : ouvrir l'URL HTTPS du relais, puis Réglages ›
  Ajouter un poste › l'IP privée de chaque poste (ou `IP:port` si différent de
  7777).

Un portable qui change de réseau (maison, bureau) change d'IP locale : pour
garder une seule adresse partout, le mettre sur un VPN (§3.1) et viser son IP
de tunnel.

### 3.1 Poste hors du réseau local : VPN

Le poste rejoint un VPN (WireGuard, Tailscale, ZeroTier…) et on le vise par son
**IP VPN**, fixe quel que soit son réseau. Le daemon écoute toute interface de
tunnel détectée sur le poste (`écoute http://10.8.0.3:7777`).

- **En direct** : le téléphone rejoint le même VPN (tunnel « tout le trafic »
  ou route vers le sous-réseau VPN).
- **Avec relais** : seul le homelab (où tourne le relais) et les postes doivent
  se voir sur le LAN ou le VPN. Le téléphone joint le relais en HTTPS, sans VPN.

**Pièges courants avec WireGuard (wg-easy)** :
- `AllowedIPs` du poste : doit inclure le sous-réseau VPN (`10.8.0.0/24`) et
  celui du relais/proxy s'il est hors VPN, sinon les paquets entrants sont
  rejetés malgré un handshake valide.
- `PersistentKeepalive = 25` sur le poste : indispensable derrière une box/NAT
  pour que le relais puisse ouvrir la connexion vers le poste.
- Conteneur Docker en `bridge` : l'hôte du homelab doit savoir router vers
  `10.8.0.0/24` (`ip route … via <IP conteneur>`), ou passer wg-easy en
  `network_mode: host`. Vérifier depuis le homelab :
  `curl http://10.8.0.3:7777/` doit renvoyer du HTML.

---

## 4. HTTPS (facultatif) : installer la PWA et Web Push

En HTTP, tout fonctionne (flux live, envoi, permissions, historique) sauf
l'installation sur l'écran d'accueil, le mode hors ligne et les notifications
Web Push (qui exigent un contexte sécurisé `https://` + `wss://`). Trois
montages possibles :

### 4.1 Le relais `zra-relay` (recommandé avec un homelab)

Un serveur léger qui sert la PWA **et** relaie les WebSockets :
`wss://<hôte>/to/<ip>[:<port>]/ws` → `ws://<ip>:<port>/ws` (port 7777 par
défaut). Une seule configuration HTTPS — la sienne. Les postes restent en HTTP
sur le LAN ou le VPN, sans rien configurer de plus.

- **Avec `zra-tray`** : choisir le mode **Relais** à l'onboarding (ou basculer
  depuis le menu / la console de gestion).
- **En CLI** :
  ```bash
  npm run relay               # écoute http://0.0.0.0:7777 — PWA + relais
  ```

Caractéristiques :
- **IPv4 privées littérales uniquement** (RFC 1918 et plages de tunnel
  CGNAT/WireGuard/Tailscale) : IP publique, nom DNS ou loopback sont refusés
  (403). Ce n'est pas un proxy ouvert.
- **Pipe transparent** : l'appairage reste de bout en bout (§2) ; la requête
  vers le poste part sans en-tête `Origin` (aucun `allowedOrigins` à déclarer
  sur les postes).
- **Indépendant** : si le relais est arrêté, les postes continuent de tourner
  et restent joignables en direct.

**Deux façons d'activer HTTPS sur le relais :**

1. **Derrière le reverse proxy du homelab** (Caddy, Nginx Proxy Manager…) : le
   relais écoute en HTTP local, le proxy porte le certificat.
   - Caddy :
     ```
     zra.exemple.fr {
         reverse_proxy 127.0.0.1:7777
     }
     ```
   - Nginx Proxy Manager : Proxy Host `zra.exemple.fr` →
     `http://127.0.0.1:7777`, **Websockets Support** activé, SSL forcé.
2. **Autonome (TLS direct)** : le relais charge son propre certificat (§4.4,
   relu à chaud au renouvellement) — via la console de `zra-tray` ou en CLI :
   ```bash
   ZRA_RELAY_TLS_CERT=.zra/tls/zra.crt ZRA_RELAY_TLS_KEY=.zra/tls/zra.key npm run relay
   ```
   `ZRA_RELAY_PORT` et `ZRA_RELAY_HOST` changent le port et l'adresse d'écoute
   (7777 et `0.0.0.0` par défaut).

**Démarrage automatique du relais (Linux)** :
- **Avec `zra-tray`** : cocher « Lancer ZRA à l'ouverture de session » dans la
  console de gestion. Le tray génère l'unité `systemd --user`
  `zra-relay.service` et active `loginctl enable-linger` (sans sudo) pour
  démarrer dès le boot même sans session graphique (`docs/fr/tray.md`).
- **Sans tray (`npm run relay`)** : unité systemd système pointant sur
  `/usr/bin/node zra-relay/index.js` (`Restart=on-failure`).

**Exposition du relais** — au choix de l'utilisateur, du plus fermé au plus
ouvert :
- **LAN seul** ou **VPN privé** : rien n'est exposé sur internet ;
- **Proxy avec liste d'accès** : filtrage par IP sur le reverse proxy ;
- **HTTPS public** : le code d'appairage à 6 chiffres (rate-limité et
  verrouillé après 10 échecs) protège chaque poste. À réserver aux usages
  assumés. Le trajet relais ↔ poste sur le LAN/VPN reste en `ws://`.

### 4.2 Un reverse proxy par poste (alternative sans relais)

Le homelab sert le client statique (`zra.exemple.fr` → dossier `zra-gpui/dist/`) et
déclare **un sous-domaine par poste** (`zra-dell.exemple.fr` →
`http://192.168.1.20:7777`, WebSockets + SSL activés). Sur chaque poste,
déclarer l'origine du client dans `zra.config.json` :

```jsonc
"allowedOrigins": ["https://zra.exemple.fr"]
```

> **Ne pas poser un proxy public sur le poste lui-même** (`cloudflared`,
> `tailscale serve`, Caddy local vers `127.0.0.1`) sans précaution : ZRA
> détecte les en-têtes `Forwarded` et exige l'appairage, mais il est recommandé
> d'ajouter `"auth": { "exemptLoopback": false }` dans `zra.config.json`.

### 4.3 Certificat directement sur le daemon (alternative)

Créer un enregistrement DNS **A** vers l'IP privée du poste
(`zra.exemple.fr → 192.168.1.20`), obtenir un certificat Let's Encrypt par
validation DNS-01 (§4.4) dans `.zra/tls/`, et l'activer dans `zra.config.json` :

```jsonc
"tls": { "cert": ".zra/tls/zra.crt", "key": ".zra/tls/zra.key" }
```

Le daemon relit le certificat à chaud au renouvellement. Si la box bloque les
domaines publics résolvant vers une IP privée (*DNS rebinding protection*),
autoriser le domaine dans la box.

### 4.4 Obtenir un certificat Let's Encrypt (DNS-01)

Let's Encrypt ne pouvant pas joindre une IP privée en HTTP, la validation passe
par un enregistrement DNS TXT chez l'hébergeur du domaine (Cloudflare, OVH,
Gandi, Infomaniak…).

- **Windows (`scripts/cert.ps1`, Posh-ACME, sans admin)** :
  ```powershell
  Install-Module Posh-ACME -Scope CurrentUser
  pwsh scripts/cert.ps1 -Domain zra.exemple.fr -Contact moi@exemple.fr -Plugin Cloudflare -PluginArgs @{ CFToken = (Read-Host -AsSecureString) }
  ```
  Planifier le renouvellement quotidien :
  ```powershell
  schtasks /Create /TN "ZRA certificat" /SC DAILY /ST 12:00 /TR "pwsh -NoProfile -WindowStyle Hidden -File \"<dépôt>\scripts\cert.ps1\" -Renew"
  ```
- **Linux (`certbot` ou `acme.sh`)** :
  ```bash
  certbot certonly --manual --preferred-challenges dns -d zra.exemple.fr
  cp /etc/letsencrypt/live/zra.exemple.fr/fullchain.pem .zra/tls/zra.crt
  cp /etc/letsencrypt/live/zra.exemple.fr/privkey.pem .zra/tls/zra.key
  ```

---

## 5. Démarrage automatique et cycle de vie

Le service tourne **au niveau de l'utilisateur**, dans la session graphique
interactive (requise pour piloter Zed au clavier), sans élévation de
privilèges.

- **Avec `zra-tray`** : case « Lancer ZRA à l'ouverture de session » à
  l'onboarding ou dans la console de gestion. La tâche lance `zra-tray`, qui
  supervise le daemon (ou le relais) et affiche l'icône. Les mises à jour
  automatiques, l'installation dans `%LOCALAPPDATA%\Programs\zra` /
  `~/.local/share/zra` et la désinstallation complète se pilotent depuis la
  console (`docs/fr/tray.md`).
- **En CLI (`scripts/service.mjs`)** :
  ```bash
  npm run service -- install --apply    # installe le démarrage automatique (sans --apply : simulation)
  npm run service -- start              # démarre immédiatement
  npm run service                       # état : service, daemon, fin du journal
  npm run service -- logs               # affiche .zra/logs/daemon.log
  npm run service -- stop | uninstall --apply
  ```
  Si le binaire `zra-tray` est présent (`.zra/bin/` ou `zra-tray/target/`), le
  service le lance ; sinon il utilise le lanceur de repli (`daemon-task.ps1`
  sous Windows).

> **Politique PowerShell (Windows)** : le script clavier et le lanceur de repli
> invoquent `powershell.exe -ExecutionPolicy Bypass`. Ce contournement est
> limité au processus lancé et ne modifie pas la politique de la machine.

### 5.1 Backends Linux

`npm run service` sélectionne automatiquement le backend selon l'init de la
machine et capture le `PATH` ainsi que l'environnement graphique (`DISPLAY`…) :

| Machine | Backend | Fichier |
|---|---|---|
| systemd est l'init (Debian, Ubuntu, Fedora, Arch) | `systemd --user` | `~/.config/systemd/user/zra-daemon.service` (relancé sur crash ; `loginctl enable-linger $USER` recommandé) |
| systemd n'est pas l'init (MX Linux et dérivés) | autostart XDG | `~/.config/autostart/zra-daemon.desktop` + `.zra/service/zra-daemon.sh` (actif pendant la session) |

### 5.2 Linux sous Wayland : XWayland pour le clavier

Sous X11, `xdotool` fonctionne directement. Sous Wayland, Zed doit tourner sous
XWayland (`WAYLAND_DISPLAY=` dans son `.desktop`, sauvegardé dans
`.zra/backups/`) pour que `xdotool` voie ses fenêtres :

```bash
npm run setup -- xwayland            # affiche le diff
npm run setup -- xwayland --apply    # applique (redémarrer Zed ensuite)
```

---

## 6. Dépannage

| Symptôme | Où regarder |
|---|---|
| Agents `… (zra)` en échec dans Zed ou threads non pilotables | Dépôt déplacé ou Node mis à jour (chemins absolus périmés) : relancer `npm run setup install apply` et `npm run service -- install --apply` (ou réparer depuis la console du tray). Un preload périmé est fail-open (l'agent démarre sans ZRA). |
| La page ne charge pas en local | Même Wi-Fi ? Profil réseau Windows **Privé** ? Règle de pare-feu (§1) ? |
| La page ne charge pas à distance | VPN actif (§3.1) ? Avec relais : le homelab joint-il le poste (`curl http://<ip>:7777/`) ? |
| La PWA du relais ne charge pas | Le relais tourne-t-il (console du tray ou `npm run relay`) ? Reverse proxy et certificat valides (§4.1, §4.4) ? |
| « Adresse refusée par le relais » | IP publique, nom d'hôte ou loopback : le relais n'accepte que des IPv4 privées littérales (§4.1). Mettre le poste distant sur le VPN du homelab (§3.1). |
| « Le relais répond mais pas le poste » | Daemon arrêté sur le poste, pare-feu du poste (§1), ou `PersistentKeepalive` VPN manquant (§3.1). |
| « Appairage requis » en boucle | Jeton révoqué ou `.zra/auth.json` réinitialisé : ressaisir un code (§2). |
| « Code incorrect » | Le code a changé (usage unique) ou appairage verrouillé après 10 échecs : générer un nouveau code depuis la console du tray ou `npm run pair`. |
| « Poste injoignable » | Vérifier l'état dans le tray ou avec `npm run service` et `.zra/logs/daemon.log`. |
| Zed introuvable au setup | Installation native requise (Flatpak/Snap non supportés → renseigner `zedDb`/`zedSettings` dans `zra.config.json`, voir `docs/fr/limitations.md`). |
| WebSocket refusé (403) | Journal : « origine … non autorisée » → ajouter l'origine dans `allowedOrigins` (§4.2). Avec `zra-relay`, rien à déclarer. |
| Pas d'installation PWA proposée | Page servie en `http://` : configurer HTTPS via le relais ou un certificat (§4). |
