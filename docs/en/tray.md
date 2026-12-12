# zra-tray

Native Rust binary (Windows, Linux) that supervises ZRA, displays the
notification-area icon, and serves both the onboarding and the local management
console. Entry point of the standalone exe distributed in releases (embedded
"app" archive), optional in a git repository (`npm run tray`).

## Standalone exe (a single file per platform)

The release asset is a self-extracting exe: the tray binary with the "app"
archive appended to it (magic footer `ZRASTB01` + length, `standalone.rs` /
`scripts/ci-package-app.mjs`). No portable mode — the config must live in the
user folder and a bare exe wouldn't find `app/`: installing is the only
life, done by the stub:

1. an instance is already installed → launch it as-is — or **re-run =
   upgrade** when the embedded version is newer: it is posed as pending (same
   machinery as updates, `update.rs::pose_pending`) and applied immediately if
   no instance is alive (lock free), otherwise at tray quit or from the
   console;
2. otherwise → extract the archive **directly to the install location**
   (`install.rs::target`, zip root folder ignored), then launch the copy:
   it is installed by construction; the onboarding that follows configures it
   and adds the Start Menu shortcut + applications key.

There is no longer a bare "tray" asset in releases, and the
console has no "Install on this machine" button anymore: the "app layout,
not installed" state can no longer exist. Updates (5.4) download the
standalone exe and read its embedded archive. Compat: the staging zip
archive remains attached to releases (by the CI from 0.7.1 on; attached by
hand for 0.7.0) — the 0.6.0 updater still downloads that format; the exe
embeds the same zip (`scripts/extract-standalone-zip.mjs` serves as a
manual catch-up); to be removed once no 0.6.0 install survives.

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
  - *Machine*: Node and Zed detection, Zed agent wiring (`setup.mjs`),
    automatic startup (`service.mjs`) and Start Menu shortcut + installed
    applications key — the installation itself precedes: the standalone stub
    has already extracted the archive to the fixed location. First pairing code.
  - *Relay*: port, listen address (`0.0.0.0` by default), optional TLS
    certificate, automatic startup.
- **Management console** (`console.rs`, `console.html`): opened from the menu
  ("Management console…"). Live service status (live threads, connected
  clients, URL, pairing code), machine ↔ relay toggle, automatic startup
  checkbox, log tail, update check and install, uninstall, quit tray.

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

## Lifecycle of the application

In installed layout (`zra-tray` next to `app/`), the tray manages three
operations that are disabled in a git repository layout:

1. **Installation (standalone, `standalone.rs`)**: the standalone exe extracts
   its embedded archive directly to the fixed location —
   `%LOCALAPPDATA%\Programs\zra` (Windows) / `~/.local/share/zra` (Linux) —
   then launches the installed copy; the onboarding that follows configures
   it (mode, Node, Zed agents, automatic startup, TLS) and adds the Start Menu
   shortcut + `HKCU\…\Uninstall\ZRA` key on Windows. An already-installed
   instance is relaunched as-is: updates come through the release channel,
   not through re-downloading.
2. **Updates (`update.rs`)**: two channels, on the Forgejo releases (GitHub
   as fallback). **Stable** (default): the latest release without a suffix.
   **Dev** (box in the onboarding's advanced settings, or "Switch to the dev
   channel" button in the console): the highest semver version, `-dev.N` and
   `-rc.N` pre-releases included. Switching channel drops an
   already-downloaded version. Updates only go up; "Go back to the stable
   version" downloads the latest stable, even an older one, installed at the
   next restart. The CI marks suffixed tags as pre-releases, which
   `releases/latest` excludes. Checked at startup and every 24 h (when enabled,
   default), or via the "Check" button. The standalone exe of the version is
   downloaded in the background, its embedded archive extracted into
   `.zra/updates/`, then applied on quit or when clicking
   "Install and restart". The code in `app/` is replaced (`replace_app`): the
   shipped entries (old and new version) are moved to
   `.zra/updates/old-<timestamp>/`, then the new ones copied, then the old
   code deleted; a failure (locked file, copy) puts the install back.
   `.zra`, `zra.config.json`, files added by the user and the user config
   folder are not touched. On Windows the running executable is renamed then
   replaced (cleaned up after exit), on Linux replaced in place via `exec`
   (same PID).
3. **Uninstall (`uninstall.rs`)**: stops the service, removes automatic startup
   (`service.mjs uninstall` / relay unit), unwires Zed (`setup.mjs uninstall`),
   removes the Windows shortcut and registry key, and deletes the application
   folder. Two choices: **keep my settings**
   (default: preserves the user config folder — settings, paired devices,
   certificates) or **uninstall everything**.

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
| `config.rs` | root discovery (repo, installed), `tray.json`, config / disposable split |
| `supervisor.rs` | Node subprocess lifecycle (daemon or relay), adoption, logs |
| `status.rs` | HTTP `/status` (daemon) and TCP/HTTP (relay) probes, pairing code reader |
| `orchestrate.rs` | runs `scripts/setup.mjs` and `scripts/service.mjs` in JSON mode |
| `onboarding.rs`, `onboarding.html` | loopback server and first-launch wizard |
| `console.rs`, `console.html` | loopback server and management console |
| `install.rs` | install location, Start Menu shortcut, HKCU key (added at onboarding) |
| `standalone.rs` | self-extracting stub (footer, extraction to the install location, relaunch or redirect) |
| `update.rs` | release check (Forgejo/GitHub), standalone exe download, extraction, binary replacement |
| `uninstall.rs` | full unwiring and removal of the application folder (with or without user config) |
| `relay_unit.rs` | relay `systemd --user` unit, linger, graphical takeover at session login |
| `node.rs` | `node` binary (≥ 24) detection on the machine |
| `i18n.rs` | system locale detection, `tr!` macro, catalog injection into HTML pages |

## Tests

```bash
cargo test --manifest-path zra-tray/Cargo.toml   # Rust unit tests (config, install, update, relay_unit, i18n…)
node --test zra-tray/test/*.test.mjs             # onboarding and console pages in jsdom (included in npm test)
```
