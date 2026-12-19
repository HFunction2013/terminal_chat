# Terminal Chat

A terminal chat tool written in Rust. The client provides two interfaces — a REPL and a full-screen TUI — while the server relays messages, frequencies (channels), calls, and remote file operations over TCP. The whole system uses a layered **host + core library + plugin** architecture; commands, menus, forms, sidebar entries, and the status bar are all registered and driven by plugins.

- Language: Rust (edition 2024, rustc 1.93+)
- Localization: four built-in UI languages — English (`en-us`), Simplified Chinese (`zh-cn`), Traditional Chinese (`zh-tw`), Japanese (`ja-jp`) — with locale alias matching, environment/option resolution, and a per-language fallback chain to English; the client switches at runtime with `setg LANGUAGE …`
- Protocol: custom frames (1-byte frame type + u32 big-endian length prefix + [prost](https://github.com/tokio-rs/prost) encoding); no gRPC/tonic dependency
- Transport encryption: the handshake is plaintext and carries ephemeral X25519 public keys; both sides derive directional AES-256-GCM session keys with HKDF-SHA256, and every later frame is encrypted inside the shared frame codec (`crates/net-frame`), so plugins never touch plaintext on the wire
- Plugin mechanism: `cdylib` dynamic libraries exposing a C ABI via `safer-ffi`/`hook_macro`, loaded by the host through `libloading`
- License: MIT

## Quick start

> Run the following commands from the repository root. The first build fetches and compiles every workspace crate.

### 1. Start the server

```sh
cargo run -p srv
# Listens on port 50051 by default; override with --port or the SRV_PORT env var.
cargo run -p srv -- --port 50051
```

### 2. Start the client

The REPL command line is the default interface; pass `--tui` for the full-screen TUI:

```sh
# REPL
cargo run -p cli

# Full-screen TUI
cargo run -p cli -- --tui
```

After startup, connect to the server from the client (address format `HOST[:PORT]`):

```
tc> setg SERVER 127.0.0.1
tc> setg PORT 50051
tc> setg USERNAME hfxd
tc> connect
```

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

Pre-built `cli` / `srv` archives for Linux, macOS (Apple Silicon and Intel), and Windows are published on the [releases page](https://github.com/HFunction2013/terminal_chat/releases). Each archive's contents are listed in the release notes; the host binary and its core/standard plugin dynamic libraries are placed side by side.

## Repository layout (overview)

| Directory | Responsibility |
| --- | --- |
| `crates/cli` | Client host binary: REPL / TUI dual interface; loads the core library and client plugins |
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
| `crates/tester` | Dev-only helper: launches server/client instances in separate terminal windows and hosts the `issue` regression suite; not shipped in release archives |
| `crates/helper/i18n-build` | Helper that parses a four-language (`en`/`zh`/`zh-tw`/`ja`) dictionary TOML and emits a lookup module; hosts and plugins compile theirs in `build.rs` into `$OUT_DIR/trans.rs`; no generated source is committed. Plugins register entries into the core runtime dictionary via the `register_i18n_entry` hook |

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

Issues and pull requests are welcome. Before making changes, read the [contributor workflow](docs/client/contributor/workflow.md), which covers the build/test/CI conventions, code style, and the `cmd-gen` command-skeleton rules.

## Recent additions

- Global options: `LOGLEVEL` (client log level), `PORTABLE` (`yes` keeps data under `./terminal_chat/`), and `FEEDBACK` (website feedback endpoint).
- Commands: `source <FILE>` and `mksource <FILE>` for rc-syntax files; `log` is deprecated in favour of `setg LOGLEVEL`.
- Startup rc: default `.tcclirc` begins with `# Initial plugin = cli-standard`, supports `#If mode=tui|repl` gates and `{ }` blocks; release archives ship it.
- Plugin lookup order: `<exe>/plugins` → `<exe>` → `<$TC_DATA_DIR>/plugins`; release archives place standard plugins under `plugins/`.
- Release profile: full LTO, `panic = "abort"`, symbol stripping.
- Docs index: [client user](docs/client/user/README.md), [client developer](docs/client/developer/README.md), [client contributor](docs/client/contributor/README.md), [server user](docs/server/user/README.md), [server developer](docs/server/developer/README.md), [server contributor](docs/server/contributor/README.md).
