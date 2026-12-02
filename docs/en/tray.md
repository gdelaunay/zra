# zra-tray

Native Rust binary (Windows, Linux) that supervises ZRA, displays the
notification-area icon, and serves both the onboarding and the local management
console. Entry point of the ready-to-use archive ("app"), optional in a git
repository (`npm run tray` or binary downloaded into `.zra/bin/` by
`npm run setup`).

## Two modes: machine and relay

The mode is chosen on first launch (onboarding) and can be switched at any time
from the tray menu or the management console (`.zra/tray.json`):

| Mode | Role | Supervised process |
|---|---|---|
| **Machine** (`poste`) | Computer where Zed runs | `zra-daemon/index.js` (`--log .zra/logs/daemon.log`) |
| **Relay** (`relais`) | Local network / homelab server | `zra-relay/index.js` (listen address, port and TLS passed via environment variables) |

In both modes:

- **Supervision** (`supervisor.rs`): launched with the absolute Node path
  recorded at onboarding, clean stop then kill, automatic restart with backoff
  on crash. If a daemon or relay is already answering on the port at startup,
  the tray **adopts** it and polls its status without killing it on exit.
- **Headless** (`--headless`, or automatic on Linux without `DISPLAY` or
  `WAYLAND_DISPLAY`): supervision and the local console run without a tray icon
  (headless homelab). The console URL is written to the log.
- **Single instance**: `.zra/tray.lock` lock file. Relaunching the executable
  during onboarding reopens the page in the browser.

## Onboarding and management console

A **loopback-only** HTTP server (`127.0.0.1`, OS-assigned port) serves two
local pages with no external dependency (light/dark Gruvbox tokens):

- **Onboarding** (`onboarding.rs`, `onboarding.html`): opens on first launch
  (as long as `.zra/tray.json` does not exist). Mode selection:
  - *Machine*: Node and Zed detection, installation on the machine
    (self-install, checked by default), Zed agent wiring (`setup.mjs`),
    automatic startup (`service.mjs`), first pairing code.
  - *Relay*: port, listen address (`0.0.0.0` by default), optional TLS
    certificate, automatic startup.
- **Management console** (`console.rs`, `console.html`): opened from the menu
  ("Management console…"). Live service status (live threads, connected
  clients, URL, pairing code), machine ↔ relay toggle, automatic startup
  checkbox, log tail, update check and install, installation on the machine (if
  kept portable), uninstall, quit tray.

## Tray icon menu

The icon follows the Windows taskbar light/dark theme (`SystemUsesLightTheme`,
polled every 5 s; dark variant on Linux).

- Status header (`Machine — online (2 live)` or `Relay — :7777`)
- **Open ZRA** (opens the local PWA in the browser)
- **Management console…**
- **Copy URL** / **Copy pairing code** (machine mode; on Linux, the X11/Wayland
  clipboard thread stays alive until replaced)
- **Open logs** (`.zra/logs/`)
- **Restart** / **Switch to Relay / Machine mode** / **Quit**

## Lifecycle of the "app" archive

In archive layout (`zra-tray` next to `app/`), the tray manages three
operations that are disabled in a git repository layout:

1. **Install on the machine (self-install, `install.rs`)**: copies the binary
   and `app/` to `%LOCALAPPDATA%\Programs\zra` (Windows) or
   `~/.local/share/zra` (Linux), moves the config to the user config folder
   (`%APPDATA%\zra` / `~/.config/zra`), rewires absolute paths in Zed and
   autostart, adds the Start Menu shortcut and the `HKCU\…\Uninstall\ZRA` key
   on Windows, then relaunches the installed instance. Unchecking the option at
   onboarding keeps ZRA **portable** (everything stays next to the executable).
2. **Updates (`update.rs`)**: single stable channel (latest Forgejo release,
   GitHub as fallback). Checked at startup and every 24 h (when enabled,
   default), or via the "Check" button. The archive is downloaded in the
   background into `.zra/updates/` and applied on quit or when clicking
   "Install and restart": `app/` is updated while preserving the disposable
   `.zra` and user config; on Windows the running executable is renamed then
   replaced (cleaned up after exit), on Linux replaced in place via `exec`
   (same PID).
3. **Uninstall (`uninstall.rs`)**: stops the service, removes automatic startup
   (`service.mjs uninstall` / relay unit), unwires Zed (`setup.mjs uninstall`),
   removes the Windows shortcut and registry key, and deletes the application
   folder. Two choices: **keep my settings** (default: preserves the user
   config folder — settings, paired devices, certificates) or **uninstall
   everything**.

## Automatic startup of the relay on Linux (`relay_unit.rs`)

In machine mode, automatic startup delegates to `scripts/service.mjs` (Windows
scheduled task, `systemd --user` or XDG autostart). In relay mode on Linux with
systemd, the tray installs its own user unit
`~/.config/systemd/user/zra-relay.service` and enables `loginctl enable-linger`
(no sudo) so the relay starts at boot even without an open session. A companion
XDG autostart entry (`zra-relay-login.desktop`) restarts the unit with the
graphical environment at session login so the tray icon appears. Switching
between machine and relay modes migrates the active unit automatically.

## Language (i18n)

Same mechanism as the daemon and the PWA: French reference strings in the code
(`tr!` in Rust, `tr` and `data-i18n` in HTML pages), English catalog embedded
at compile time (`zra-tray/i18n/en.json`), language selected via `ZRA_LANG` or
the system locale (`i18n.rs`). Checked by `scripts/i18n-test.mjs`.

## Files (`zra-tray/src/`)

The Windows exe's file icon (Explorer, Start menu shortcut) is a Win32
resource embedded at compile time by `build.rs` (crate `winresource`,
Windows only) from `zra-tray.ico` — generated by `scripts/gen-icons.mjs`,
distinct from the tray icon set at runtime.

| File | Role |
|---|---|
| `main.rs` | `tao` event loop, `tray-icon` icon and menu, single-instance lock, clipboard |
| `config.rs` | root discovery (repo, portable, installed), `tray.json`, config / disposable split |
| `supervisor.rs` | Node subprocess lifecycle (daemon or relay), adoption, logs |
| `status.rs` | HTTP `/status` (daemon) and TCP/HTTP (relay) probes, pairing code reader |
| `orchestrate.rs` | runs `scripts/setup.mjs` and `scripts/service.mjs` in JSON mode |
| `onboarding.rs`, `onboarding.html` | loopback server and first-launch wizard |
| `console.rs`, `console.html` | loopback server and management console |
| `install.rs` | self-install to `%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra`, Start Menu, HKCU key |
| `update.rs` | release check (Forgejo/GitHub), download, zip extraction, binary replacement |
| `uninstall.rs` | full unwiring and removal of the application folder (with or without user config) |
| `relay_unit.rs` | relay `systemd --user` unit, linger, graphical takeover at session login |
| `node.rs` | `node` binary (≥ 24) detection on the machine |
| `i18n.rs` | system locale detection, `tr!` macro, catalog injection into HTML pages |

## Tests

```bash
cargo test --manifest-path zra-tray/Cargo.toml   # Rust unit tests (config, install, update, relay_unit, i18n…)
node --test zra-tray/test/*.test.mjs             # onboarding and console pages in jsdom (included in npm test)
```
