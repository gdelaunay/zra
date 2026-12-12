# ZRA Documentation

[Français](../fr/README.md)

Index of ZRA's technical documentation and CLI commands.

## Pages

| Page | Content |
|---|---|
| [`deploy.md`](deploy.md) | Setup guide: installation (standalone exe or CLI), local network, HTTPS relay, VPN, automatic startup, troubleshooting |
| [`architecture.md`](architecture.md) | Overview: components, machine and relay modes, exchanges, data flows, disk locations, weak spots and decisions |
| [`tray.md`](tray.md) | `zra-tray`: native binary, machine and relay modes, onboarding, management console, updates, self-install and uninstall |
| [`daemon.md`](daemon.md) | `zra-daemon`: machine server, thread index, `/shim` channel, Zed keyboard control |
| [`shim.md`](shim.md) | `zra-shim`: stdio ACP proxy, npx agent preload, binary entries, environment variables |
| [`client.md`](client.md) | Clients: `zra-gpui` (GPUI wasm, in progress) and `zra-client` (reference PWA), mock, interface layout, themes, icons, Web Push |
| [`protocol.md`](protocol.md) | WebSocket contract between the client and the daemon (messages, sequences, invariants) |
| [`acp.md`](acp.md) | ACP sheets: v1 methods used by ZRA and Zed, agent compatibility matrix |
| [`zed.md`](zed.md) | Mapping to Zed 1.28.1: SQLite database, files, keyboard, ACP, interface audit |
| [`limitations.md`](limitations.md) | What is not supported, why, and leads if the need arises |

Working files at the root (in French): `ROADMAP.md` and `ISSUES.md`. UI and design references: `reference/`.

## CLI commands (git repository / development)

With the distributed archive, everything is driven from `zra-tray` (onboarding and management console). From a git clone:

```sh
# Zed wiring and service
npm run setup                        # status: Zed entries, agents, daemon
npm run setup install apply          # shims Zed's agents + "new thread" shortcuts
npm run setup -- xwayland --apply    # Linux/Wayland: forces Zed under XWayland for xdotool
npm run setup -- uninstall --apply   # removes ZRA from Zed (env, … (zra) entries, shortcuts)
npm run service -- install --apply   # automatic startup (start, stop, status, logs, uninstall)

# Manual run
npm run daemon                       # machine daemon (loopback + local network + tunnel)
npm run daemon:dev                   # loopback-only daemon
npm run relay                        # homelab relay (PWA + relay to machines by IP)
npm run tray                         # builds and runs zra-tray (cargo run)

# Pairing and diagnostics
npm run pair                         # pairing code and paired devices (rotate, revoke <id>)
npm run zed -- probe | recipes | try <recipe> [--apply]   # keyboard control tuning
npm run probe:agent <agent>          # ACP handshake with an agent through the shim

# Development and tests
npm run build:client [-- --dev]      # builds the GPUI client (zra-gpui/dist), --dev: fast profile
npm run mock                         # two stub daemons (:7777 and :7778) to test the client without Zed
npm test                             # full suite (daemon, shim, PWA, relay, tray, i18n) — npm install required for jsdom
```

Configuration: copy `zra.config.example.en.json` (French: `zra.config.example.json`) to `zra.config.json` (user config folder in installed layout, root otherwise).
