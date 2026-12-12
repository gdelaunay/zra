<div align="center">

<img src="zra-client/icons/icon.svg" alt="ZRA" width="88" height="88" />

# ZRA — Zed Remote Agent

**Follow and drive [Zed](https://zed.dev)'s [ACP](https://agentclientprotocol.com) agent threads from your phone, across one or multiple machines.**

[![Release](https://img.shields.io/github/v/release/gdelaunay/zra?label=release&color=98971a)](https://forgejo.gdelaunay.fr/gdelaunay/zra/releases)
[![CI](https://forgejo.gdelaunay.fr/gdelaunay/zra/actions/workflows/ci.yml/badge.svg)](https://forgejo.gdelaunay.fr/gdelaunay/zra/actions)
[![Release workflow](https://forgejo.gdelaunay.fr/gdelaunay/zra/actions/workflows/release.yml/badge.svg)](https://forgejo.gdelaunay.fr/gdelaunay/zra/releases)
[![Node](https://img.shields.io/badge/node-%E2%89%A5%2024-b8bb26)](https://nodejs.org)
[![License: MIT](https://img.shields.io/badge/license-MIT-ebdbb2)](LICENSE)

[**Français**](https://forgejo.gdelaunay.fr/gdelaunay/zra/src/branch/main/README.md) · [**Download**](https://forgejo.gdelaunay.fr/gdelaunay/zra/releases) · [**Setup Guide**](docs/en/deploy.md) · [**Documentation**](docs/en/README.md) · [**Changelog**](https://forgejo.gdelaunay.fr/gdelaunay/zra/src/branch/main/CHANGELOG.en.md)

</div>

---

ZRA observes and injects directly into the ACP stream between Zed and the agent — no per-agent proprietary adapter, no recomputed diffs, and a **fail-open** relay that never blocks Zed. To create a session or reopen a closed thread, it drives the Zed window with the keyboard.

- **Live stream and history**: messages, thoughts, tool calls, diffs, terminals, plans, `/` commands and `@` mentions — UI modeled after Zed's agent panel (8 Zed themes, French/English).
- **Full control**: sending, message queue, interruption, mode and model selection, answering permissions and agent questions (`AskUserQuestion`), opening projects and threads, renaming and deleting.
- **All Zed ACP agents**: Claude, Codex, Gemini, Qwen, Pi, OpenCode, Goose, Kimi… npx agents go through the shim via their original entry: all their threads, old ones included, are drivable.
- **Multi-machine, direct or via relay**: instant switching between several machines over local Wi-Fi, through a VPN, or via `zra-relay` (a single HTTPS entry point on a homelab).
- **Keep-awake and notifications**: prevents the machine from sleeping during an agent turn (or for a chosen duration); turn-end sound (Zed's "tu-dum") and Web Push notifications.
    
<div align="center">

<img src="docs/assets/screenshots/machines.en.png" alt="Machines and projects" width="260" />
<img src="docs/assets/screenshots/demo.en.gif" alt="Demo: an agent turn driven from the phone" width="260" />
<img src="docs/assets/screenshots/pr.en.png" alt="Tests and PR description" width="260" />

</div>

## Installation

**Prerequisites**: [Zed](https://zed.dev) (native install — Flatpak/Snap not supported, see [`docs/en/limitations.md`](docs/en/limitations.md)), [Node.js](https://nodejs.org) ≥ 24. On Linux: `xdotool` (`sudo apt install xdotool`).

### From a release (recommended — Windows 11, Linux x64)

1. Download **`zra-<version>-<target>.exe`** (Windows) / **`zra-<version>-<target>`** (Linux) from the releases ([Forgejo](https://forgejo.gdelaunay.fr/gdelaunay/zra/releases) or [GitHub](https://github.com/gdelaunay/zra/releases)): the "app" archive is embedded in the binary — a single file, nothing to extract.
2. Launch the binary: it installs itself to its fixed location (`%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra`), then the onboarding wizard opens in the browser, wires Zed's agents, configures automatic startup, and shows the address and pairing code.
3. On your phone (same Wi-Fi): open the displayed address (`http://192.168.x.x:7777`) and enter the 6-digit code.

> No portable mode: the config lives in the user folder, the exe only installs and launches. Re-running a newer exe upgrades the installation (immediately when the tray isn't running, otherwise at its quit or from the console); same version, it just launches the installed instance. No bare "tray" binary either: a bare exe wouldn't find `app/`.

> **Relay mode (homelab)**: the same binary lets you pick **Relay** mode to serve the PWA over HTTPS and relay to all your machines by their private IP ([`docs/en/deploy.md`](docs/en/deploy.md) §4.1).

### From source (CLI)

```sh
git clone https://forgejo.gdelaunay.fr/gdelaunay/zra.git && cd zra   # no npm install needed
npm run build:client                 # builds the client (Rust + wasm-bindgen, see docs/en/client.md)
npm run setup install apply          # wires agents in Zed (+ xwayland --apply on Linux/Wayland)
npm run daemon                       # starts the daemon and prints the pairing code
npm run service -- install --apply   # optional: automatic startup at session login
```

Full setup guide (Windows firewall, Wayland, VPN, HTTPS relay, certificates, uninstall and troubleshooting): **[`docs/en/deploy.md`](docs/en/deploy.md)**. All CLI commands: **[`docs/en/README.md`](docs/en/README.md)**.

## Security and local data

- **A paired device means access to the machine**: its prompts make the agent run commands (within its permissions). Revoke a device from the `zra-tray` console or with `npm run pair -- revoke <id>`.
- **Mandatory pairing outside loopback**: single-use 6-digit code, locked after 10 failures; tokens stored hashed in `.zra/auth.json`.
- **Restricted network listening**: never `0.0.0.0`, never on a network marked "Public" by Windows (on Linux, restrict with `lanCidrs` in `zra.config.json`). Local HTTP traffic is plain text; away from home, use a VPN or `zra-relay` over HTTPS ([`docs/en/deploy.md`](docs/en/deploy.md) §3–4).
- **Zed keyboard control**: enabled by default (warned at startup, checks the foreground window). Can be disabled with `"zedControl": { "enabled": false }` in `zra.config.json` (disables the "+" and reopening closed threads).
- **On-disk footprint**: settings and paired devices in `%APPDATA%\zra` / `~/.config/zra`; installation in `%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra` (cloned repo: local `.zra/`); Zed backups in `.zra/backups/`; **every prompt sent from the phone** is logged in plain text in `.zra/injections.log` (rotated at 5 MB).

## Documentation

| Page | Content |
|---|---|
| **[`docs/en/README.md`](docs/en/README.md)** | **Full documentation index and CLI command cheat sheet** |
| [`docs/en/deploy.md`](docs/en/deploy.md) | Setup guide: installation, local network, HTTPS relay, VPN, service, troubleshooting |
| [`docs/en/architecture.md`](docs/en/architecture.md) | Architecture: components, data flows, security, disk locations, decisions |
| [`docs/en/tray.md`](docs/en/tray.md) | `zra-tray`: machine and relay modes, onboarding, management console, updates, self-install |
| [`docs/en/daemon.md`](docs/en/daemon.md) · [`shim.md`](docs/en/shim.md) · [`client.md`](docs/en/client.md) | Component sheets: role, internals, files, tests |
| [`docs/en/protocol.md`](docs/en/protocol.md) · [`acp.md`](docs/en/acp.md) · [`zed.md`](docs/en/zed.md) | Technical contracts: WebSocket protocol, ACP methods & agent compatibility, Zed 1.28.1 sources |
| [`docs/en/limitations.md`](docs/en/limitations.md) | Known limitations and trade-offs |

**Verified platforms**: Windows 11 and Linux (Ubuntu/GNOME/Wayland, Debian/KDE/X11, MX Linux/Xfce/X11), with Android.  
**License**: [MIT](LICENSE), except the `zra-gpui/` client under [GPL-3](zra-gpui/LICENSE) (third-party notices: [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)).

---

<sub>Developed with Qwen4-Max / Qwen3.8-Max / Qwen3.8-Flash in [Pi](https://github.com/badlogic/pi-mono), and Opus 5.5 in Claude Code.</sub>
