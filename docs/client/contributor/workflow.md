# Contributor Workflow

This page covers the build/test/CI commands, code conventions, generated-code rules, and the branch/issue workflow for changes to the framework itself.

## Toolchain

- Rust edition 2024, rustc 1.93+ (see root `Cargo.toml` `rust-version`).
- Workspace lints: clippy `missing_safety_doc` is allowed; keep new code warning-free.
- Formatting is enforced by `rustfmt` (`rustfmt.toml` at the root).

## Build & check

Run from the repository root:

```sh
# Format check (CI runs this)
cargo fmt --all -- --check

# Lint (CI runs this)
cargo clippy --workspace --all-targets --locked

# Type check (CI runs this)
cargo check --workspace --all-targets --locked
```

Per-crate check:

```sh
cargo check -p cli --locked
```

## Tests

```sh
# Whole workspace
cargo test --workspace

# Single crate
cargo test -p cli
```

CI runs `cargo test --workspace --locked -- --test-threads=1`: unit/harness tests run single-threaded because several `cli-core` tests share global registries and dictionary state. Doc-tests are disabled for `edit-tui` in its manifest (its vendored examples reference an internal `edit` alias not linked in the doctest harness).

Heavy or large test suites and full workspace builds should be run on a GitHub Actions runner, not the local sandbox. Keep local work to lightweight edits, checks, and targeted crate tests. If load spikes, first look for a self-inflicted busy loop or runaway process before blaming the toolchain.

## Dev launcher

Release packages use the workspace `[profile.release]`: full LTO, `panic = "abort"`, symbol stripping, `opt-level = 3`, one codegen unit. Artifact sizes are compared by building `cargo build --release --locked -p cli -p srv -p cli-core -p srv-core -p cli-standard -p srv-standard` before/after changes; there is no hard size gate.

The `tester` crate is a dev-only helper (not shipped in release archives) that launches server/client instances in separate terminal windows. Before spawning any instance it runs `cargo build --workspace` so the runtime-dlopen'd core/standard cdylibs are rebuilt; a bare `cargo run -p cli` / `-p srv` does not pick up changes to those libraries, since they live outside the host crate's cargo build graph. It then launches the built `target/debug/cli` / `target/debug/srv` binaries directly. `tcmd` is the cross-platform dispatcher for the `tester` workflows; use `scripts/tcmd.sh` / `scripts/tcmd.bat` / `scripts/tcmd.ps1` (or the root `tcmd.*` wrappers). The legacy Cargo aliases delegate to `tcmd`:

```sh
scripts/tcmd.sh test -- --count 2 --tui   # start the server, then open N auto-connected clients
scripts/tcmd.sh server -- --port 50051    # start the server in the foreground
scripts/tcmd.sh client -- --count 2       # open N clients; assumes the server is running
scripts/tcmd.sh plugin new my-plugin my-ns --cli   # scaffold a client plugin under crates/plugins/ (add --srv for a server skeleton)
```

The client's `--auto-connect` flag replays the startup seed: fill `127.0.0.1:50051` and a random `hfxx` nickname only when unset, then connect. It is opt-in; debug builds no longer connect automatically.

### Issue regression suite

`tester issue` keeps one regression scenario per closed issue, so a fixed bug cannot quietly come back. Scenarios live in `crates/tester/src/issue/scenarios.yaml` or the sibling `scenarios/` folder (same-stem folder split, recursively merged in relative-path order; file and folder cannot coexist), parsed at runtime by `crates/tester/src/issue/scenarios.rs`; each row names `issue`, `title`, `kind` (`live`, `cli`, `unit`, `source`) and the kind-specific fields (`check`, or `pkg`/`target`/`filter` plus optional `features`, or `file`/`needle`/optional `present`). Keeping the table in YAML makes it easy to see which issues are covered and which are not.

```sh
cargo run -p tester -- issue list                  # scenario table (id, kind, title)
cargo run -p tester -- issue run                   # build the workspace, run everything
# CI runs this same `tester issue run -k` command on every Linux/macOS/Windows matrix entry.
# GUI unit scenarios pass `features: [enable-gui]`; Linux CI installs the X11/Wayland headers first.
cargo run -p tester -- issue run 12 130            # selected issues only (all scenarios for those issues)
cargo run -p tester -- issue run --no-build -k     # reuse the last build, keep going on failure
```

Each closed issue also gets a standalone file under `crates/tester/src/issue/cases/<issue>-tracked.rs` (from #149 on). The file itself is a `#[test]` that asserts the issue still has its scenario row and that the row's front-end classification is coherent, so deleting a regression turns into a failing unit test rather than a quietly shorter table.

Scenarios carry a front-end label, and the run report counts them separately (`#150`):

| Front-end | Meaning |
| --- | --- |
| `repl` | Drives a real `cli` process (`Live` / `Cli` kinds). Says nothing about TUI behaviour. |
| `tui` | Runs a headless TUI unit test (`tui::tests::*` in `cli`, or an `edit-tui` test). |
| `both` | Sits below the front-ends: core behaviour, an `edit-tui`-independent unit test, or a source contract. Holds for every build. |

The GUI needs no category of its own: it renders the same registry snapshot the TUI harness asserts, so GUI coverage is TUI coverage plus the `--gui` feature-gate checks.

A scenario is one of four kinds:

| Kind | What it does | Used for |
| --- | --- | --- |
| `Live` | Starts a `cli` process, connects it to a shared `srv` started on a free port, and asserts on the text the user would see. Server-side features, pushes, and anything that needs a real peer | Frequencies, messaging, calls, moderation, the remote VFS, upload/download |
| `Cli` | Starts a `cli` process without a server and asserts on local behaviour | Workspaces, logs, banners, namespace load/unload, `shell` |
| `Unit` | Looks the test up in the output of one `cargo test` run per package/target | TUI, completion, sidebar, i18n and core registry behaviour that the in-memory `Tui` harness already covers |
| `Source` | Reads a file and checks a marker is present (or absent) | Structural contracts: removed plugins, release archive layout, crate wiring |

Design notes worth keeping when adding scenarios:

- Each scenario drives the real `target/debug/srv` and `target/debug/cli` binaries. Nothing is re-implemented in the test, so an assertion matches what a user sees.
- Every child process gets a private `HOME` under the suite's temp root. The server persists its virtual filesystem and the client persists workspaces and history, so a shared home makes runs order-dependent ("already exists", stale workspaces).
- The client echoes every typed line as `tc> /<line>` in pipe mode, and the harness strips those lines before matching; otherwise an assertion would match its own command. Prompt/banner checks use `run_with_echo`.
- Commands are also retried when the REPL answers `Previous command still running`, because tests type faster than the serial worker finishes.
- `Unit` scenarios resolve to a full module path (`tests::name`, `tui::tests::name`) and the run fails when the name disappears, instead of silently running zero tests.

### Test isolation

Tests that share static stub state (command stubs, call counters, registered option/global fixtures) must hold the shared test lock (`OPT_TEST_LOCK` in `crates/cli/src/tui/tests_1.rs`) so parallel cases do not pollute one another. When a test passes in isolation but fails intermittently in the full suite, check for a shared static missing this lock first.

### Headless / no-pty harness

Unit and harness tests must run without a real terminal, pty, or network connection. FFI callbacks are replaced with in-test stubs; the Tui is constructed in memory (arenas/framebuffer only) and never enters raw mode, the alternate screen, or reads a real tty. Snapshot tests feed a synthetic `Resize` input and read node text, layout rects, and the focus path from the framebuffer. The only child processes in tests are the locally built `neo-lolcat` binary under piped stdio; they do not require a pty.

Do not add a test that depends on an interactive terminal, a live two-client session, or a listening socket; those stay manual or runner-only.

## CI

`.github/workflows/ci.yml` runs on every push and PR, across a matrix:

- `ubuntu-latest` x86_64
- `macos-15` aarch64
- `macos-15-intel` x86_64
- `windows-latest` x86_64

Each job runs `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked`, `cargo check --workspace --all-targets --locked`, and `cargo test --workspace --locked`. Pre-commit hooks run the workspace check before each commit.

### Known non-regressions

Do not treat the following as failures introduced by your change:

- AArch64 runners occasionally queue and cancel; re-run the job rather than reading it as a regression.
- Pre-existing clippy warnings in auxiliary crates are not gated as errors (`-D warnings` is not set); do not add new warnings.

## Release

`.github/workflows/release.yml` triggers on pushing a `v*` tag.

- A `build` job runs a six-platform release matrix (Linux x86_64 on `ubuntu-latest`, Linux arm64 on `ubuntu-24.04-arm`, macOS arm64/x86_64, Windows x86_64/ARM64), builds the release binaries plus the REPL-only and GUI client variants, and stages four archives per platform: client, server, standalone `tcpm-dev`, and the plugin registry bundle. Linux jobs install the X11/Wayland development headers before building the GUI client.
- **cli archive**: default REPL+TUI client plus `cli/repl-only/` and `cli/gui/` variants, `cli_core` and `cli_standard` dynamic libraries, the user documentation under `docs/user/`, plugin-developer documentation under `docs/developer/`, `LICENSE`, `README.md`, and `docs/images/*.png`.
- **srv archive**: the `srv` host binary, `srv_core` and `srv_standard` dynamic libraries, the server guide under `docs/server/`, `LICENSE`, and `README.md`.
- A `publish` job collects every platform archive and creates a pre-release. Release notes live under `docs/release-notes/<tag>.md` and are passed to the release via `body_path: docs/release-notes/${{ github.ref_name }}.md`.
- The workflow also supports `workflow_dispatch` with a `tag` input to rebuild or supplement the assets of an existing release tag (`overwrite_files: true`) without moving the tag.
- **Application icon**: `docs/images/icon.png` is the only checked-in source icon (the README shows it); it keeps the supplied light outer frame and removes only the white background outside the rounded corners (alpha=0). The `icon-build` helper generates `icon.ico` (16–256 px PNG frames) and `icon.icns` (TOC + PNG chunks) into `$OUT_DIR` from that PNG during compilation via `crates/cli/build.rs` and `crates/srv/build.rs`; no ICO/ICNS binaries are committed. Windows builds embed the generated ICO into `tccli.exe` and `tcsrv.exe` with `winresource`; macOS archives copy the generated ICNS from `target/release/build/*/out/icon.icns` to the package root. Bare Unix executables cannot embed an icon on Linux, so that target falls back to shipping the PNG only. Both packages include all `docs/images/*.png` because the packaged `README.md` references the icon and screenshots.
- Example-only plugins (`example`) are not shipped in the archives. Cargo dep-info `*.d` files are removed from the staging tree before archiving; only binaries, shared libraries, documentation, `LICENSE`, and `README.md` ship.

## Generated code rules (`cmd-gen`)

- Command skeletons live under `crates/plugins/<plugin>/src/commands/` and are generated from `commands.yaml` by `cmd-gen`:

  ```sh
  cargo run -p cmd-gen -- plugins/<plugin>
  ```

- Generated files carry the `// NOT-MODIFIED-TAG: …` header. **If you hand-edit a generated file, delete that tag** so the next regeneration does not overwrite your changes.
- New command directories follow the generated layout; do not hand-write an aggregated `mod.rs`.
- `build.rs` uses `yaml2cmd-build` to produce the clap `Command` (`command.rs` in `OUT_DIR`) from the same YAML.

## Localized strings (i18n)

- Host dictionaries stay at the top level: `crates/cli/translations.toml` (host cli) and `crates/srv/translations.toml` (host srv handshake). Each plugin keeps its own dictionary at its root as `translations.toml` (next to `commands.yaml`). Any such YAML/TOML config may instead be a same-stem sibling folder (`translations/`, `commands/`, `scenarios/`), merged recursively by `crates/tc-config` with `foo.yaml` and `foo/` mutually exclusive; files at or above ~1000 lines should be split into such a folder. Four languages are kept: `en` (English, required), `zh` (Simplified Chinese / `zh-cn`), `zh-tw` (Traditional Chinese) and `ja` (Japanese). Add a `[key]` section with `en` plus the optional `zh`, `zh-tw`, `ja` columns; a missing column falls back along the per-language chain to English.
- The plugin lookup module is generated at build time: `build.rs` reads `translations.toml` through `i18n-build` and writes `trans.rs` into `$OUT_DIR`; nothing generated is checked in. Never commit a `src/trans.rs`. Host/srv code looks strings up through its generated module; a cli-side plugin reports its compiled-in entries to core with the five-argument `register_i18n_entry` hook during `on_init_plugin`, and resolves them later through `lookup_i18n`. The srv-standard plugin keeps its messages in its own generated module and does not report to core. Dictionary entries are owner-scoped and dropped on plugin unload. Placeholders (`{user}`, `{ip}`, `{target}`…) are filled by the caller with `replace` / `format!`.
- Language resolution on the client: global option `LANGUAGE` first, then the environment in order `LANGUAGE` → `LC_ALL` → `LC_MESSAGES` → `LANG` (Windows falls back to the system preferred UI language), then English. Locale segments are lowercased, `_` normalized to `-`, and `.UTF-8`/`@` suffixes stripped before alias matching; a `:`-separated list takes the first non-empty segment. The server resolves its own process locale only. Unknown keys echo the key itself, so a typo surfaces at lookup time rather than panicking.
- Locale codes and aliases: `en-us` accepts `en`/`en_US`; `zh-cn` accepts `zh`/`zh-hans`/`zh_CN`; `zh-tw` accepts `zh-hant`/`zh-hk`/`zh-mo`/`zh_HK`; `ja-jp` accepts the short `ja` and `ja_JP`. Fallback chains: `ja-jp` → `zh-tw` → `zh-cn` → `en`; `zh-tw` → `zh-cn` → `en`; `zh-cn` → `en`; `en` is the final default.

## Adding a crate

1. Create the crate under `crates/` (or `crates/plugins/` for a plugin).
2. Add its path to the root `Cargo.toml` `[workspace] members`.
3. For a plugin cdylib, set `crate-type = ["cdylib"]` and wire the metadata/entry functions per the [developer contract](../developer/plugin-contract.md).

## Branch and issue workflow

- Open an issue before fixing a discovered problem; implement the fix, then close the corresponding issue.
- Reference the issue number in the commit message and close-out comment so commits and closures map to specific issues.
- Keep the working branch in sync with the base branch; push and let CI run. Per project preference, do not block on CI after pushing — review the previous run's conclusion before the next push.

## Documentation updates

After a code change, check whether `README.md` and the three documentation layers need to stay in sync:

- `docs/client/user` / `docs/server/user` — concepts and usage per side
- `docs/client/developer` / `docs/server/developer` — plugin API and hooks per side
- `docs/client/contributor` / `docs/server/contributor` — architecture and implementation per side

When behavior, commands, hooks, or crate layout change, update the matching docs in the same change rather than leaving a follow-up.

For i18n changes specifically:

- Adding or renaming a dictionary key means touching every dictionary that owns it — host `crates/cli/translations.toml` / `crates/srv/translations.toml`, and the plugin `translations.toml` — keeping all four columns (`en`, `zh`, `zh-tw`, `ja`) consistent; an empty non-`en` column is allowed only until the translation lands, and it resolves through the fallback chain rather than failing.
- After editing a plugin `translations.toml`, just rebuild the crate; `build.rs` regenerates `$OUT_DIR/trans.rs`. Validate the file with `python3 scripts/validate_schemas.py`.
- Any change to a locale code, alias, resolution order, fallback chain, or FFI language ordinal must be reflected in the [i18n section](architecture.md#9-internationalization-i18n), the [hooks reference](../developer/hooks.md#i18n-dictionary), and the [user guide](../user/README.md#interface-language).
