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

All items in this sweep are implemented; the issues that tracked them (#150, #169, #170,
#177, #178, #180, #181, #184, #185) are closed with a summary comment. Remaining gaps, if
any appear later, are tracked as new issues rather than reopened ones.
