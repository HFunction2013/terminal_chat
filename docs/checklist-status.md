# Handwritten checklist status

Per-item status after the current implementation sweep. `implemented` means the
listed behavior is present with tests or documented verification; `partial`
means the core path exists but a follow-up remains tracked in its issue.

| Items | Issue(s) | Status | Note |
| --- | --- | --- | --- |
| 1-3 | #149-#151 | implemented | Issues created, test layout documented, sweep recorded here |
| 4 | #169 | implemented | `type: both\|tui\|repl` gates generated stubs; single `enable-tui` flag; REPL-only and REPL+TUI release variants |
| 5-6 | #153-#159 | implemented | Completed and closed in earlier rounds |
| 7 | #170 | implemented | `tc-common` holds the path/log helpers; duplicate inventory recorded in the issue |
| 8-14 | #160-#163, #171 | implemented | Hooks, shutdown notice, init options, pb_len removal, aliases |
| 15 | #150 | implemented | `crates/tester/src/issue/cases/<issue>-tracked.rs` per issue; scenarios carry a `repl`/`tui`/`both` front-end label and the run report counts them separately |
| 17 | #164 | implemented | Plugin search order and `plugins/` release staging |
| 18, 22 | #165 | implemented | Default rc header, `#If mode`, brace scoping, parser tests |
| 19 | #177 | implemented | `lock_file`/`unlock_file` handlers, `edit` locks, `view` does not, disconnect reclaims |
| 20 | #174 | implemented | Sidebar/statusbar toggles, View menu filtering, tui component commands |
| 23 | #178 | implemented | `packets.yaml` + `packets.lock`, schema, cmd-gen stub generation, grouped handlers |
| 24 | #179 | implemented | `tcmd` scaffold and plugin generator |
| 25 | #183 | implemented | Site lives in `HFunction2013/terminal-chat-web`; linked from the client user guide |
| 26 | #181 | implemented | `tcpm-srv`/`tcpm-dev` plugins, protos crates, `REGISTRY` option, release staging |
| 27 | #182 | implemented | Channels, host target, reserved names |
| 28 | #184 | implemented | `FEEDBACK` endpoint, server mirror, TUI confirmation, crash recall file |
| 30 | #186 | implemented | README and three-layer docs synced |
| 31 | #166 | implemented | `PORTABLE` data dir |
| 32-33 | #167 | implemented | `source` / `mksource` |
| 35 | #176 | implemented | Release profile size optimization |
| 36 | #173 | implemented | Registered click text + double-click command, single/double click dispatch |
| 39-40 | #180 | implemented | `translation-cli`/`translation-srv` load data-dir dictionaries and override built-ins |
| 41 | #185 | implemented | egui window behind `enable-gui`, laid out region-for-region like the TUI with native widgets; release builds REPL-only, REPL+TUI and REPL+TUI+GUI |
| 42, 44 | #172 | implemented | Startup state hooks wired through animation and rc phases |
| 45-46 | #175 | implemented | Connect grouped form; shared form/path field pipeline |
| 47 | #150 | implemented | GUI reuses the TUI harness and core pipeline; no separate GUI harness |
| 48 | #192 | implemented | `.tcclihistory` shared by REPL/TUI/GUI (`TC_HISTORY_FILE` > `TC_DATA_DIR` > `PORTABLE` > data dir), 500 entries, adjacent dedupe; `history` / `history clear` built-ins that never record themselves |
| 49 | #194 | implemented | GUI `Shift+↑`/`Shift+↓` reachable: Shift consumed before the bare arrow, `Gui::prompt_keys` keeps focus on the prompt against egui's arrow-key focus navigation; headless regression test |
| 50 | #195 | implemented | TUI no longer opens the completion floater on an empty prompt |
| 51 | #193 | implemented | `docs/images/` holds live REPL/TUI/TUI-history/GUI screenshots, referenced from the README and the three-layer docs |
| 52 | #196 | implemented | REPL type-ahead: keys typed while a command runs are captured (`typeahead.rs`, termios/console mode restored on drop) into `PendingInput`; complete lines run on return, a partial line pre-fills the next prompt; 8 unit tests + tmux live check |
| 53 | #197 | implemented | `history <N>` and `history search <keyword>` in REPL/TUI/GUI via shared `history::parse_query`/`rows`; original line numbers kept; `history.no_match` + updated usage/help text in all four languages |
| 54 | #198 | implemented | `HISTORY_FILE` built-in global option (cli-standard `BUILTIN_OPTIONS`); precedence env > option > PORTABLE > data dir; `~` expansion; live reload when the option changes (REPL loop, TUI/GUI `sync_history_path`) |
| 55 | #199 | implemented | GUI loads a system CJK font at startup (`gui_view::cjk_font_candidates`, `TC_GUI_FONT` override) and appends it to proportional + monospace families; headless candidate test + Xvfb zh_CN live check |
| 56 | #200 | implemented | GUI text contrast raised (`gray(235)` + bright widget strokes) and menus/popups/dialogs/completion floater use pure black `window_fill`; headless `configure_uses_black_popups_and_bright_text` + Xvfb screenshots |
| 57 | #201 | implemented | GUI Tab completion / candidate click / history recall / prefill put the cursor at end of line (`cursor_to_end` → `sync_cursor_to_end`) and completion appends a trailing space; headless test types after the cursor |
| 58 | #202 | implemented | command-level `type` is a non-empty YAML list of `repl`/`gui`/`tui` in `schemas/commands.schema.json`; `cmd-gen` emits an unconditional stub when the list is empty or contains `repl`, otherwise gates on `enable-tui` |
| 59 | #203 | implemented | `tui` command renamed to `ui` with `type: [tui, gui]`; `ui component add|remove sidebar|statusbar` drives both TUI and GUI (menu argv, `menu_item_visible`, option descriptions); headless tests in `tui` and `gui` |
| 60 | #204 | implemented | `#If` boolean expressions: tokenizer + recursive-descent parser (`Not`/`And`/`Xor`/`Or`, parentheses, `Not > And > Xor > Or`), `mode=gui`, malformed expressions warn and skip the gated command; rc unit tests |
| 61 | #205 | implemented | corrections: `ui` front-end item / `mode=ui` match TUI+GUI together (`type: [ui]` on the `ui` command, schema forbids mixing `ui` with `tui`/`gui`); `#If` keys/values/operators are case-sensitive; `type` lists are enforced at runtime by cli-core (`frontend.rs`, `run_command` rejection, filtered `list_commands`/`list_subcommands`/`arg_spec`) and by host YAML filtering for the REPL clap tree, so `type: [repl]` is REPL-only |

| 62 | #206 | implemented | Notification system: core static/dynamic stack with `!!` marker and push queue; `N [count]` badge (`99+`); right-side scrollable notification bar with `X`, 3-line ellipsis previews, click expand/collapse, double-click full text; dynamic status-bar messages with gh-CLI-style spinner and even space sharing; upload/download progress dynamic → static; REPL final-static-only; server pushes via notification system; `SHOW_NOTIFICATION` / `ui component notification`; headless core/TUI/GUI tests |
| 63 | #207 | implemented | View system: registry/attach, `ui view switch/list/remove/add` with aliases and `--removed/--active/--added` filters, fixed File/About/UI menu, `main` view, shared TUI+GUI registration API, remote-file-backed view (uses existing remote file commands; text output components) |
| 64 | #208 | implemented | savedInstance: `tc-common` helpers + `cli-core`/`srv-core` hooks (`saved_instance_put/get/delete/clear`, `set_saved_instance_base`), files under `<data root>/saved_instances/<plugin>/<key>`; `plugin terminate` and `tcpm uninstall` clear it while `plugin unload` keeps it; `cli-standard` stores received messages (last 500) and macros (legacy `macros.txt` migrated); `srv-standard` stores `state` (freqs/users/unread backlog) + `vfs_index` and restores it at init; session callbacks (`register_session_callback`/`tc_srv_session_event`) mark users offline on close without leaving freq, notify other members, and replay retained notifications on reconnect; `background` no longer sends `leave_freq` |
| 65 | #209 | implemented | `PREFER_NAKED_COMMANDS` (prompt `>` / REPL `tc>`; `/` always marks a command; off (default) = bare input is a literal message, on = bare input is a command and leading `-` is a literal message): routing in `crates/cli/src/input_route.rs`, REPL and TUI submit; inline `KEY=value` prefix applied temporarily in cli-core `run_commands.rs` and restored, host strips it before builtin/connection/form checks; `PREFER_EXTERNAL_EDITOR` off = scrollable multi-line form (`ui_field_kind::MULTILINE` = 11, Ctrl+Enter submits, Enter newline) for `msg`/`reply`/`schedule_msg` in TUI and GUI, REPL keeps the external editor; headless tests |
| 66 | #210 | implemented | Statusbar/thread: failed connect/freq-join must not update statusbar; remove unused sound indicator; clickable timestamp toggle; verify left sidebar scroll; commands on a separate thread |
| 67 | #211 | implemented | Moderation target notifications: op/deop/mute/QUIET and similar notify the operated-on user |
| 68 | #212 | implemented | i18n: fill missing ja-jp Ban strings; release builds show localized `this frontend is not enabled` via `_internal`, debug keeps the dev hint |
| 69 | #213 | implemented | Server startup build info mirrors the cli format (`welcome_text`/`build_info_text`, registered as a cli-core `built` build dep); cli-first REPL hook pair test (`terminal_hooks::tests::repl_reregistration_replaces_previous_hook_pair`); front-end ownership boundary documented in `docs/client/contributor/architecture.md` §1.1 (shared registration/state in cli-core, TUI/GUI toolkit code in their own host modules) |
| 70 | #214 | implemented | Release: `prerelease: true` kept; `docs/images` packaged (including `icon.png` for both archives); `icon.png` keeps the light outer frame with white background removed outside rounded corners and is the only checked-in icon source; `icon-build` generates ICO/ICNS at compile time; Windows PE icons embedded via `winresource`, macOS archives copy the generated `icon.icns`, Linux skips embedding |
| 71 | #215 | implemented | Undo/redo `Ctrl+Z`/`Ctrl+Y` in all three front ends (TUI/GUI native, REPL one-step redo around rustyline's undo); GUI shows the root completion popup with or without a prompt anchor; `ls` on every `list`, removal verbs on `plugin unload` / `tcpm uninstall` / `workspace delete` / `ui component remove` |

Items #150, #169, #170, #177, #178, #180, #181, #184, #185, #192–#205, and the 2026-12-23
sweep #206–#215 are closed with summary comments. Decoded requirements live in
`docs/backlog/2026-12-23-checklist.md`, proposed/confirmed defaults in `docs/deferred-decisions.md`,
and release highlights in `docs/release-notes/`.
