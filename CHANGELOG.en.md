# Changelog

[Français](https://forgejo.gdelaunay.fr/gdelaunay/zra/src/branch/main/CHANGELOG.md)

## v0.7.2 — 2026-12-12 — Dev channel and clean installation replacement (`ee4386a`)

- **Dev channel**: besides the stable channel (default), the tray can follow test versions (`1.0.0-dev.N`, `1.0.0-rc.N`), compared as semver. Checkbox in the onboarding's advanced settings, "Switch to the dev channel" button in the console, with a warning confirmation. The CI publishes suffixed tags as pre-releases, which stable installs don't see.
- **Back to stable**: "Go back to the stable version" button in the console. The latest stable is downloaded, even when older than the test version, then installed at the next restart. Automatic updates still only go up.
- **Clean replacement of `app/`**: on update, the shipped code is replaced instead of copied over, so files removed by the new version go away. The old code is first moved aside: a locked file or a failed copy puts the install back. `.zra`, `zra.config.json`, files added by the user and the user config folder are not touched. The exe and `app/` are applied together.

## v0.7.1 — 2026-12-06 — Executable bit in zip extractions (Linux) (`4bc109f`)

- **Executable bit lost during zip extraction (Linux)**: extraction didn't restore Unix modes — the extracted binary lost its `+x`, killing updates (rename then `exec` failing with EACCES, tray dead after "Apply and restart") as well as fresh standalone installs. Extraction now restores the mode carried by the archive, and `0755` is forced at every point that places the binary (pending apply, stub install and re-run upgrade).
- **Compat zip on the 0.7.0 release**: the staging zip archive (Windows, Linux) attached by hand — the 0.6.0 updater still downloads that format; the standalone exe alone doesn't help it. Extracted from the published exe (`scripts/extract-standalone-zip.mjs`, `ZRASTB01` footer). Update 0.6.0 → 0.7.0 validated for real on Windows (check → download → pending → apply on restart); on Linux, the extracted binary lost its executable bit (bug fixed above — recovery: `chmod +x ~/.local/share/zra/zra-tray`). From 0.7.1 on, the CI attaches the zip automatically (compat asset, to be removed once no 0.6.0 install survives).

## v0.7.0 — 2026-12-06 — Standalone exe, single installation (`2273e51`)

- **Standalone exe**: a single file per platform in releases — the tray binary with the "app" archive embedded (magic footer `ZRASTB01`), assembled by the CI (`ci-package-app.mjs`). Launched as-is, the stub **installs**: the archive is extracted directly to the fixed location (`%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra`) and the installed copy is launched; if an instance is already installed, it is launched as-is — or **re-run = upgrade** when the embedded version is newer (pending posed — same machinery as updates — applied immediately if no instance is alive, otherwise at quit or from the console).
- **End of portable mode**: the notion disappears along with the self-contained exe. The onboarding's "Install on this machine" checkbox (replaced by an "Installed on this machine" info line) and the console's "Install on this machine" button are removed — installation precedes onboarding by construction, and the "app layout, not installed" state can no longer exist.
- **A single asset per platform**: no more zip archive or bare tray binary in releases — the bare exe couldn't find `app/` ("ZRA root not found"). Updates (5.4) download the standalone exe and read its embedded archive; `npm run setup` no longer offers to download the binary (feature removed, `tray-download.mjs` dropped).

## v0.6.0 — 2026-11-28 — Native tray and distribution (`697a5c1`)

- **`zra-tray/`**: native Rust binary (Windows, Linux) with two modes — **machine** (supervises `zra-daemon`) and **relay** (supervises `zra-relay`), switchable from the menu or the console. Notification-area icon adapted to the theme (light/dark on Windows, SNI/XEmbed on Linux) or automatic `--headless` mode without a graphical session.
- **Onboarding and management console** (loopback HTTP server, light/dark Gruvbox, bilingual fr/en via `zra-tray/i18n/en.json`): first-launch wizard (Node/Zed detection, agent wiring, autostart, pairing code, or relay listen/TLS setup); management console opened from the menu (live status, machine ↔ relay switch with autostart migration, logs, updates, uninstall).
- **Distribution, installation and updates**:
  - **Self-install**: "Install on this machine" option at onboarding (or portable mode) — copies to `%LOCALAPPDATA%\Programs\zra` / `~/.local/share/zra`, rewires absolute paths, adds the Start Menu shortcut and the `HKCU\…\Uninstall\ZRA` key.
  - **Two-location config**: in installed layout, settings (`zra.config.json`, `tray.json`) and precious data (pairing, push subscriptions, TLS certificates, keep-awake, `thread-ops`) live in `%APPDATA%\zra` / `~/.config/zra` and survive updates; disposable data (logs, `injections.log`, `records/`, lock, `updates/`) stays in the install `.zra`.
  - **Auto-update and CI**: release checks (Forgejo, GitHub as fallback), background download and replacement on quit or restart; single CI workflow building and publishing Windows/Linux x64 archives to both forges; `npm run setup -- install --apply` offers to download the prebuilt binary.
  - **Uninstall**: stops the service, removes automatic startup (including the `zra-relay.service` `systemd --user` unit + linger on Linux), unwires Zed and removes the application folder, with a choice between "keep my settings" and "uninstall everything".
- **Keep awake**: prevents the machine from automatically sleeping during an agent turn, plus an explicit per-machine toggle (1 h / 4 h / 12 h / until turned off) persisted on the daemon side (`.zra/keep-awake.json`); resident helper (`keep-awake.ps1` / `systemd-inhibit`) automatically released if the daemon dies; coffee indicator + TTL countdown on the machine row.
- **PWA interface and protocol**:
  - Settings windows (global and per-machine) and modals (confirmations with severity, new project, pairing) redesigned after Zed (`settings_ui`, `ui_prompt`) in place of bottom sheets.
  - Thread creation screen (`#/new/<machine>`) modeled after Zed: centered pulsing label while opening, "Failed to Launch" callout with a Retry button on `new_thread_failed`.
  - Real generation duration: turn start dated by the shim when `session/prompt` is sent (`turnSince` in `thread_state`).
  - Mid-turn auto-scroll: only stops on a confirmed user gesture (wheel, touch, keyboard, scrollbar), never on a re-render or block collapse.
  - Implicit machine detected via the `GET /zra-daemon` marker on any port/address; relay extended with an optional per-machine port (`/to/<ip>:<port>/ws`).

## v0.5.4 — 2026-11-21 — HTTPS relay (`5d9583e`)

- `zra-relay/`: optional Node package, no build — serves the PWA and relays `wss://<host>/to/<ip>/ws` → `ws://<ip>:7777/ws`, transparent byte-by-byte pipe (pairing, ping/pong, end-to-end closes); private IPv4 only (RFC 1918 + CGNAT), public/hostname/loopback/link-local refused; request to the machine without `Origin` → nothing to configure on the machines
- HTTPS, two forms: homelab proxy in front (NPM/Caddy, relay in local HTTP) or standalone (`ZRA_RELAY_TLS_CERT`/`KEY`, DNS-01 cert, hot reload, expiry logged); a single HTTPS config, one more machine = its IP
- Client: auto-detection at boot (`GET /zra-relay` marker); relay mode = type an IP, route `/to/<ip>` on the origin, title = alias or IP, subtitle `ws://IP:7777`; adapted diagnostics (502 machine off, 403 address refused, relay unreachable); served elsewhere: direct mode unchanged
- UI: awaiting permission → warning icon in the header (instead of the pulsing dot); “Raw input/output” blocks kept for unhandled events only
- Simplification: `scripts/wireguard.mjs`, QR lib and Tailscale track removed; `deploy.md` rewritten (relay recommended, exposure and security left to the user), architecture/client/README/config examples bilingual; hermetic launcher tests (`ZRA_SHIMMED` leak from the dev shell)
- Real-world validation: LAN pairing through NPM (HTTPS → relay → daemon), public IP 403, relay stopped → daemon independent, relay logs silent; `npm test` green, full i18n (550 daemon texts, 251 client)

## v0.5.3 — 2026-11-21 — Every thread through the shim (`3aff3ff`)

- The original entry of npx agents (`claude-acp`, `pi-acp`, `qwen-code`…) goes through the shim: it stays `registry` — Zed keeps installation and updates — and its `env` carries a node preload (`NODE_OPTIONS --import data:`, percent-encoded) that launches the shim before the agent's code. Every thread, old ones included, becomes drivable: no more lock (`not_zra_thread`) or two families of agents; the `… (zra)` entries of npx agents are removed at install (confirmation)
- Fail-open all the way: ZRA deleted without uninstall, the dynamic import fails, the `catch` swallows it, the agent starts as-is; daemon absent or crashed, the relay continues; repository moved, silent preload (`setup status` reports it). The user's `NODE_OPTIONS` is kept, Zed's `npm install` is unaffected
- Launcher (`zra-shim/launcher.mjs`): spawns the shim around Zed's command, stdio inherit, exit code forwarded, `NODE_OPTIONS` removed from the forwarded env (no cascade to the agent or its node subprocesses), `ZRA_SHIMMED` guard, file-only log
- Surgical env editing (`upsertAgentServerEnv`, `removeAgentServerEnv`): only the env slice changes, the rest of the file stays byte for byte; uninstall restores the original entries' env and removes an entry reduced to `{"type":"registry"}`; binary agents unchanged (`… (zra)` entry alongside, `NODE_OPTIONS` has no effect on a binary)
- Command resolution without the preload or `ZRA_*` (`withoutZraEnv`): the daemon replaying a closed thread and the shim launch the agent without re-preload; shimmed registry entry recognized (`isPreloadEntry`), `wraps` set for the PWA
- Tests: launcher in real processes (real chain, fail-open with launcher/shim absent, double preload, no cascade), byte-identical install→uninstall round-trip, resolution and detection; issue noted: agent errors (`error.data` detail lost, legacy rendering vs Zed's "An Error Happened" callout)
- Doc: `zed.md` lines verified in v1.28.1 (`settings_env` applied last, registry panel Install/Remove), `shim.md` (both cases, launcher), `architecture.md`, `deploy.md`, `limitations.md` (threads of binaries created outside ZRA), README — bilingual

## v0.5.2 — 2026-11-21 — Composer: `/` commands, `@` mentions (`0224107`)

- `/` commands: fuzzy completion menu anchored to the caret (stable ↑↓ navigation, closes on space), description aside, argument hint via the shim; validation on send with an error callout; Escape hides the menu until the next input
- Contenteditable composer: textarea facade, atomic mention chips; the `/` menu and `@` mentions live in the same editor
- `@` mentions: project files and folders, fuzzy menu capped at 100, daemon listing (git, 20,000 cap, 30 s cache); ACP resource/resource_link blocks with a realpath guard, shim in blocks, replay rendering (claude); local echo reconciled, no more phantom duplicate
- Selectable file icon set (default, vendored Colored Zed Dark/Light): `FileIcons::get_icon` port, associations generated from Zed (`npm run file-icons`), setting in the Theme section
- Duplicate windows fixed: always `zed --classic` (MatchExact in 1.28.1); `newWindow` plumbing removed
- UI: 6 px auto-hiding scrollbar with animated fade (Blink), status dot faded under actions, top bar opens global settings + dedicated history reload button, magnifier for read tool calls, thinking blocks aligned at 20 px, 28 px icon-button hitboxes, 6 px bar spacing, no relative time in the top bar
- Docs: Zed/ACP composer sheets, design (`reference/conception-composer.md`), gallery section 14 — bilingual

## v0.5.1 — 2026-11-20 — Threads: rename, delete, push (`1f97b67`)

- Rename and delete over ACP (`session/set_title`, `session/delete`, unstable), gated by the agent's capabilities: the shim issues them for a live thread, a disposable client otherwise — without reopening Zed, never writing to its database (persisted tombstones, agent title overlaid until Zed catches up, `thread-ops.js`)
- Thread list: actions on hover on desktop, on long press on mobile — pencil, error-tinted stop, trash, fade like Zed; inline rename (Enter/Escape), delete with confirmation; buttons hidden when the agent cannot do it
- Agent page: the title is an editable input with no appearance change, the whole title selected on click, size fitted to the text; selection in Zed's light accent blue
- Turn-end push notifications (dependency-free Web Push: VAPID ES256, aes128gcm encryption), only when no connected client is watching the thread; "Notifications (turn end)" setting in the PWA, notification click → the thread
- Docs: ACP sheets (`docs/en/acp.md`), protocol (new messages, gating), client, daemon — bilingual

## v0.5 — 2026-11-20 — Matching Zed's agent panel (`3903bd9`)

- Thread transcript copied from Zed 1.28.1's panel: plain text without bubbles, tool calls as a line or a card, diff without gutter, terminal card (directory, duration, failure), permission inside its own tool call card, plan above the composer, callouts, Zed's braille spinner for the running turn
- Composer and bars: context gauge as a ring, mode and model selectors, “+” present but disabled, bottom bar shared by both screens with Zed's exact icons, thread list as indented rows with worktree bullet
- Free heights as in Zed: reflections (default “auto”), terminal output and raw inputs/outputs with no ceiling
- Themes: eight themes, tokens widened (135), default One dark/light following the browser, first manual choice frozen; language (auto/fr/en) and text size settings
- Zed's fonts embedded: IBM Plex Sans and Lilex (OFL 1.1)
- ACP registry agent icons: the daemon reads Zed's cache
- Behaviours: transcript follow cut at the first gesture and resumed at the bottom, no streaming cursor in the transcript, send disabled on an empty field, thread filter persisted, user messages not editable (ACP agents cannot truncate the transcript)
- MIT licence: `LICENSE` file, mention in both READMEs
- Docs: visual references of Zed's UI (`reference/zed-ui/agent-panel`, `reference/zed-ui/threads-sidebar`, `reference/zed-ui/bottom-bar`), ACP v1 specification read-only (`_upstream/acp`), design sheets (`reference/`)

## v0.4 — 2026-11-19 — Audit, security, Zed conformance (`bd6ca86`)

- Security: markdown XSS fixed, loopback channels, unpaired connections capped, lockable pairing, public networks excluded (network profiles reread each turn)
- Hardening: log rotation, offline queue, shim safety net, explicit Wayland, CI
- Mobile connection: readable diagnosis during retries (machine unreachable, proxy without machine, 403 refusal), delayed reconnection on network recovery, backoff preserved across automatic wakes
- Aligned with Zed 1.28.1: thread index, agent launch (focus returned to the editor), stable/preview/nightly/dev channels; closed threads replayed as Zed launches them (capabilities, project environment), terminal output included
- Shim: resumed and closed sessions tracked, mode and options synced with Zed, permission settled on mobile withdrawn from Zed; agent questions (elicitation) answered from the mobile, as in Zed
- Thread view as in Zed: `session/update`, terminal output, default expansion; permission in its tool call's card, plan above the composer; Stop pauses the queue, "send now"
- Thread list as in Zed's sidebar: turn in progress, pending permission, unread end, sorting, dates and names, empty title as in Zed; sidebar projects and order, the others under "Recent projects"
- French and English: daemon, shim, script and PWA messages; bilingual docs grouped in `docs/`
- Setup: entries named after Zed's registry; licence and `THIRD_PARTY_NOTICES.md`

## v0.3 — 2026-10-19 — Linux port & regression tests (`e752972`)

- Full Linux port: Ubuntu 24.04/GNOME/Wayland (porting machine), Debian 13/KDE/X11, MX Linux 23/Xfce/X11 checked for real
- Unified platform detection, Zed/ZRA paths per OS
- Service backends: systemd --user, XDG autostart
- Keyboard control via xdotool (X11 & XWayland)
- Regression test campaign (764 tests passing)
- Fixed ghost shims (FIN listened to, liveness probe)

## v0.2 — 2026-09-28 — HTTPS & remote access (`ab9d00e`)

- Round 3 validated: HTTPS behind a reverse proxy, port 443 by default
- Remote access via VPN (WireGuard)
- Device pairing on the local network
- Automated deployment (scheduled task, hot TLS reload, on-disk log)
- Compatibility: Node 24, Windows PowerShell 5.1, works anywhere install
- Reliable streaming (mobile desync fixed, backoff + handshake timeout)
- Threads grouped by project, read-only lock, auto-scroll on send
- Clean permissions, visual hierarchy machine/project/thread

## v0.1 — 2026-09-22 — Multi-agent client (`b8e577a`)

- Daemon / shim / client architecture in place
- ZRA protocol, thread index, ACP plumbing
- Installation in Zed, keyboard control
- Threads grouped by project
- Smooth streaming (steady reveal, only the last block repainted)
- Stackable overlays, generic agent settings
