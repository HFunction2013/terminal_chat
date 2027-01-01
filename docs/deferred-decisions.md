# Deferred decisions

This list tracks work items that are blocked on a product/design decision. They stay open
until the reporter replies; do not implement the contested part on a guess. Items whose
core behavior is unambiguous may proceed with the contested detail left out and recorded here.

| Issue | Blocking question | Status |
|---|---|---|
| #164 | What is the third plugin search directory? The handwritten list duplicates the second. | Decided: order is `<exe dir>/plugins` → `<exe dir>` → `<$TC_DATA_DIR>/plugins`. No `TC_PLUGIN_DIR`. |
| #163 | Port precedence among `tcsrvinit.toml`, `--port` flag and `SRV_PORT` env var. | Decided: precedence `--port` flag > `SRV_PORT` env > `tcsrvinit.toml` `port` > `50051`; portable data dir resolves to `terminal_chat` next to the executable; `data_dir` values `portable` / `non_portable` (default). |
| #169 | Exact reserved internal prompt namespace name (`internal` vs `_internal`). | Decided: reserve `_internal`. |
| #175 | Whether the connect flow should merge server/username into one titled form, or stay sequential. | Decided: merge server/username into one titled form everywhere (not only connect), including password fields with password-aware handling. Expanded in #230/#231: all forms are unified multi-field dialogs (all fields visible together, TUI Tab/Shift+Tab switches fields, required-field validation); forms for commands with value-taking arguments are auto-derived from `commands.yaml` unless a hand-written spec overrides them; connect is one five-field form (server, nickname, certificate verification, CA certificate, server password) prefilled from current settings and submitted before `connect`; #243 adds the masked password field backed by `SERVER_PASSWORD`. |
| #176 | Hard size targets per artifact; whether `panic=abort` and full LTO are acceptable. | Decided: full LTO + `panic = "abort"` + `strip` in release; no numeric gate. |
| #177 | Remote file lock storage: in-memory on the server (cleared on restart) vs. persisted lock state. | Decided: in-memory lock table on the server; locks clear on disconnect and on restart. |
| #180 | User-supplied translations: override built-in entries, or only fill missing keys? | Decided: user entries may override built-in entries. |
| #181 | tcpm registry backend: GitHub Releases, custom HTTP registry, or local plugin-dir registry; release packaging layout. | Decided: local plugin directory as primary registry, GitHub Releases as optional fallback; release asset layout `plugins/<name>/<dylib>` plus manifest. |
| #182 | Update channel semantics (stable/beta/nightly?) and default channel. | Decided: channels `stable` + `beta` + `nightly`, default `stable`. |
| #183 | Site implementation: PHP template app vs. static HTML+JS; whether the feedback POST endpoint ships now; repo placement (separate repo vs `web/` dir). | Decided: PHP template site in a separate repository; feedback endpoint ships together with the site in this round. |
| #184 | Whether the website feedback endpoint is implemented now or stubbed. | Decided: implement client/server mirroring and the website feedback endpoint in this round. |
| #185 | GUI toolkit choice: egui / iced / system GTK / skeleton-only this round. | Decided: egui binding (toolkit chosen by implementer); reuse TUI test harness. |
| #152 (audit) | `i18n/edit.toml` is vendored framework data: its generated module is written to `OUT_DIR` but never `include!`d by any crate, so missing zh/zh-tw/ja entries do not surface at runtime. | Decided: prune the dead vendored dictionary (`i18n/edit.toml`) and its unused build generator; the four-locale cli/srv host dictionaries and plugin `translations.toml` remain enforced by `validate_schemas.py`. |
| #160 | Should the Windows-style aliases (`del`, `dir`) be registered only on Windows via a platform condition, or statically on every platform (as the current `aliases` field does)? The core table and `commands.schema.json` currently have no platform gate; a conditional mechanism would belong to the `#If`/scoping work tracked in #165. | Decided: keep `del`/`dir` as static aliases on every platform (no platform gate); the `aliases` field and schema stay unchanged. |
| #161 | What "host-side hooks" should `srv-core` expose? `cli-core` has a concrete host callback surface (terminal suspend/resume) plus `#[register_hook]` chains on nearly every export, while `srv-core` has the hook chains on most exports already but no host callback surface, and its pusher (`tc_srv_pusher_*`) and channel-handler (`set_channel_handler` / `clear_channel_handler` / `has_channel_handler`) exports use raw/no-chain signatures. Should #161 only document the existing chains, convert those remaining exports to `#[register_hook]` (and which ABI), or add a specific server host callback (e.g. for shutdown/logging)? | Decided: wrap `clear_channel_handler` / `has_channel_handler` in `#[register_hook]`; keep `set_channel_handler` plain (fn-pointer arg) and `tc_srv_pusher_*` raw (transport ABI); document the hook contract; no new host callback surface. |

## Reconfirmed certain items

The following are explicit in the handwritten checklist and are not blocked:
`#150` per-issue test files, `#151` prior-item sweep, `#152` missing translations, `#153`
msg completion excludes self, `#154` branch display, `#155` key/id leak fallback, `#156`
QUIET self-mute, `#157` key binding split, `#158` interpolated strings, `#159` option
descriptions, `#160` Windows aliases, `#162` shutdown notice, `#165`
default rc + conditionals, `#166` cli PORTABLE, `#167` source/mksource, `#168` LOGLEVEL and
cli log file, `#171` remove `pb_len`, `#172` startup animation/API, `#173` sidebar
click/double-click model, `#174` panel toggles, `#178` packets.yaml + cmd-gen, `#179` tcmd
scaffold, `#186` docs sync.

## Decisions taken in the #169–#185 round

| Issue | Question | Decision |
| --- | --- | --- |
| #169 | Reserved internal namespace name | `_internal` (leading underscore marks "not user-facing"; the prompt namespace keeps that name). |
| #170 | Extract shared code vs. duplicate per crate | `crates/tc-common` holds the small helpers (`expand_path`, state-dir access); the cdylib ABI in `cli-core-types` / `srv-core-types` is unchanged. |
| #177 | Lock storage for remote editing | In-memory on the server, released on disconnect; a restart clears locks and clients re-lock on the next `edit`. |
| #178 | Hand-written vs. generated server packet table | Generated from `packets.yaml` by `cmd-gen`; `packets.lock` records the snapshot and a unit test fails when the two drift. |
| #180 | Can user dictionaries override built-in text? | Yes. User entries win over the compiled dictionary; `translation reload` re-reads them without a restart. |
| #181 | Where plugins come from | Local `plugins/` directory first, GitHub Releases of `plugins-<os>-<arch>` as an optional fallback; layout `plugins/<name>/<version>/<dylib>` plus `manifest.toml`. |
| #182 | Update channel semantics | `stable` (default), `beta`, `nightly`; `core`/`cli-core`/`srv-core` target the host program and are reserved plugin names. |
| #183 | Website hosting | Separate repository `HFunction2013/terminal-chat-web`, plain PHP, feedback endpoint set via `setg FEEDBACK`. |
| #184 | Website feedback endpoint now or later | Implemented in this round, alongside the client/server mirroring. |
| #185 | GUI toolkit | `egui`/`eframe` behind the optional `enable-gui` feature; the GUI reuses core state and the registry snapshot, and has no separate harness. |
| #180 (late) | Single `translations.toml` vs. a directory of files | Both: `<data dir>/translations/*.toml` loads first, `<data dir>/translations.toml` last so the single file wins for the same key; `TC_TRANSLATIONS_DIR` pins the directory and disables the single-file form. |
| #184 (late) | Where the reported server version comes from | Live `status` channel (`offline` when not connected, `unknown` when the server does not answer) rather than a handshake snapshot, so the report always reflects the server actually in use. |
| #150 | Per-issue test layout | One physical file per issue under `crates/tester/src/issue/cases/`, function-level tests stay in the owning crate, REPL and TUI scenarios labelled separately. |

## 2026-12-23 sweep (#206–#215)

Decoded checklist: `docs/backlog/2026-12-23-checklist.md`. The items below are
proposed defaults; they stay listed here until the reporter confirms or corrects them.

| Issue | Question / ambiguity | Proposed default |
|---|---|---|
| #206 | Where the notification stack / dynamic entries live and how TUI/GUI read them. | All notification state is in `cli-core` (`notifications.rs`): static stack entries get a monotonic id, `!!` prefixing is core-owned, dynamic entries are upserted by string id and not pushed until `notify_finish`; host reads `get_notifications` / `get_dynamic_notifications` snapshots every frame and calls `remove_notification` / `toggle_notification_expand`. |
| #206 | Right-side bar sizing and preview behavior. | TUI bar is 34 cells (GUI side panel 34 cells + margin); collapsed entries wrap at 30 cells to at most 3 lines and put `…` on the third line; entries with 3 or fewer lines ignore single-click expansion; `X` is a separate left control; double-click opens full text in an info dialog. |
| #206 | Dynamic status-bar progress ids and hide switch. | Upload/download share fixed dynamic ids `upload` / `download` and render `Uploading.../Downloading... (x%)`; `SHOW_NOTIFICATION` (default on) controls badge + dynamic line + right bar, toggled by `ui component add|remove notification` and the View menu; empty `notify_finish` text just cancels. |
| #207 / #213 | The checklist says both "keep all UI code in one crate" (E.4) and "do not put all GUI+TUI UI logic in one crate" (B.9). | Shared registration API and state live in `cli-core`; TUI-specific code stays in the `tui` module, GUI-specific code in the `gui` module. Plugins register once against the shared core API so a View author writes one TUI+GUI path. No new shared UI crate. |
| #214 | Executable app icon asset. | Decided: the reporter supplied the 1888×1344 image; it is cropped to the full rounded-square body, keeping the light outer frame, removing only the white background outside the rounded corners (transparent alpha), and saved as the sole checked-in `docs/images/icon.png` (1024×1024 RGBA). The `icon-build` crate generates `icon.ico` (16–256 px PNG frames) and `icon.icns` (TOC + PNG chunks) at compile time via `build.rs`; no ICO/ICNS files are committed. Windows embeds the generated `icon.ico` into both `tccli.exe` and `tcsrv.exe`; macOS archives copy the generated `icon.icns` in each archive; Linux bare executables skip embedding and ship the PNG. |
| #207 | B.11 "a new View is backed by a remote file system" — exact vendor file semantics. | Implemented without a separate filesystem abstraction: plugins create/attach Views and register output-area text components in the core registry; content still comes from the existing remote file commands. If a concrete vendor file model is specified later, add a View file root on top of this registry. |
| #210 | E.11 status-bar timestamp default: raw vs human-readable. | Default human-readable; click toggles to raw timestamp and back. |
| #209 | D.1 `PREFER_NAKED_COMMANDS`: which form marks a literal message. | Resolved 2026-12-25 by the reporter ("待定项目全部同意"), clarified 2026-10-20: the prompt is `>` (`tc>` in the REPL) and `/` is the command prefix, always marking a command. Default **off** = bare input (without `/`) is a literal message to the whole current frequency; **on** = bare input is a command too, `/` still marks a command, and a leading `-` is the literal message. D.2 inline `KEY=value` prefix at the start of a command applies for that one command and is restored afterwards (unknown key → code 105; prefix with no command → code 103), and only registered option keys are accepted. D.3 `PREFER_EXTERNAL_EDITOR` default **off** = TUI/GUI open a scrollable multi-line form for `msg`/`reply`/`schedule_msg` message fields (`ui_field_kind::MULTILINE`, Enter newline, Ctrl+Enter submit, Esc cancel); **on** = external editor as before. The REPL has no form surface and always uses the external editor. |
| #214 | E.13 preview release as pre-release. | Verified: `release.yml` already sets `prerelease: true`; no behavior change. |
| #210 | E.10 should the whole status-bar `sound`/`quiet` segment be dropped? The segment currently renders the `sound` label when unmuted and `quiet` when `QUIET` is on (it is wired to the QUIET option, not unused code). | Resolved 2026-12-25 by the reporter: "sound 直接关，label 加 invalid" — the whole segment is gone (neither `sound` nor `quiet` renders); the label idea itself is invalid/retired. `QUIET` still silences pushes, it just no longer shows a status-bar word. |
| #212 | E.8 Ban/unban `ja-jp` gap audit. | Audited clean: every Ban/unban key already has a `ja` entry in the four dictionaries; `ja-jp` maps to `ja` internally. No translation gap. |
| #208 | §C.2 "terminated" path: the repo had `plugin unload` and `tcpm uninstall` but no `plugin terminate`. | Added `plugin terminate <PLUGIN_NAME>` (unregisters + `saved_instance_clear`); `tcpm uninstall` also clears the saved instance; `plugin unload` / `namespace unload` keep it. |
| #208 | §C.6 "user only marked offline": how to represent offline when `PresenceStatus` has no OFFLINE value. | Keep the proto unchanged: on session close `srv-standard` sets `UserProfile.online = false` (freq membership kept), pushes a `[presence:<freq>] <who> offline` notification to the other freq members, and on open sets `online = true` again. `background`/`interact`/`foreground` no longer call `leave_freq`; `kill` only drops the local background entry and sends no RPC. |
| #208 | §C.3–C.5 what each side stores in `saved_instances/`. | `cli-standard`: `received_messages` (last 500 received notification lines, recorded even under `QUIET`) and `macros` (migrated from the legacy workspace `macros.txt`). `srv-standard`: `state` (YAML of freqs/users/last_speaker + unread notification backlog) and `vfs_index` (VFS index; legacy `index.yaml` is the fallback when core hooks are unavailable). Client base dir follows `cli-standard`'s `base_dir()` (honors `PORTABLE`); server base is `TC_SRV_DATA_DIR` / `~/.terminal_chat/server`. |
