<img src="docs/images/icon.png" alt="Terminal Chat icon" width="96" align="right">

# Terminal Chat

A terminal chat tool written in Rust. The client provides three front ends over one shared core — a REPL, a full-screen TUI, and a native-widget GUI that mirrors the TUI layout — while the server relays messages, frequencies (channels), calls, and remote file operations over TCP. The whole system uses a layered **host + core library + plugin** architecture; commands, menus, forms, sidebar entries, and the status bar are all registered and driven by plugins.

- Language: Rust (edition 2024, rustc 1.93+)
- Localization: four built-in UI languages — English (`en-us`), Simplified Chinese (`zh-cn`), Traditional Chinese (`zh-tw`), Japanese (`ja-jp`) — with locale alias matching, environment/option resolution, and a per-language fallback chain to English; the client switches at runtime with `setg LANGUAGE …`
- Protocol: custom frames (1-byte frame type + u32 big-endian length prefix + [prost](https://github.com/tokio-rs/prost) encoding); no gRPC/tonic dependency
- Transport encryption: the handshake is plaintext and carries ephemeral X25519 public keys; both sides derive directional AES-256-GCM session keys with HKDF-SHA256, and every later frame is encrypted inside the shared frame codec (`crates/net-frame`), so plugins never touch plaintext on the wire
- Plugin mechanism: `cdylib` dynamic libraries exposing a C ABI via `safer-ffi`/`hook_macro`, loaded by the host through `libloading`
- License: MIT

## Screenshots

All four screenshots below come from one live session: `alice` and `bob` in the TUI, `carol` in the REPL and `dave` in the GUI share the same frequency `0.75` and the same command history format.

| REPL | TUI |
| --- | --- |
| <img src="docs/images/repl.png" alt="REPL" width="100%"> | <img src="docs/images/tui.png" alt="TUI" width="100%"> |

| TUI command history popup | GUI |
| --- | --- |
| <img src="docs/images/tui-history.png" alt="TUI history popup" width="100%"> | <img src="docs/images/gui.png" alt="GUI" width="100%"> |

The GUI draws the same menu bar, sidebar, chat log, input line and status bar as the TUI — every region that the TUI paints with its own widgets is a native window control here, and the key bindings (`Shift+↑`/`Shift+↓` history, `↑`/`↓` completion, `Tab`, `Enter`, `Esc`) behave identically. The first `↓` in an inactive completion list highlights the first candidate and the first `↑` highlights the last one, then both wrap while the highlight follows the scroll window.

## Quick start

> Run the following commands from the repository root. The first build fetches and compiles every workspace crate.

### 1. Start the server

```sh
cargo run -p srv
# Listens on port 50051 by default; override with --port or the SRV_PORT env var.
cargo run -p srv -- --port 50051
```

### 2. Start the client

The REPL command line is the default interface; pass `--tui` for the full-screen TUI, or `--gui` for the native window (needs the `enable-gui` feature):

```sh
# REPL
cargo run -p cli

# Full-screen TUI
cargo run -p cli -- --tui

# Native GUI (egui/eframe): the TUI layout drawn with system widgets
cargo run -p cli --features enable-gui -- --gui
```

The prompt is `tc>` in the REPL (`>` in the TUI and GUI); commands are prefixed with `/` (see [Input routing](docs/client/user/README.md#basic-concepts)). After startup, connect to the server from the client (address format `HOST[:PORT]`):

```
tc> /setg SERVER 127.0.0.1
tc> /setg PORT 50051
tc> /setg USERNAME hfxd
tc> /connect
```

Without a configured `SERVER`/`USERNAME`, `/connect` (and the Connection menu's Connect item) opens one form with server, nickname, certificate verification and CA certificate fields; submitting writes those options and connects.

### Command history

Every front end records the commands you submit into one `.tcclihistory` file (one command per line, adjacent duplicates collapsed, 500 entries kept), so a session started in the REPL can be picked up in the TUI or the GUI:

```
tc> /history                    # numbered list of the recorded commands
tc> /history 2                  # only the last 2 entries
tc> /history search sleep       # entries containing the keyword
tc> /history clear              # drop the in-memory ring and delete the file
```

These built-ins (`history …` and `history clear`) are never recorded themselves. The file lives, in order of precedence, at `$TC_HISTORY_FILE` (full path), the `HISTORY_FILE` option (`setg HISTORY_FILE <path>`, takes effect immediately), `<cwd>/terminal_chat/.tcclihistory` when `setg PORTABLE yes`, `$TC_DATA_DIR/.tcclihistory`, or `~/.terminal_chat/.tcclihistory` (the platform data directory) otherwise.

In the REPL, keys typed while a command is still running are queued instead of dropped: complete lines run as soon as the prompt returns, and a partial line is pre-filled into the next prompt for editing.

### Dev shortcuts

The `tcmd` dispatcher wraps the `tester` workflows and plugin scaffolding. Use the
platform script (`scripts/tcmd.sh`, `scripts/tcmd.bat`, `scripts/tcmd.ps1`, or the root
`tcmd.sh` / `tcmd.bat` / `tcmd.ps1` wrappers); the old Cargo aliases (`cargo runTest`,
`cargo runServer`, `cargo runClient`) still work and delegate to `tcmd`:

```sh
scripts/tcmd.sh test -- --count 2 --tui   # start the server, then open N auto-connected clients
scripts/tcmd.sh server -- --port 50051    # start the server in the foreground
scripts/tcmd.sh client -- --count 2       # open N clients; assumes the server is running
scripts/tcmd.sh plugin new my-plugin my-ns --cli   # scaffold crates/plugins/my-plugin (namespace defaults to the plugin name)
```

The client accepts `--auto-connect` to connect to `127.0.0.1:50051` with a random nickname on startup (used by `tester`); without it, the client waits for you to connect manually.

`tester` also hosts the issue regression suite, which replays one scenario per closed issue:

```sh
cargo run -p tester -- issue list          # print the scenario table
cargo run -p tester -- issue run           # build, then run every scenario
cargo run -p tester -- issue run 12 130    # run selected issues only
cargo run -p tester -- issue run --no-build -k   # skip the build, keep going after a failure
```

### 3. Shell completion (optional)

```sh
cargo run -p cli -- completion bash    # bash / zsh / fish / powershell / elvish
```

## Build & test

```sh
# Full check (matches CI)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked
cargo check --workspace --all-targets --locked

# Tests
cargo test --workspace

# Single crate
cargo test -p cli
```

## Pre-built releases

Pre-built `cli` / `srv` archives for Linux (x86_64 and ARM64), macOS (Apple Silicon and Intel), and Windows (x86_64 and ARM64) are published on the [releases page](https://github.com/HFunction2013/terminal_chat/releases). Each archive's contents are listed in the release notes; the host binary and its core/standard plugin dynamic libraries are placed side by side.

## Repository layout (overview)

| Directory | Responsibility |
| --- | --- |
| `crates/cli` | Client host binary: REPL / TUI / GUI front ends over one core; loads the core library and client plugins |
| `crates/srv` | Server host binary: TCP listener, session management, packet dispatch |
| `crates/cli-core` | Client core library: plugin/option/state/UI registries, command run, push queue (cdylib) |
| `crates/srv-core` | Server core library: channels, sessions, packet routing, plugin registration (cdylib) |
| `crates/cli-core-types` / `srv-core-types` | ReprC types and function-pointer definitions crossing the FFI boundary |
| `crates/cli-core-macros` | Procedural macro for plugin side to load core library symbols |
| `crates/plugins/cli-standard` | Standard client commands and default UI registration |
| `crates/plugins/example` | Minimal compilable example client plugin: single `example hello [who]` command, scaffold reference |
| `crates/plugins/srv-standard` | Standard server business: frequencies, users, messages, calls, remote files |
| `crates/edit-tui` | Built-in TUI framework (retained-mode component tree, framebuffer diff, layout, input) |
| `crates/protos/standard-protos` | prost-generated standard protocol messages. Each plugin's own `.proto` package lives in its own `crates/protos/<plugin>-protos/` crate |
| `crates/helper/cmd-gen` | Helper that generates command skeletons from `commands.yaml` |
| `crates/tc-config` | Shared loader for YAML/TOML configs and optional recursive folder splits |
| `crates/tester` | Dev-only helper: launches server/client instances in separate terminal windows and hosts the `issue` regression suite; not shipped in release archives |
| `crates/helper/i18n-build` | Helper that parses a four-language (`en`/`zh`/`zh-tw`/`ja`) dictionary TOML and emits a lookup module; hosts and plugins compile theirs in `build.rs` into `$OUT_DIR/trans.rs`; no generated source is committed. Plugins register entries into the core runtime dictionary via the `register_i18n_entry` hook |
| `crates/helper/icon-build` | Build-time icon generator: converts the single checked-in `docs/images/icon.png` into ICO and ICNS in `$OUT_DIR`; no binary icon formats are committed |

For the full crate map and low-level implementation, see the [contributor documentation](docs/client/contributor/README.md).

## Documentation

The documentation is also published as a [GitHub Wiki](https://github.com/HFunction2013/terminal_chat/wiki).

Pick the entry point that matches your role:

| Reader | Documentation | Goal |
| --- | --- | --- |
| **Client user** | [docs/client/user](docs/client/user/README.md) | Learn the basic concepts; connect, chat in a frequency, transfer files, manage plugins; [commands](docs/client/user/commands.md), [startup rc](docs/client/user/README.md#startup-script-tcclirc), [logging](docs/client/user/logging.md) |
| **Server user** | [docs/server/user](docs/server/user/README.md) | Run the backend: ports, data directory, log files, operations; [configuration](docs/server/user/configuration.md), [operations](docs/server/user/operations.md) |
| **Plugin developer** | [docs/client/developer](docs/client/developer/README.md) / [docs/server/developer](docs/server/developer/README.md) | Master the plugin contract, hooks, completion categories and network primitives; write client/server plugins independently |
| **Contributor** | [docs/client/contributor](docs/client/contributor/README.md) / [docs/server/contributor](docs/server/contributor/README.md) | Understand the architecture, layering, TUI usage and key implementations; work on the host/core libraries |

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) for setup, checks, and PR conventions, and the [contributor workflow](docs/client/contributor/workflow.md) for build/test/CI details, code style, and the `cmd-gen` command-skeleton rules. For security issues, follow [SECURITY.md](SECURITY.md) instead of opening a public issue.

## Recent additions

- Unified command forms: parameterized commands open one multi-field dialog (all fields visible together; TUI `Tab`/`Shift+Tab` moves between fields), with forms derived automatically from `commands.yaml` for commands that have no hand-written spec; `connect` uses its own five-field form (server, nickname, verify certificate, CA certificate, masked server password).
- Global options: `LOGLEVEL` (client log level), `PORTABLE` (`yes` keeps data under `./terminal_chat/`), `HISTORY_FILE` (path of the command history file), `VERIFY_SERVER_CERTIFICATE` (default `off`; verify the server X.509 certificate and handshake signature), `SERVER_CA_CERTIFICATE` (optional trusted CA PEM bundle), `SERVER_PASSWORD` (optional server connection password, sent over the encrypted session when requested), and `FEEDBACK` (website feedback endpoint).
- Command history: `.tcclihistory` shared by the REPL, the TUI and the GUI; `history [<N> | search <keyword> | clear]` built-ins; the REPL queues keys typed while a command is running.
- GUI: `--gui` (feature `enable-gui`) redraws the TUI layout with native widgets and the same key bindings; system CJK fonts are loaded automatically (`TC_GUI_FONT` overrides), popups and menus use a black background, and Tab completion appends a space and keeps the cursor at the end of the line.
- Documents: [docs/client/user/gui.md](docs/client/user/gui.md) and [docs/client/developer/gui.md](docs/client/developer/gui.md).
- Commands: `source <FILE>` and `mksource <FILE>` for rc-syntax files; `log` is deprecated in favour of `setg LOGLEVEL`.
- Startup rc: default `.tcclirc` begins with `# default mode = REPL` and `# Initial plugin = cli-standard` (order-independent lowest-priority defaults; CLI frontend flags win, later rc files override earlier ones), supports case-sensitive `#If` boolean expressions (`mode=repl|tui|gui|ui` atoms, where `ui` matches TUI and GUI together, with `Not`/`And`/`Xor`/`Or`, parentheses, precedence `Not > And > Xor > Or`) and `{ }` blocks; release archives ship it.
- Notification system (#206): core owns the static notification stack and dynamic entries (`!!`-prefixed lines, spinner + progress in the status bar, `N [count]` badge with `99+`, clickable right-side notification bar with `X` / 3-line ellipsis / expand / full-message double-click), `SHOW_NOTIFICATION` and `ui component add|remove notification` control it in the TUI and GUI; upload/download progress is a dynamic notification.
- UI command: `ui component add|remove sidebar|statusbar|notification` controls the sidebar, status bar and notification bar, and `ui view switch|list|remove|add` manages Views (fixed left-sidebar `View` list, fixed `UI` menu, `main` default View, `files` remote file viewer) in both the TUI and the GUI; a single click on a View inserts its name into the input buffer, while a double click switches views. Command-level `type` is a YAML list (`repl`/`tui`/`gui`/`ui`, where `ui` covers TUI+GUI) enforced at runtime, e.g. `type: [repl]` is REPL-only.
- Folder-split configs: any `commands.yaml`, `translations.toml`, `scenarios.yaml` or `tcsrvinit.toml` may be replaced by a same-stem sibling folder (`foo.yaml` ↔ `foo/`, file and folder cannot coexist); nested folders are merged deterministically in relative-path order, mapping/table keys deep-merged and sequences concatenated. Large configs are split below ~1000 lines.
- Verification helpers: `scripts/check_hook_exports.py` checks every `#[register_hook]` in `cli-core`/`srv-core` is exported by the built cdylib; CI runs the complete `tester issue` regression suite on all platform matrix entries (including GUI unit tests compiled with `enable-gui`), and `tcmd test` excludes the tester/tcmd executables from the workspace build to avoid Windows self-lock.
- Plugin lookup order: `<exe>/plugins` → `<exe>` → `<$TC_DATA_DIR>/plugins`; release archives place standard plugins under `plugins/`.
- Release profile: full LTO, `panic = "abort"`, symbol stripping.
- Docs index: [client user](docs/client/user/README.md), [client developer](docs/client/developer/README.md), [client contributor](docs/client/contributor/README.md), [server user](docs/server/user/README.md), [server developer](docs/server/developer/README.md), [server contributor](docs/server/contributor/README.md).
