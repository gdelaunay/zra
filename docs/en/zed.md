# ZRA — mapping to Zed

What ZRA depends on in Zed, and where to check it in its sources. Used for the conformance audit against the agent panel and to follow Zed's changes.

## Reference

- **Reference version: Zed 1.28.1** (stable, commit `e8bc16a`). The paths on this page are relative to the Zed repository and hold for this version.
- Read-only sources in `_upstream/zed` (ignored by git, never shipped). Setup:

  ```sh
  git clone --depth 1 --branch v1.28.1 https://github.com/zed-industries/zed.git _upstream/zed
  ```

- **ACP specification**: ZRA speaks **ACP v1**. Zed 1.28.1 depends on the crate `agent-client-protocol-schema` 1.15.1, cut at tag `v1.15.1` of the specification repository — the same commit as JSON Schema `schema-v1.29.1` and as the draft `schema-v2.0.0-alpha.13`. Read-only documentation and schemas in `_upstream/acp` (ignored by git, 8 MB). Setup (Git Bash; under PowerShell, `curl.exe`):

  ```sh
  mkdir -p _upstream/acp && curl -sL https://github.com/agentclientprotocol/agent-client-protocol/archive/refs/tags/v1.15.1.tar.gz | tar -xz --strip-components=1 -C _upstream/acp --exclude='*/assets/*'
  ```

  ZRA uses no ACP SDK: the JSON-RPC is hand-rolled (`zra-shim/framing.js`), so these pages are the reference, not a dependency.
- Pages that matter for ZRA, under `_upstream/acp`: `schema/v1/meta.json` (the method table), `schema/v1/schema.json` (the exact shapes), `docs/protocol/v1/` — `session-setup`, `prompt-turn`, `tool-calls`, `elicitation`, `terminals`, `cancellation`, `slash-commands`, `session-modes`, `session-config-options` — and `docs/protocol/v2/` + `schema/v2/` for the v2 draft.
- Version installed on the machine: `(Get-Item "$env:LOCALAPPDATA\Programs\Zed\Zed.exe").VersionInfo.ProductVersion` on Windows, `zed --version` on Linux.

## Basic facts

- **Thread index**: `sidebar_threads` table in `db/0-<channel>/db.sqlite` (`0-stable` for stable Zed), opened read-only (WAL file, Zed writes in parallel). For an ACP agent, Zed only keeps metadata there: the content belongs to the agent, hence `session/load` as the only way to the history. `threads/threads.db` is the old native agent, ignored.
- **Agents**: Zed launches the agent as a subprocess and talks JSON-RPC to it over stdio. Registry agents (`"type": "registry"`) have no command in `settings.json`: Zed installs them under `external_agents/registry`, where `agent-commands.js` finds them without downloading anything.
- **Window**: Zed draws its own interface (GPUI), its UI Automation tree is empty. Hence keyboard control.

| | Windows | Linux |
|---|---|---|
| Thread index | `%LOCALAPPDATA%\Zed\db\0-<channel>\db.sqlite` | `~/.local/share/zed/db/0-<channel>/db.sqlite` |
| `settings.json`, `keymap.json` | `%APPDATA%\Zed\` | `~/.config/zed/` |
| Installed agents | `%LOCALAPPDATA%\Zed\external_agents\registry` | `~/.local/share/zed/external_agents/registry` |
| Process | `zed.exe` | `zed-editor` |

## Mapping

### Zed data and files

| ZRA | ZRA side | Zed side |
|---|---|---|
| Thread title: `title` = `AcpThread::title()` (`session_info.title`, otherwise a provisional title taken from the first message **sent from Zed**); `title_override` (renamed in the UI) wins. Copied to the database on every event that touches metadata — a `session_info_update` from anywhere is enough | `zra-daemon/thread-ops.js`; the shim emits that `session_info_update` when the agent does not name its session (`showTitle`, `set_title_local`) | `crates/acp_thread/src/acp_thread.rs`: `title`, `update_session_info`, `set_provisional_title`; `crates/agent_ui/src/conversation_view.rs`: `affects_thread_metadata`; `crates/agent_ui/src/thread_metadata_store.rs`: `save_thread`, `set_title_override`, `ThreadMetadata::title`; `conversation_view/thread_view.rs`: `apply_renamed_title` |
| Thread index: required columns `thread_id`, `session_id`, `agent_id`, `title`, `updated_at`; optional `created_at`, `folder_paths`, `folder_paths_order`, `archived`, `interacted_at`, `title_override`, `remote_connection`, `main_worktree_paths(_order)` | `zra-daemon/threads-index.js` | `crates/agent_ui/src/thread_metadata_store.rs`: `ThreadMetadataDb::MIGRATIONS` (schema), `LIST_QUERY`, `impl Column for ThreadMetadata` (null values, empty titles, NULL `agent_id` = native agent); `crates/util/src/path_list.rs`: `PathList` (sorted paths, separated by `\n`, display order in `*_order`) |
| Sidebar projects and their order: `kv_store` key `session_id`, then `workspaces` (`paths`, `paths_order`, `session_id`, `window_id`, `remote_connection_id`) and `scoped_kv_store` (`multi_workspace_state`, key `window_id`: `project_groups`). Stale entry (reused `window_id`) ignored; no `session_window_stack` on Windows | `zra-daemon/threads-index.js` (`readZedProjects`) | `crates/session/src/session.rs` (`SESSION_ID_KEY`), `crates/workspace/src/persistence.rs` (`workspaces`, `read_multi_workspace_state`, `last_session_workspace_locations`), `crates/workspace/src/multi_workspace.rs` (`serialize_now`, `detach_workspace` clears `session_id`) |
| Zed channel: database `db/0-<channel>/db.sqlite`, channel detected from the database written last, or set by `zedChannel` | `zra-daemon/platform.js` (`detectZedChannel`), `zra-daemon/config.js` | `crates/db/src/db.rs`: `db_path`; `crates/release_channel/src/lib.rs`: `dev_name`; `crates/paths/src/paths.rs`: `database_dir` |
| Zed CLI per channel: `Programs\Zed Preview\bin\zed.exe`, `~/.local/zed-preview.app/bin/zed`… | `zra-daemon/platform.js` (`zedCliCandidates`) | `script/bundle-windows.ps1`, `crates/zed/resources/windows/zed.iss`, `script/install.sh` |
| Opening a project: always `zed --classic <folders>` — the window that has these folders is brought to the front, otherwise a dedicated window opens. Without the option, the default follows `cli_default_open_behavior`: `new_window` excludes open worktree roots from the match (`MatchSubpaths`) → a new window on every call for an already-open project; `--classic` does `MatchExact` (roots included). Option rejected by another version: retried without it | `zra-daemon/zed/driver.js` (`ZedCli`) | `crates/cli/src/main.rs`: hidden `classic` option, `OpenBehavior`; `crates/zed/src/zed/open_listener.rs`: `handle_cli_connection`, `open_options_for_behavior`; `crates/workspace/src/workspace.rs`: `find_existing_workspace`, `WorkspaceMatching` |
| Opening a project never creates missing folders: locally, a worktree with no root on disk (absent metadata → empty worktree, no creation); on a dev server, error "'{path}' does not exist". Hence ZRA's explicit `mkdir` before the CLI ("new project" button) | `zra-daemon/hub.js` (`newProject`), `zra-daemon/zed/driver.js` (`ZedCli`) | `crates/worktree/src/worktree.rs`: `Worktree::local` (absent `metadata` → no root entry, no creation); `crates/workspace/src/workspace.rs`: `DevServerProjectPathDoesNotExist`, `show_error`; `crates/cli/src/main.rs`: `create_empty_stub` (diff stubs only) |
| Installed registry agents: `external_agents/registry`, command (`bin` named after the package) and `env` (registry, then settings) | `zra-daemon/agent-commands.js` | `crates/paths/src/paths.rs`: `external_agents_dir`; `crates/project/src/agent_server_store.rs`: `LocalRegistryNpxAgent::get_command`, `LocalRegistryArchiveAgent::get_command`; `crates/node_runtime/src/node_runtime.rs`: `read_package_executable` |
| `agent_servers` entries in `settings.json`: ZRA writes `type: "custom"` (`command`, `args`, `env`, and from the original agent `default_mode`, `default_config_options`, `favorite_config_option_values`) for binary agents, also reads `type: "registry"` | `scripts/setup.mjs` (`buildEntry`), `zra-daemon/zed-settings.js` | `crates/settings_content/src/agent.rs`: `CustomAgentServerSettings` |
| Registry entry shimmed via env (npx agents): ZRA merges `NODE_OPTIONS` (`--import data:` preload of the launcher) + `ZRA_*` into the original entry's `env`, which stays `registry` (Zed keeps install and updates). A `registry` entry has no command, only `env`, `default_mode`, `default_config_options`, `favorite_config_option_values`; its `env` (`settings_env`) applies **last**, on top of the registry's and Zed's env, and only to the agent command — not to Zed's `npm install` | `scripts/setup.mjs` (`buildPreloadEnv`), `zra-daemon/zed-settings.js` (`upsertAgentServerEnv`), `zra-daemon/agent-commands.js` (`preloadFlag`, `withoutZraEnv`) | `crates/settings_content/src/agent.rs`: `CustomAgentServerSettings::Registry`; `crates/project/src/agent_server_store.rs`: `LocalRegistryNpxAgent::get_command` (`env.extend(settings_env)` after `distribution_env`/`extra_env`, `install_npx_package` run before, outside `settings_env`) |
| Fail-open node preload: `--import data:text/javascript,…` (percent-encoded payload, no file dependency at parse time) loads the launcher before the agent's code; ZRA deleted ⇒ the dynamic import fails, the `catch` swallows it, the agent starts without ZRA. `--require file` would be fatal (missing file). The launcher spawns the shim, removes `NODE_OPTIONS` from the forwarded env (no cascade), keeps `ZRA_SHIMMED` against double wrapping | `zra-shim/launcher.mjs`, `zra-daemon/agent-commands.js` (`preloadFlag`) | node ≥ 20.6 (`--import`), Zed bundles v24.22.1 (`crates/node_runtime`); node behavior, not Zed |
| "Agent Registry" panel: Install recreates `agent_servers.<id>` as `{"type":"registry"}` with an empty `env` (`or_insert_with`, does not replace an existing entry); Remove deletes the registry entry. Zed never rewrites `agent_servers` on error — every write is an explicit action | `scripts/setup.mjs` (uninstall removes ZRA's env, not the entry) | `crates/agent_ui/src/agent_registry_ui.rs`: Install/Remove buttons (`update_settings_file`) |
| `settings.json`, `keymap.json` paths | `zra-daemon/platform.js` | `crates/paths/src/paths.rs`: `config_dir`, `settings_file`, `keymap_file` (Flatpak and `--user-data-dir` not handled by ZRA) |

### Keyboard and window

| ZRA | ZRA side | Zed side |
|---|---|---|
| "New thread" key per agent: `agent::NewExternalAgentThread`, argument `{ "custom": { "name": id } }` (legacy form, accepted); keys `ctrl-alt-shift-f1`… unbound by default | `zra-daemon/zed-keymap.js` | `crates/agent_ui/src/agent_ui.rs`: `NewExternalAgentThread`, `deserialize_external_agent_id`; registered on the workspace (`crates/agent_ui/src/agent_panel.rs`) |
| `openThread` recipe: `workspace: focus center pane` then `multi workspace: focus workspace sidebar` | `zra-daemon/zed/driver.js` | `crates/workspace/src/workspace.rs`: `FocusCenterPane` (editor focus, avoids the toggle); `crates/workspace/src/multi_workspace.rs`: `FocusWorkspaceSidebar`, `focus_sidebar` (toggles); label: `crates/command_palette/src/command_palette.rs` (`humanize_action_name`) |
| `newThread` recipe (fallback): palette `agent: new thread` | `zra-daemon/zed/driver.js` | `crates/agent_ui/src/agent_ui.rs`: `NewThread` |
| Default keys cited by the driver (`ctrl-shift-p`, `ctrl-n`, `ctrl-f`…) | `zra-daemon/zed/driver.js` | `assets/keymaps/default-windows.json`, `default-linux.json` |
| Sidebar filter: typing then `enter` opens the first thread; the filter matches `display_title()` (`title_override` then `title`, otherwise "New Agent Thread"), also tested against the project label and worktree names — a title renamed in Zed wins (`limitations.md`) | `zra-daemon/zed/driver.js` | `crates/sidebar/src/sidebar.rs`: `rebuild_contents` (fuzzy filter), `select_first_entry`, `confirm` |
| Window recognized by its title ("project — file"; custom format: `limitations.md`) | `zra-daemon/zed/keyboard.ps1`, `driver.js` (`projectWindow`) | `crates/workspace/src/workspace.rs`: `apply_window_title`, `project_window_title`; default format in `assets/settings/default.json` (`window_title_format`) |

### ACP

| ZRA | ZRA side | Zed side |
|---|---|---|
| Relaying and observing ACP v1, Zed's capabilities passed through unchanged | `zra-shim/acp.js` | `crates/agent_servers/src/acp.rs`: `connect`; `crates/agent_servers/src/acp/v1.rs` (`client_builder`, `client_capabilities_for_agent`). Crate `agent-client-protocol` 5.0.0 (`Cargo.toml`) |
| ACP v2 | not handled | `crates/agent_servers/src/acp/v2.rs`, tried first when the `AcpBetaFeatureFlag` flag is on, falls back to v1 |
| Tracked sessions: `session/new`, `session/load`, `session/resume`; removed on `session/close` | `zra-shim/acp.js` (`noteResponse`) | `crates/agent_ui/src/conversation_view.rs` (`load_session`, else `resume_session`); `crates/agent_servers/src/acp/v1.rs` (`release_session`: `session/close`) |
| Permissions: the shim answers instead of Zed, then removes Zed's prompt (`$/cancel_request`) | `zra-shim/acp.js` | `crates/agent_servers/src/acp/v1.rs` (`handle_request_permission`); `crates/acp_thread/src/acp_thread.rs` (`apply_reported_status`, `cancel_permission_request`) |
| Agent questions (form elicitation, Claude Agent's `AskUserQuestion`): published as `zra/elicitation` in the thread of their session or of the Zed request they cite, the shim answers instead of Zed then removes its form (`$/cancel_request`); a link to open (`url` mode) is shown, but opens on the machine | `zra-shim/acp.js` (`noteElicitation`, `respondElicitation`) | `crates/agent_servers/src/acp.rs` (`handle_v2_create_elicitation`: `cancel_elicitation` on cancellation); `crates/acp_thread/src/acp_thread.rs` (`request_elicitation_with_id`, `has_pending_turn_action`) |
| Mobile message shown in Zed (synthetic `user_message_chunk`) | `zra-shim/acp.js` | `crates/acp_thread/src/acp_thread.rs`: `handle_session_update`, `push_user_content_block_with_protocol_id` |
| Turn started from the mobile, as seen by Zed (`limitations.md`) | `zra-shim/acp.js` | `crates/acp_thread/src/acp_thread.rs`: `uses_reported_activity`, `status` |
| Mode, model, options: projection and changes | `zra-shim/acp.js` (`projectOptions`, `applyOption`) | `crates/agent_servers/src/acp/v1.rs`: `config_state`, `ConfigOptions::set_config_option`, `AcpSessionModes`; `crates/acp_thread/src/config_options.rs` |
| Terminal output: replies to `terminal/*`, or tool calls' `_meta` | `zra-shim/acp.js` (`publishTerminal`), `zra-client/js/acp.js` (`terminalMeta`), `zra_core/src/timeline.rs` | `crates/agent_servers/src/acp/v1.rs`: `handle_terminal_output`; `_meta.terminal_info`, `terminal_output`, `terminal_exit` in `handle_session_notification` |
| Replaying a closed thread: throwaway ACP client, `session/load`, Zed's capabilities (including `_meta.terminal_output`), project environment (login shell and direnv on Linux and macOS; on Windows, the session's, as Zed does). No MCP servers, by choice (`docs/en/limitations.md`) | `zra-daemon/session-loader.js`, `acp-client.js`, `shell-env.js` | `crates/agent_servers/src/acp/v1.rs`: `load_session`, `session_directories_from_work_dirs`, `client_capabilities_for_agent`; `crates/project/src/environment.rs`: `local_directory_environment`, `load_direnv_environment`; `crates/util/src/shell_env.rs`: `capture` |

### Interface: PWA ↔ agent panel

Behavior only; appearance: galleries and deliberate gaps in `reference/zed-ui/zed-ui.md`. Zed side, unless stated: `crates/agent_ui/src/conversation_view/thread_view.rs`.

| PWA (`zra-client/js/`) | Zed side |
|---|---|
| Thread list, by project (`views/threads.js`: `threadRow`, `projectHead`; `format.js`: `relTime`, `projectOf`) | `crates/sidebar/src/sidebar.rs`: `rebuild_contents`, `thread_display_time`, `render_thread`, `render_project_header`; `crates/project/src/project.rs`: `ProjectGroupKey::display_name`; `crates/agent_ui/src/threads_archive_view.rs`: `format_history_entry_timestamp` |
| Thread: reducing `session/update` (`acp.js`: `Timeline.apply`; `timeline.rs`: `Timeline::apply`) | `crates/acp_thread/src/acp_thread.rs`: `handle_session_update`, `upsert_tool_call`, `update_tool_call`, `can_merge_message_chunks` |
| User and agent messages (`views/entry.js`: `userMsg`, `agentMsg`) | `render_entry`, `render_message_content` |
| Thoughts (`thoughtMsg`): 20 px horizontal margins like other entries (in Zed, a chunk of the assistant message `px_5`) | `render_thinking_block`; `crates/agent_ui/src/entry_view_state.rs`: `auto_expand_streaming_thought` |
| Tool calls: two layouts (simple line / card), header, failure cross, expanding (`toolCall`); icons per kind (`TOOL_KIND_ICON`: `read`/`search` → magnifier `ToolSearch`); no “Raw input/output” blocks on managed cards: raw is only rendered for unrecognized events (`rawCard`) — ZRA deviation (Zed: “View Raw Input”, `conversation_view/thread_view.rs:9731`) | `render_tool_call`, `render_tool_call_label`, `render_tool_call_content`; settings `expand_edit_card`, `expand_terminal_card` |
| Terminal (`terminalCard`): cwd (agent `terminal_info.cwd`, else the thread's project), duration `(1m 11s)` past 10 s (live then frozen), failure as a red cross, code in tooltip | `render_terminal_tool_call`; `crates/agent_ui/src/ui/terminal_tool_header.rs`; `util/time.rs` (`duration_alt_display`) |
| Diff (`diffBlock`, `diff.js`): no gutter, lines filled at 12% | `render_diff_editor` |
| Plan, above the composer (`views/entry.js`: `planPanel`; `views/thread.js`: `syncActivity`) | `render_activity_bar`, `render_plan_entries`, `render_plan_summary` |
| Permission in its tool call's card (`permissionButtons`), recalled above the composer when the card is out of view; tool call created by the request (`acp.js`: `permission`); header: `alert-triangle` warning icon instead of the status dot while a permission is pending (`views/thread.js`: `syncStatusDot`) — ZRA adaptation | `render_permission_buttons` and variants, `render_main_agent_awaiting_permission`; `crates/acp_thread/src/acp_thread.rs`: `request_tool_call_authorization` (`upsert_tool_call`) |
| Agent question: card in the thread, fields from the schema, Submit / Decline / Cancel, removed once answered (`views/entry.js`: `elicitationCard`); defaults and validation — required, lengths, pattern, `email`/`uri`/`date`/`date-time` formats, bounds, number of choices (`elicitation.js`) | `conversation_view/elicitation.rs`: `ElicitationCard`, `render_field`, `render_actions`, `should_render_elicitation`, `validate`, `validate_*_value`, `multi_select_default_value` |
| Turn in progress: braille Dots / Sand spinner, duration (`views/thread.js`: `syncTurn`) | `render_generating`; `ui/components/label/spinner_label.rs` |
| Thread creation screen (`views/new-thread.js`, route `#/new/<machine>`, `store.js`: `newThread`/`pendingCreation`): immediate navigation on agent selection; centered muted pulsing label (opacity 0.3 ↔ 0.7, 2 s) “Zed is opening a … session”; failure (`new_thread_failed`) as a bottom callout “Failed to Launch” (Retry, copy, close = back to list); `thread_created` replaces the screen with the thread (without stealing focus if the user left the screen); 45 s safety net on the PWA side (daemon: 30 s) | `conversation_view.rs`: `Render for ConversationView` (`ServerState::Loading` → muted `Label`, `pulsating_between(0.3, 0.7)` 2 s, text `loading_status` else “Loading…”; `ServerState::LoadError` → `justify_end` + `render_load_error`: “Failed to Launch”, Retry, copy); `loading_status` via `AgentConnectionEntryEvent::LoadingStatusChanged`; “Loading…” gallery (`reference/zed-ui/zed-ui.md`) |
| Turn-end sound ("tu-dum"), PWA open, on any machine (`js/sound.js`: `playTurnEnd`, busy → idle transition in `store.js`; `sounds/agent_done.wav`, `sw.js` cache). ZRA gap: boolean "Turn-end sound" setting (on by default), no visibility condition | `assets/sounds/agent_done.wav`; `crates/audio/src/audio.rs` (`Sound::AgentDone`), `audio_pipeline.rs` (`play_sound`, `sound_source`); turn end: `crates/agent_ui/src/conversation_view.rs` (`AcpThreadEvent::Stopped` → `notify_with_sound`, `play_notification_sound`), setting `play_sound_when_agent_done` (`crates/settings_content/src/agent.rs`: `Never` by default, `WhenHidden`, `Always`) |
| Callout above the composer (`callout.js`, `views/thread.js`: `paintCallout`): one at a time (priority: machine > reopening > agent error > command error > history failure > warn/error notice > history loading > thread state), error/warning/info severities, title + actions on one line (buttons, animated `arrow_circle` spinner, copy, close), muted description scrollable up to 128 px | `ui/components/callout.rs` (`Callout`, `Severity`, `CalloutBorderPosition`, `render`); `conversation_view.rs` `render_auth_required_state` (`ArrowCircle` spinner); gallery section 11 |
| Callout contents: agent error (`session/prompt` refused: text description + string `data`, retry, copy, close, refused input returned to the draft); load/launch failure ("Failed to Launch" / "Failed to Load", retry, copy, close); warn/error notices and "Turn interrupted" (`untilSend`, cleared on next send); other info notices inline in the feed (ZRA gap: Zed renders them as callouts); history loading and ZRA states (pairing, offline, reopening, read-only, closed thread) | `thread_view.rs`: `render_any_thread_error`, `render_load_error`, `render_session_notices`; `agent_ui/src/ui/session_notice.rs` (`SessionNotice`) |
| Compaction line (`views/entry.js`: `compactionLine`): [rule][compact icon + label + chevron button][rule], px 20, body (blocks, error) expanded below the line; info notices as a [rule][label][rule] line | `thread_view.rs` `render_context_compaction`; gallery section 12 |
| Composer (`views/thread.js`: `Composer`, `editor.js`): contenteditable with a textarea-like facade (design D2 — plain-text draft, Enter/Shift+Enter/Ctrl+Enter, plain-text paste, CSS autogrow), atomic `.mention` mention chips serialized [@name](uri) (D3), buffer 12 input, left "+" / right gauge + selectors + stop + send bar | `crates/agent_ui/src/message_editor.rs`, `render_send_button`, `ui/mention_crease.rs` |
| Slash completion (`completion.js`, `Composer`): `/` menu anchored to the caret, above it (the composer is at the bottom), approximated fuzzy filter (bold), "Commands" header hidden once an argument is typed, selected item's description in an aside (right if ≥ 260 px, else above), confirming sends unless an expected argument is missing; menu closed as soon as a whitespace follows the command; unknown `/command` validation → "An Error Happened" callout above the composer (`try_parse`: lone space ⇒ empty argument — ZRA follows the tests, not the code's `trim_end`); "/ for commands" placeholder if the agent advertises commands | `completion_provider.rs` (`SlashCommandCompletion::try_parse`, `search_slash_commands`), `message_editor.rs` (`validate_slash_commands`, `confirm_command`, `placeholder_text`), `crates/editor/src/code_context_menus.rs` (`render`, `render_aside`), `crates/editor/src/element.rs` (`layout_context_menu_aside`); gallery section 14 |
| Command argument hint (`input.hint`): muted inlay after `/name ` while there is no argument (position = end of the last non-whitespace + 1, clamped to the text; leading space if missing) | `message_editor.rs` (`command_hint`, `InlayHintKind::Parameter`, `syntax.hint` color, no background) |
| Mention completion (`mentions.js`, `completion.js`): rightmost `@` at a boundary (start, whitespace, `(` `[` `{`), no whitespace right after; project files **and folders** (daemon listing, `files` request), approximated fuzzy capped at 100, file/folder icons, no aside; confirming inserts the chip + a space; menu closed as soon as a whitespace follows the query | `completion_provider.rs` (`MentionCompletion::try_parse`, `Candidates::Entries`, `match_path_sets`), `ui/mention_crease.rs`; gallery section 14 |
| Mention serialization and sending: chips ↔ text [@name](file:///…) (percent-encoded, trailing `/` for folders), links in text reparsed, `resource`/`resource_link` blocks per `embeddedContext`, realpath guard within `folderPaths` | `acp_thread/src/mention.rs` (`MentionUri::as_link`, `to_uri`), `message_editor.rs` (`parse_mention_links`, `mention_to_content_block`) |
| File icon set (`file-icons.js`, Icon set setting): generic default; "Colored Zed Dark/Light" vendored (TheRedXD extension, `icon-themes/colored-zed/` + LICENSES), name/extension resolution like Zed, Zed default associations merged with the set's overrides; no extension downloads | `acp_thread/src/mention.rs` (`MentionUri::icon_path`), `file_icons/src/file_icons.rs` (`get_icon`), `theme/src/registry.rs` (merge over the default), `theme/src/icon_theme.rs` (associations, read by `scripts/gen-file-icons.mjs`) |
| Mode, model, options (`views/thread.js`): selectors in the composer bar; icon-only mobile reduction = ZRA implementation | `crates/agent_ui/src/mode_selector.rs`, `model_selector.rs`, `config_options.rs` |
| Queue, Stop (`views/thread.js`: `stopTurn`) | `conversation_view/message_queue.rs` (`MessageQueue`), `cancel_generation`, `render_message_queue_entries` |
| Windowed feed (`js/vfeed.js`): past 60 entries, visible window ± 2 screens mounted in the DOM, heights measured on first pass then cached (spacers between mounted zones), scroll anchored when measurement replaces estimation, last 2 entries always mounted (streaming, tail-following), permission/elicitation cards pinned on demand; below the threshold, everything mounted — ZRA gap: margin in screens, more generous than the fixed 2048 px, plus a switch threshold (verified in `conversation_view.rs` / `elements/list.rs` of v1.28.1) | `conversation_view.rs`: `ListState::new(0, ListAlignment::Top, px(2048.0))`, `set_follow_mode(FollowMode::Tail)`, `set_item_measurement_readiness` (render deferred while markdown is pending), `splice_focusable`, `scroll_to`/`scroll_to_end`; `gpui/src/elements/list.rs`: `overdraw`, scroll repositioned as items get measured |
| Themes (`css/themes.css`, generated by `scripts/gen-themes.mjs`) | `assets/themes/` (MIT); tokens: `crates/theme/` |
| Icons (`icons.js`), agent icons (`agent-icons.js`, `scripts/gen-agent-icons.mjs`; ACP registry via Zed's cache, `zra-daemon/agent-icons.js`) | `assets/icons/` (Lucide, ISC; brand icons separate); `crates/project/src/agent_registry_store.rs` (ACP registry) |
| Spacing, text sizes, radii (`css/app.css`) | `crates/ui/src/styles/` (`spacing.rs`, `typography.rs`, `elevation.rs`); components: `crates/ui/src/components/` |

GPUI styles are written like utility classes (`.px_2()`, `.gap_1()`, `.rounded_md()`, `.text_color(colors.text_muted)`): each one translates into a CSS declaration. The base values in `crates/ui/src/styles/` become CSS variables in `app.css`, like the colors in `themes.css`.

### Interface: settings window and modals

Appearance: gallery `reference/zed-ui/settings-window.html` and deviations in `zed-ui.md`. Sources read in `_upstream/zed` (v1.28.1) for values marked `vérifié` (verified).

| PWA (`zra-client/js/`) | Zed side |
|---|---|
| Settings window (`settings-window.js`, `views/settings.js`, `views/machine-settings.js`): fixed centered panel, closing backdrop (ZRA deviation — Zed: standalone window), 32 px titlebar (close), 226 px nav (`SIDEBAR_WIDTH` 226 / `CONTENT_MIN_WIDTH` 400, verified; horizontal chips below 626 px, ZRA touch deviation), content rendered at once and tracked on scroll. Excluded: User/Project files, copy-link, settings.json, nav footer, sub-pages. Global: General page (Machines, Appearance, Language & Text, Display, About); machine: Keep Awake page without nav | `crates/settings_ui/src/settings_ui.rs`: `Render for SettingsWindow`, `render_nav`, `render_page`, `update_navbar_entry_from_scroll_position`; `components/section_items.rs` (`SettingsSectionHeader`); `crates/ui/src/components/tree_view_item.rs` (`TreeViewItem` 28 px) |
| Settings controls: Switch (track 32×20, thumb 12, container 38×26), 28 px dropdowns with checkmark menu, 32 px fields radius 6; text buttons 28 px (ZRA touch deviation, Zed: Default 22) | `crates/ui/src/components/toggle.rs` (`Switch`); `settings_ui/src/components/dropdown.rs` (`EnumVariantDropdown`), `input_field.rs` (`SettingsInputField`); `button_like.rs` (`ButtonSize::Medium`) |
| Confirmation modal (`ui.js`: `confirmDialog`): centered 320 px dialog (`w_80`, verified), `elevation_3` (verified), black 20% scrim (verified), full-width 28 px button stack, Enter confirms / Escape cancels; stacks over the settings window. ZRA severity deviation: head icon + action tinted accent/warning/error (Zed ignores `PromptLevel`); deletions are critical (red button) | `crates/ui_prompt/src/ui_prompt.rs`: `ZedPromptRenderer`, `set_prompt_builder`; gpui `Window::prompt`; gallery section 9 |
| Form modal (`ui.js`: `formDialog`; `views/new-project.js`, `views/pair.js`): ZRA composition with no Zed equivalent — `ui_prompt` surface 380 px, head icon + title + close, full-width settings fields, error as `Banner` Error, single Tinted Accent action; cross / Escape / backdrop close, Enter submits | composition: `ui_prompt.rs` + `settings_ui/src/components/input_field.rs` + `crates/ui/src/components/banner.rs`; gallery section 10 (documented ZRA deviation) |

## Zed crates in the GPUI client

`zra-gpui` embeds Zed code, which puts it under GPL-3:

- `gpui`, `gpui_platform`, `gpui_util`, `gpui_sum_tree`: `zed-industries/gpui` repository, revision `66c3bc7`;
- `ui`, `theme`, `rope`, `collections`: `zed-industries/zed` repository, revision `002a87b`;
- `markdown`: local copy (`zra-gpui/crates/markdown`), without mermaid rendering.

Revisions pinned in `zra-gpui/Cargo.toml`; bumping them is manual, rebuilding the client and rerunning `cargo test -p zra_core`.

## Points to watch

- **Several channels installed**: ZRA follows the one whose database was written last, determined when the daemon starts. To follow another one: `zedChannel` in `zra.config.json`.
- **ACP v2**: behind a beta flag in Zed 1.28.1. If it becomes the default, the shim sees v2 frames it does not observe. Draft under `_upstream/acp/docs/protocol/v2/`; `migration.mdx` lists the breaking changes.
- **Palette**: its labels derive from action names (`humanize_action_name`). A renamed action breaks the matching recipe.

## Updating the reference

1. Fetch the new version and list what changed on the paths of this page:

   ```sh
   git -C _upstream/zed fetch --depth 1 origin tag vX.Y.Z
   git -C _upstream/zed diff v1.28.1 vX.Y.Z --stat -- crates/agent_ui crates/sidebar crates/workspace/src/persistence.rs crates/workspace/src/multi_workspace.rs crates/session crates/db crates/paths crates/agent_servers crates/acp_thread crates/project/src/agent_server_store.rs crates/project/src/project.rs crates/workspace/src/workspace.rs crates/util/src/path_list.rs crates/node_runtime crates/cli crates/command_palette crates/settings_content/src/agent.rs crates/ui crates/theme assets/keymaps assets/themes assets/icons
   git -C _upstream/zed checkout vX.Y.Z
   ```

   The diff needs the old tag locally: otherwise, `git fetch --depth 1 origin tag v1.28.1` first.

2. Reread the changed files, update the tables and the reference version.
3. Themes or icons changed: rerun `scripts/gen-themes.mjs` or `scripts/gen-agent-icons.mjs`.
4. Check a machine (`docs/en/architecture.md`, "Checking a machine").

The ACP reference updates separately: when Zed's `Cargo.lock` changes the `agent-client-protocol-schema` version, re-download the tag of the same name (command above, other tag). Changes between versions are listed in `schema/v1/CHANGELOG.md` and `schema/v2/CHANGELOG.md`.
