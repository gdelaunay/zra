# ZRA — setup guide

The **phone ↔ machine** path, in order.

## Two modes: direct or with a relay

```
 direct (local network / VPN)             with the relay (homelab)
 phone ── Wi-Fi ──► machine               phone ── https ──► zra-relay ── ws ──► machine A
            http://192.168.1.20:7777                             └───────── ws ──► machine B
```

- **Direct (machine mode only)**: the machine's daemon listens on the **local
  network** (its private IPv4 addresses), in addition to loopback, and serves
  the PWA itself — page and WebSocket share the same origin. On the same Wi-Fi,
  the phone connects with a single address. Remotely, an "all traffic" VPN
  tunnel (WireGuard, Tailscale… §3.1) brings the phone onto that same network.
- **With the relay (machine mode + relay mode, §4.1)**: a server on the homelab
  runs `zra-relay`, serves the PWA over HTTPS, and relays to each machine by
  its private IP. A single HTTPS configuration — the relay's — and no VPN
  needed on the phone: adding a machine = typing its IP in the PWA.

The local network is treated as a trusted place, unless marked "Public" by
Windows: the daemon does not listen there (§1). **Every device still pairs
once** with a 6-digit code (§2) — including through the relay (end-to-end
pairing between the PWA and the machine).

---

## 1. Install and start the machine

Two equivalent paths (running the same steps under the hood):

- **With the standalone exe (recommended)**: download the release exe (a single
  file, embedded "app" archive) and launch it — it installs itself to its fixed
  location. On first launch, the onboarding wizard opens in the browser: choose
  **Machine** mode, confirm Zed agent wiring and automatic startup. The icon
  appears in the notification area and shows the machine's URL and pairing code
  (`docs/en/tray.md`).
- **From the git repository (CLI)**: scripts show a dry run by default and only
  write changes with `apply` / `--apply`. The client is built once (Rust
  toolchain from `zra-gpui/rust-toolchain.toml` and `wasm-bindgen`, see
  `docs/en/client.md`).
  ```bash
  npm run build:client                 # builds the client into zra-gpui/dist
  npm run setup install apply          # shims agents in Zed + keyboard shortcuts
  npm run daemon                       # listens on loopback + local network (+ tunnel)
  npm run daemon:dev                   # loopback only (development)
  ```

The daemon prints where it listens and the pairing code:

```
listening http://192.168.1.20:7777
local network: Wi-Fi (192.168.1.20)
pairing: 0 paired device(s) — code: npm run pair

  pairing code: 482 913
```

It tracks address changes (home Wi-Fi then office, renewed DHCP lease) without
restarting. To restrict listening to a specific subnet:
`"lanCidrs": ["192.168.1.0/24"]` in `zra.config.json`.

**Windows firewall and network profile**:
- On first launch, allow Node on **private networks** if prompted; otherwise,
  in an **administrator** PowerShell:
  ```powershell
  New-NetFirewallRule -DisplayName "ZRA daemon" -Direction Inbound -Protocol TCP -LocalPort 7777 -Profile Private,Domain -Action Allow
  ```
- Wi-Fi must be set to the **Private** profile (Settings › Network › Wi-Fi ›
  Properties). On a **Public** network, the daemon does not listen and warns at
  startup (WireGuard/Tailscale tunnel interfaces, which Windows always marks
  "Public", are still listened on).

**On Linux**:
- No Public/Private network profile: use `lanCidrs` in `zra.config.json` on a
  shared network.
- Keyboard control: install `xdotool` (`sudo apt install xdotool`). Under
  Wayland, force Zed under XWayland (§5.2).

**Check** — from the phone, on the same Wi-Fi:
`http://<machine's local IP>:7777` loads the PWA with "pairing required".

---

## 2. Pair the phone

Once per device. The PWA shows **"Enter the code"**. The 6-digit code is
available in the `zra-tray` menu or management console ("Copy pairing code"),
in the daemon terminal, or via the CLI:

```bash
npm run pair                 # shows the code and paired devices
npm run pair -- rotate       # generates a new code
npm run pair -- revoke <id>  # revokes a device (connection closed immediately)
```

- **Single use**: the PWA receives a token it keeps for subsequent connections.
- **Limits**: 5 attempts per minute per IP; locked after 10 failures across all
  devices (`npm run pair` or the tray console reopens it with a new code).
- **Loopback**: the machine itself (`localhost`) is exempt from pairing.
- **Through the relay (§4.1)**: the relay forwards frames without terminating
  pairing or reading traffic; each machine pairs end-to-end.

---

## 3. Connect the phone (one or multiple machines)

- **Direct**:
  1. Open `http://<machine's local IP>:7777`: the machine is added
     automatically. Enter the code (§2).
  2. Remotely: enable the VPN (§3.1), use the same address.
  3. Add another machine: Settings › Add a machine › its IP (port 7777 inferred
     over `http://`, 443 over `https://`), then pair it.
- **With the relay (§4.1)**: open the relay's HTTPS URL, then Settings › Add a
  machine › each machine's private IP (or `IP:port` if not 7777).

A laptop changing networks (home, office) changes its local IP: to keep a
single address everywhere, put it on a VPN (§3.1) and target its tunnel IP.

### 3.1 Machine outside the local network: VPN

The machine joins a VPN (WireGuard, Tailscale, ZeroTier…) and is targeted by
its **VPN IP**, which stays fixed on any network. The daemon automatically
listens on any tunnel interface detected on the machine (`listening
http://10.8.0.3:7777`).

- **Direct**: the phone joins the same VPN ("all traffic" tunnel or route to
  the VPN subnet).
- **With the relay**: only the homelab (running the relay) and the machines
  need to reach each other over LAN or VPN. The phone reaches the relay over
  HTTPS without a VPN.

**Common WireGuard (wg-easy) pitfalls**:
- Machine `AllowedIPs`: must include the VPN subnet (`10.8.0.0/24`) plus the
  relay/proxy subnet if outside the VPN, otherwise incoming packets are dropped
  despite a valid handshake.
- `PersistentKeepalive = 25` on the machine: required behind a router/NAT so
  the relay can initiate connections to the machine.
- Docker container in `bridge` mode: the homelab host must route to
  `10.8.0.0/24` (`ip route … via <container IP>`), or run wg-easy with
  `network_mode: host`. Test from the homelab: `curl http://10.8.0.3:7777/`
  must return HTML.

---

## 4. HTTPS (optional): install the PWA and Web Push

Over plain HTTP, everything works (live stream, sending, permissions, history)
except home-screen installation, offline mode, and Web Push notifications
(which require a secure `https://` + `wss://` context). Three setups:

### 4.1 The `zra-relay` relay (recommended with a homelab)

A lightweight server that serves the PWA **and** relays WebSockets:
`wss://<host>/to/<ip>[:<port>]/ws` → `ws://<ip>:<port>/ws` (port 7777 by
default). A single HTTPS configuration — its own. Machines stay on plain HTTP
over LAN or VPN with nothing extra to configure.

- **With `zra-tray`**: pick **Relay** mode at onboarding (or switch from the
  tray menu / management console).
- **Via CLI**:
  ```bash
  npm run relay               # listens on http://0.0.0.0:7777 — PWA + relay
  ```

Characteristics:
- **Literal private IPv4 addresses only** (RFC 1918 and CGNAT/WireGuard/Tailscale
  ranges): public IPs, DNS hostnames, or loopback are refused (403). It is not
  an open proxy.
- **Transparent pipe**: pairing remains end-to-end (§2); requests to machines
  are sent without an `Origin` header (no `allowedOrigins` needed on machines).
- **Independent**: if the relay stops, machines keep running and remain
  reachable directly.

**Two ways to enable HTTPS on the relay:**

1. **Behind the homelab's reverse proxy** (Caddy, Nginx Proxy Manager…): the
   relay speaks plain HTTP locally, the proxy holds the certificate.
   - Caddy:
     ```
     zra.example.com {
         reverse_proxy 127.0.0.1:7777
     }
     ```
   - Nginx Proxy Manager: Proxy Host `zra.example.com` →
     `http://127.0.0.1:7777`, **Websockets Support** enabled, SSL forced.
2. **Standalone (direct TLS)**: the relay loads its own certificate (§4.4,
   reloaded live on renewal) — via the `zra-tray` console or CLI:
   ```bash
   ZRA_RELAY_TLS_CERT=.zra/tls/zra.crt ZRA_RELAY_TLS_KEY=.zra/tls/zra.key npm run relay
   ```
   `ZRA_RELAY_PORT` and `ZRA_RELAY_HOST` change the port and listen address
   (7777 and `0.0.0.0` by default).

**Relay automatic startup (Linux)**:
- **With `zra-tray`**: check "Launch ZRA at session open" in the management
  console. The tray generates the `systemd --user` unit `zra-relay.service` and
  enables `loginctl enable-linger` (no sudo) so it starts at boot even without
  a graphical session (`docs/en/tray.md`).
- **Without tray (`npm run relay`)**: system systemd unit running
  `/usr/bin/node zra-relay/index.js` (`Restart=on-failure`).

**Exposing the relay** — up to the user, from most closed to most open:
- **LAN only** or **private VPN**: nothing exposed to the internet;
- **Proxy with access list**: IP filtering at the reverse proxy;
- **Public HTTPS**: the 6-digit pairing code (rate-limited and locked after 10
  failures) protects each machine. For deliberate use only. Traffic between the
  relay and machines over LAN/VPN remains plain `ws://`.

### 4.2 One reverse proxy per machine (alternative without relay)

The homelab serves the static client (`zra.example.com` → `zra-gpui/dist/` folder)
and defines **one subdomain per machine** (`zra-dell.example.com` →
`http://192.168.1.20:7777`, WebSockets + SSL enabled). On each machine, declare
the client origin in `zra.config.json`:

```jsonc
"allowedOrigins": ["https://zra.example.com"]
```

> **Do not run a public proxy on the machine itself** (`cloudflared`,
> `tailscale serve`, local Caddy to `127.0.0.1`) without care: ZRA detects
> `Forwarded` headers and requires pairing, but setting
> `"auth": { "exemptLoopback": false }` in `zra.config.json` is recommended.

### 4.3 Certificate directly on the daemon (alternative)

Create a DNS **A** record pointing to the machine's private IP
(`zra.example.com → 192.168.1.20`), obtain a Let's Encrypt certificate via
DNS-01 validation (§4.4) in `.zra/tls/`, and enable it in `zra.config.json`:

```jsonc
"tls": { "cert": ".zra/tls/zra.crt", "key": ".zra/tls/zra.key" }
```

The daemon reloads the certificate live on renewal. If your router blocks
public domains resolving to private IPs (*DNS rebinding protection*), allow the
domain in the router settings.

### 4.4 Obtaining a Let's Encrypt certificate (DNS-01)

Since Let's Encrypt cannot reach a private IP over HTTP, validation uses a DNS
TXT record at your domain's DNS provider (Cloudflare, OVH, Gandi, Infomaniak…).

- **Windows (`scripts/cert.ps1`, Posh-ACME, no admin)**:
  ```powershell
  Install-Module Posh-ACME -Scope CurrentUser
  pwsh scripts/cert.ps1 -Domain zra.example.com -Contact me@example.com -Plugin Cloudflare -PluginArgs @{ CFToken = (Read-Host -AsSecureString) }
  ```
  Schedule daily renewal:
  ```powershell
  schtasks /Create /TN "ZRA certificate" /SC DAILY /ST 12:00 /TR "pwsh -NoProfile -WindowStyle Hidden -File \"<repository>\scripts\cert.ps1\" -Renew"
  ```
- **Linux (`certbot` or `acme.sh`)**:
  ```bash
  certbot certonly --manual --preferred-challenges dns -d zra.example.com
  cp /etc/letsencrypt/live/zra.example.com/fullchain.pem .zra/tls/zra.crt
  cp /etc/letsencrypt/live/zra.example.com/privkey.pem .zra/tls/zra.key
  ```

---

## 5. Automatic startup and lifecycle

The service runs **at user level**, inside the interactive graphical session
(required to drive Zed with the keyboard), without privilege elevation.

- **With `zra-tray`**: check "Launch ZRA at session open" during onboarding or
  in the management console. The task launches `zra-tray`, which supervises the
  daemon (or relay) and shows the tray icon. Automatic updates, installation to
  `%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra`, and full uninstall are
  all managed from the console (`docs/en/tray.md`).
- **Via CLI (`scripts/service.mjs`)**:
  ```bash
  npm run service -- install --apply    # installs autostart (without --apply: dry run)
  npm run service -- start              # starts immediately
  npm run service                       # status: service, daemon, log tail
  npm run service -- logs               # prints .zra/logs/daemon.log
  npm run service -- stop | uninstall --apply
  ```
  If the `zra-tray` binary is present (`.zra/bin/` or `zra-tray/target/`), the
  service launches it; otherwise it uses the fallback launcher
  (`daemon-task.ps1` on Windows).

> **PowerShell policy (Windows)**: the keyboard script and fallback launcher
> invoke `powershell.exe -ExecutionPolicy Bypass`. This bypass only applies to
> the spawned process and does not change the machine or user policy.

### 5.1 Linux backends

`npm run service` automatically picks the backend based on the machine's init
system and captures `PATH` and the graphical environment (`DISPLAY`…):

| Machine | Backend | File |
|---|---|---|
| systemd is init (Debian, Ubuntu, Fedora, Arch) | `systemd --user` | `~/.config/systemd/user/zra-daemon.service` (restarted on crash; `loginctl enable-linger $USER` recommended) |
| systemd is not init (MX Linux and derivatives) | XDG autostart | `~/.config/autostart/zra-daemon.desktop` + `.zra/service/zra-daemon.sh` (active during the session) |

### 5.2 Linux under Wayland: XWayland for keyboard control

Under X11, `xdotool` works out of the box. Under Wayland, Zed must run under
XWayland (`WAYLAND_DISPLAY=` in its `.desktop`, backed up in `.zra/backups/`)
so `xdotool` can see its windows:

```bash
npm run setup -- xwayland            # shows the diff
npm run setup -- xwayland --apply    # applies (restart Zed afterwards)
```

---

## 6. Troubleshooting

| Symptom | Where to look |
|---|---|
| `… (zra)` agents fail in Zed or threads are not drivable | Folder moved or Node updated (stale absolute paths): re-run `npm run setup install apply` and `npm run service -- install --apply` (or repair from the tray console). A stale preload is fail-open (the agent starts without ZRA). |
| Page does not load locally | Same Wi-Fi? Windows **Private** network profile? Firewall rule (§1)? |
| Page does not load remotely | VPN active (§3.1)? With relay: can the homelab reach the machine (`curl http://<ip>:7777/`)? |
| Relay PWA does not load | Is the relay running (tray console or `npm run relay`)? Reverse proxy and certificate valid (§4.1, §4.4)? |
| "Address refused by the relay" | Public IP, hostname, or loopback: the relay only accepts literal private IPv4 addresses (§4.1). Put the remote machine on the homelab's VPN (§3.1). |
| "The relay answers but not the machine" | Daemon stopped on the machine, machine firewall (§1), or missing VPN `PersistentKeepalive` (§3.1). |
| "Pairing required" loop | Token revoked or `.zra/auth.json` reset: enter a new code (§2). |
| "Wrong code" | Code changed (single use) or pairing locked after 10 failures: generate a new code from the tray console or `npm run pair`. |
| "Machine unreachable" | Check status in the tray or with `npm run service` and `.zra/logs/daemon.log`. |
| Zed not found at setup | Native install required (Flatpak/Snap not supported → set `zedDb`/`zedSettings` in `zra.config.json`, see `docs/en/limitations.md`). |
| WebSocket refused (403) | Log: "origin … not allowed" → add the origin to `allowedOrigins` (§4.2). With `zra-relay`, nothing to declare. |
| No PWA install prompt | Page served over `http://`: configure HTTPS via the relay or a certificate (§4). |
