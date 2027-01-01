# AGENTS.md

Operating notes for agents and contributors working in this repository. Read this
before changing code; it records settled decisions, ownership rules, workflow
conventions and known pitfalls that are easy to rediscover the hard way.

## Repository layout

- `crates/cli` — client host binary (`tccli`), REPL + TUI entry points, terminal hooks.
- `crates/cli-core` — client core `cdylib`; command registry, options registry, UI registry,
  session/global settings, network codec, push queue, i18n storage.
- `crates/cli-core-types`, `crates/cli-core-macros` — shared FFI types and the `hook_macro`
  attribute used to export C ABI functions.
- `crates/srv` — server host binary (`tcsrv`), accept loop, startup config, logging.
- `crates/srv-core` — server core `cdylib`; sessions, channels, packets, pusher, plugins.
- `crates/plugins/cli-standard`, `crates/plugins/srv-standard` — built-in client/server plugins.
- `crates/plugins/example` — minimal plugin scaffold for reference.
- `crates/protos/standard-protos` — protobuf message definitions compiled with `prost`.
- `crates/net-frame` — shared frame codec (handshake + AES-256-GCM session frames).
- `crates/tc-config` — shared YAML/TOML config loader supporting optional recursive folder splits.
- `crates/helper/cmd-gen` — code generator producing command skeletons from `commands.yaml`.
- `crates/helper/i18n-build` — builds the host dictionary modules from host crate `translations.toml`.
- `crates/edit-tui`, `crates/lsh`, `crates/sl-rs`, `crates/neo-lolcat`, `crates/rs-fortune` —
  editor terminal UI and supporting crates.
- `crates/tester` — headless integration harness; `issue` scenarios live in
  `crates/tester/src/issue/scenarios.yaml` (or a sibling `scenarios/` folder) and run
  against shared server and client instances with isolated HOME directories.
- host dictionaries: `crates/cli/translations.toml`, `crates/srv/translations.toml`; four languages
  `en-us`, `zh-cn`, `zh-tw`, `ja`. Plugin dictionaries live in each plugin root as
  `translations.toml`.
- `schemas/` — JSON schemas for `commands.yaml`, `tcsrvinit.toml`, `translations.toml`.
- `docs/client|server/<user|developer|contributor>` — three-layer documentation.

## Settled decisions (do not re-litigate)

- Presence command is `status`; the old name `away` stays as an alias. The RTT probe is `ping`.
- Command conflict policy defaults to `3`: when two plugins mount the same command, the later
  plugin fails to mount at namespace mount time. The plugin remains loaded but unmounted; the
  sidebar marker is not shown for it.
- `.tcclirc` semantics: one command per line; lines starting with `#` are comments
  (`#Ifx` / `#If: note` stay comments); inline `#` is part of the argument; no continuation
  lines. `#If <expr>` gates the next command or brace block: case-sensitive `mode=repl|tui|gui|ui`
  atoms (`ui` matches TUI and GUI together; `mode=tui` is TUI-only, `mode=gui` is GUI-only)
  combined with case-sensitive `Not`/`And`/`Xor`/`Or` (`Not` > `And` > `Xor` > `Or`,
  left-associative) and parentheses. A malformed expression warns
  (`file:line: invalid #If expression: ...`) and skips the gated command. Command-level `type`
  lists use the same `repl`/`tui`/`gui`/`ui` items (`ui` cannot be mixed with `tui`/`gui`) and
  are enforced at runtime by cli-core for dispatch and completion as well as by cmd-gen's
  `enable-tui` compile gate. A failing line reports `file:line: command (message)` and execution continues.
  `~/.tcclirc` is read first, then `./.tcclirc` (later wins). The seeded file contains the
  order-independent lowest-priority header directives `# default mode = REPL` and
  `# Initial plugin = cli-standard`, followed by `namespace load std`; std is no longer mounted
  implicitly. Explicit `--gui`/`--tui` CLI flags override the rc default mode; invalid directive
  values warn and are ignored, and directive comments never execute as commands.

## Workflow rules

- Code, comments, commit messages and issue bodies are English; user-facing replies in chat
  are Chinese.
- GitHub operations use the `gh` CLI only; do not use GitHub MCP tooling.
- File a GitHub issue first, implement the fix, then close the issue; the commit and close
  action reference the issue number.
- Prefer opening a PR over merging locally with fast-forward.
- License is MIT by default. Repo topics, README and description must stay in place.
- Commit often. Before committing, run `cargo fmt --all`; the pre-commit hook also runs
  clippy and `cargo check --workspace --all-targets --locked`.
- Heavy builds and large test suites run on GitHub Actions, not in the local sandbox. The
  local sandbox is for light edits and inspection. After pushing, do not block on CI; check
  the previous run before the next push.

## Architecture and ownership rules

- The host loads core and plugins as `cdylib` through `libloading`; cross-crate calls go
  through the C ABI defined in `cli-core-types` / `srv-core-types`.
- When a plugin unloads, deregister every item it owns: option keys, menu items, form
  specs/fields, sidebar entries, bottom fragments, per-frame callbacks, namespaces, global
  command table entries — and call its `on_shutdown_plugin`. Ownership is tracked in core
  context; do not change FFI registration primitive signatures. Persisted aliases are user
  config and must not be deleted on unload.
- Background backfill polling (member list, session list, plugin list) updates the sidebar
  snapshot only; it must not echo anything into the output area.
- Command-line input: the prompt is `>` (REPL `tc>`) and `/` is the command prefix, not part of
  the prompt. `/` always starts a command; with `PREFER_NAKED_COMMANDS` off (default) bare input
  is a literal message to the current frequency, while with it on bare input is a command too
  and a leading `-` is a literal message. TUI/GUI completion accepts `/`-prefixed lines and
  nested subcommand paths (`ui component`); sidebar single click inserts text/command prefill,
  double click activates the section action (GUI must test `double_clicked()` before
  `clicked()`); the GUI status-bar `N [count]` badge is right-aligned and toggles the
  notification bar.
- Command forms are unified multi-field dialogs: all fields are painted in one popup (TUI and GUI), every command with value-taking arguments gets an automatic form derived from `commands.yaml` unless a hand-written spec overrides it, and nested command paths must match in the form registry. Do not reintroduce single-field staged dialogs; `connect` uses its five-field form (server, nickname, verify certificate, CA certificate, masked server password).
- Completion candidates reuse the existing sidebar/core snapshot (member names, plugin names,
  namespaces); do not rebuild a separate candidate source and do not fall back to
  `NoCompletion` for those cases.
- `App::cycle_completion` owns completion activation for TUI prompt, TUI form fields and both
  GUI paths: inactive first Down highlights candidate 0, inactive first Up highlights the last
  candidate, and later presses wrap with `comp_scroll` following. Never pre-set
  `completion_active` before calling it; keep real key-dispatch regression tests for prompt and
  form dialogs in both TUI and GUI.
- Network encryption lives in the shared send path: the handshake is plaintext with ephemeral
  X25519 keys, then all frames are AES-256-GCM. Plugins never encrypt or touch plaintext on
  the wire themselves. `VERIFY_SERVER_CERTIFICATE` (default off) enables server X.509
  certificate + transcript-signature verification in the handshake; server cert/key come from
  `[certificate]` in `tcsrvinit.toml`, optional CA bundle from `SERVER_CA_CERTIFICATE`; optional `[access].password` is validated over the encrypted post-handshake `AUTH_REQUEST`/`AUTH_RESPONSE` frames and supplied by `SERVER_PASSWORD`.
- Generated command skeletons come from `commands.yaml` via cmd-gen. If a generated file is
  hand-edited, remove the `NOT-MODIFIED-TAG` header line. New command directories follow
  the cmd-gen convention; do not hand-write the aggregate `mod.rs`.

## Testing

- Issue scenarios live in `crates/tester/src/issue/scenarios.yaml` or the sibling
  `scenarios/` folder (parsed at runtime by `scenarios.rs`); each issue has its own test
  entry with a link to the issue. Function-level unit tests belong to the owning crate.
- All YAML/TOML configs (`commands.yaml`, `translations.toml`, `scenarios.yaml`,
  `tcsrvinit.toml`) support replacing the file with a same-stem sibling folder; nested
  folders merge recursively in relative-path order, file and folder cannot coexist, and
  configs at or above ~1000 lines must be split. Validate with `python3 scripts/validate_schemas.py`.
- After touching hooks, build `cli-core`/`srv-core` and run `python3 scripts/check_hook_exports.py`.
- `tcmd test` excludes `tester`/`tcmd` from the workspace build on Windows to avoid locking its
  own executables; CI runs the full platform matrix and runs `cargo run -p tester -- issue run -k` (including GUI unit scenarios under `enable-gui`)
  (all 251+ scenarios) on every platform.
- Prefer the headless harness (in-memory TUI arena/framebuffer + stubbed FFI callbacks) over a
  real pty/raw mode/alt-screen. Host-side command dispatch, registry menus/sidebar/forms,
  completion and snapshot backfill can be asserted headlessly.
- Boundaries that still need a real environment: plugin cdylib command body execution,
  dlopen core symbols, Win32 system language, process self-relaunch `exec`.
- TUI and REPL scenarios are tracked separately; GUI reuses the TUI harness and has headless
  egui layout/input tests in `crates/cli/src/gui/imp_tests.rs` (widget rects, pointer clicks,
  menu text colors).

## Common commands

```sh
# Build everything
cargo build --workspace

# Issue regression suite (skip a fresh build when the binaries are current)
./target/debug/tester issue run --no-build [-k <id> ...]

# Unit tests
cargo test --workspace --no-fail-fast

# Validate config schemas
python3 scripts/validate_schemas.py
```

Server data dir: `TC_SRV_DATA_DIR` when set, otherwise `$HOME/.terminal_chat/server`.
Server logs: `<data>/logs/<YYYY-MM-DD>/<pid>-<HHMMSS>.log`.

Global/session options in use: `SERVER`, `PORT`, `USERNAME`, `LANGUAGE`, `QUIET`,
`COMMAND_CONFLICT_POLICY`, `VERIFY_SERVER_CERTIFICATE`, `SERVER_CA_CERTIFICATE`, `SERVER_PASSWORD`,
`TC_SRV_DATA_DIR`, `TC_SRV_LOG_LEVEL`.

## Known pitfalls

- Hand-built `printf ... | ./target/debug/tccli` pipelines hide plugin command output;
  built-in host commands still show. Assert plugin behavior through the tester `Client`
  harness, not a raw pipe.
- `gh issue close` has no `-c/--comment` flag: comment first with `gh issue comment`, then
  close. `gh issue view` may emit a Projects-classic deprecation warning; use
  `gh api repos/<owner>/<repo>/issues/<N>` to read raw title/body.
- `gh run view --log-failed` can return empty; fetch job logs through
  `gh api .../actions/jobs/<job_id>/logs`.
- When multiple tests share the `TC_SRV_DATA_DIR`, serialize them with an env-lock Mutex to
  avoid data-dir races.

## Documentation

- Keep README and the three-layer `docs/<client|server>/<user|developer|contributor>` set in
  sync after every code change: new options, commands, plugins, config files and release
  artifacts must be documented.
- The edit TUI contributor documentation defers to the upstream microsoft/edit project for
  editor internals; `crates/edit-tui` currently tracks upstream commit
  `c1c3a5437206fd9a929274532968cfd31455386f` and its local-only patches are listed in
  `docs/client/contributor/edit-tui.md`.
