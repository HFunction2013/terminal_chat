# Handwritten checklist status

Per-item status after the current implementation sweep. `implemented` means the
listed behavior is present with tests or documented verification; `partial`
means the core path exists but a follow-up remains tracked in its issue.

| Items | Issue(s) | Status | Note |
| --- | --- | --- | --- |
| 1-3 | #149-#151 | implemented | Issues created, test layout documented, sweep recorded here |
| 4 | #169 | partial | `type` schema field and reserved `_internal` convention; feature-flag build matrix still tracked |
| 5-6 | #153-#159 | implemented | Completed and closed in earlier rounds |
| 7 | #170 | partial | Shared types already in core-types; remaining dedup inventory in issue |
| 8-14 | #160-#163, #171 | implemented | Hooks, shutdown notice, init options, pb_len removal, aliases |
| 15 | #150 | partial | Per-issue scenarios tracked in `crates/tester/src/issue/scenarios.rs`; physical split tracked in issue |
| 17 | #164 | implemented | Plugin search order and `plugins/` release staging |
| 18, 22 | #165 | implemented | Default rc header, `#If mode`, brace scoping, parser tests |
| 19 | #177 | partial | In-memory lock model chosen; protocol/client wiring tracked in issue |
| 20 | #174 | implemented | Sidebar/statusbar toggles, View menu filtering, tui component commands |
| 23 | #178 | partial | `packets.yaml` pipeline tracked in issue |
| 24 | #179 | implemented | `tcmd` scaffold and plugin generator |
| 25 | #183 | partial | Website tracked in separate repository issue |
| 26 | #181 | partial | `REGISTRY` option and release staging done; tcpm-srv/dev ecosystem tracked |
| 27 | #182 | implemented | Channels, host target, reserved names |
| 28 | #184 | partial | Endpoint upload + server mirror channel done; TUI confirm/crash recall tracked |
| 30 | #186 | implemented | README and three-layer docs synced |
| 31 | #166 | implemented | `PORTABLE` data dir |
| 32-33 | #167 | implemented | `source` / `mksource` |
| 35 | #176 | implemented | Release profile size optimization |
| 36 | #173 | implemented | Registered click text + double-click command, single/double click dispatch |
| 39-40 | #180 | partial | Translation override loader tracked in issue |
| 41 | #185 | partial | `enable-gui` feature skeleton and release matrix tracked in issue |
| 42, 44 | #172 | implemented | Startup state hooks wired through animation and rc phases |
| 45-46 | #175 | implemented | Connect grouped form; shared form/path field pipeline |
| 47 | #150 | partial | GUI reuses TUI harness; per-issue files tracked in issue |

Missing or partial items remain open in their dedicated GitHub issues (#150, #169, #170,
#177, #178, #180, #181, #184, #185).
