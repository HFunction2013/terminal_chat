# Writing a Minimal Client Plugin

This tutorial scaffolds a small client plugin from scratch, loads it locally, and verifies it runs. It mirrors the structure of `crates/plugins/cli-standard`.

## 1. Create the crate

Add a new cdylib crate under `crates/plugins/`, for example `crates/plugins/my-plugin`. The fastest start is the scaffold generator: `scripts/tcmd.sh plugin new my-plugin my-ns --cli` (omit `my-ns` to reuse the plugin name; pass `--srv` for a server skeleton). It creates the crate with a commented `commands.yaml` / `translations.toml` template, a `lib.rs` that prints `hello from plugin <name>` on load, and registers the crate in the workspace members. The manual steps below show what the scaffold contains.

`Cargo.toml`:

```toml
[package]
name = "my-plugin"
edition.workspace = true
license.workspace = true
rust-version.workspace = true
version.workspace = true
authors.workspace = true
repository.workspace = true

[lib]
crate-type = ["cdylib"]

[dependencies]
clap = { workspace = true }
anyhow = { workspace = true }
prost = { workspace = true }
base64 = { workspace = true }
protos = { workspace = true }
safer-ffi = { workspace = true }
cli-core-types = { workspace = true }
cli-core-macros = { workspace = true }
libloading = { workspace = true }

[build-dependencies]
yaml2cmd-build = { workspace = true }

[lints]
workspace = true
```

Register the crate in the root `Cargo.toml` `[workspace] members` list.

> Protocol buffers: the standard message schemas live in `crates/protos/standard-protos/`. If your plugin introduces its own `.proto` package, put it in a dedicated `crates/protos/<plugin>-protos/` crate that mirrors `standard-protos`; do not drop new `.proto` files into `standard-protos/proto/`.

## 2. Describe the command tree in YAML

Create `crates/plugins/my-plugin/commands.yaml`. A top-level entry becomes the command namespace; `args` are positional/named parameters, `subcommands` nest under a command:

```yaml
commands:
  - name: my
    about: My plugin commands
    subcommands:
      - name: hello
        about: Greet a user
        args:
          - name: who
            required: true
            type: MEMBER
            value_name: WHO
            help: Who to greet
```

The optional `type` on an argument declares its completion category (`MEMBER`, `REMOTE_PATH`, `LOCAL_PATH`, `OPTION_KEY`, `OPTION_VALUE`, `SUBCOMMAND`, `PLUGIN`, `NAMESPACE`, `PLAIN`, `NO_COMPLETION`; see the full table in [plugin-contract.md](plugin-contract.md#argument-completion-built-in-types-vs-custom-concepts)). A type core does not recognize is a custom concept: the host routes that position to the plugin's optional `tc_complete_arg` callback instead.

### Front-end gating: the command-level `type`

Besides the argument-level `type`, a **command** may carry its own `type`: a YAML list naming the front-ends it belongs to. Items are case-sensitive: `repl`, `tui`, `gui`, and `ui` (which matches TUI and GUI together). Omitted means all three (`repl`, `tui`, `gui`). `ui` cannot be combined with `tui` or `gui` in the same list (`[repl, ui]` is allowed and means every front end).

```yaml
commands:
  - name: ui
    about: UI commands
    type:
      - ui
```

Two layers enforce the list:

- **Compile-time (cmd-gen):** a list containing `repl` (including the default) emits the stub unconditionally, while a list made only of `tui`, `gui` and/or `ui` wraps it in `#[cfg(feature = "enable-tui")]` (the GUI requires `enable-tui`, which gates the shared TUI model). The whole client uses one workspace flag — `enable-tui` in `crates/cli/Cargo.toml` — so a REPL-only build (`--no-default-features`) does not contain TUI/GUI-only commands, and `--tui` reports that TUI support is unavailable instead of half-working.
- **Runtime (cli-core):** one binary serves REPL, TUI and GUI, so `type: [repl]` is REPL-only through the core command table, not through `cfg`. The host reports the active front end (`tc_cli_set_tui_mode` / `tc_cli_set_gui_mode`); cli-core parses each command's `type` list, intersects subcommand lists with their parent, rejects dispatch of unavailable commands (``command `x` is not available in this front end``), and filters `list_commands`, `list_subcommands` and `arg_spec`. The host also filters plugin YAML for the active front end before building its REPL clap tree, so completion and help agree.

`schemas/commands.schema.json` validates `type` as a non-empty array of distinct `repl` / `tui` / `gui` / `ui` values and forbids mixing `ui` with `tui` or `gui`. The same `enable-tui` flag gates the TUI and GUI module trees; do not introduce per-crate flags.

`schemas/commands.schema.json` is the authoritative description of every field (`name`, `about`, `type`, `aliases`, `hidden`, `debug_only`, `args`, `subcommands`); `scripts/validate_schemas.py` checks the shipped YAML files against it in CI.

### Basic initialization translations

The `cli` host keeps its own compiled-in dictionary for the words it prints before any plugin is loaded — prompt words, the `--tui`/`--gui` notices, REPL-only warnings and interrupt hints. `tr(key)` asks core's `get_current_lang` for the active language on every call and looks the key up in that dictionary, so host text follows `setg LANGUAGE` exactly like plugin text and needs no restart. Plugin dictionaries are separate: they are reported to core during `on_init_plugin` through `register_i18n_entry`, and core resolves them on every read. Host keys are not part of core's dictionary, so a plugin cannot shadow host text; extend `crates/cli/src/main.rs`'s `mod i18n` instead.

## 3. Build script and command skeleton

`build.rs` converts the YAML into the clap `Command` at build time:

```rust
use std::fs;
use std::path::Path;

fn main() {
    let yaml_path = Path::new("./commands.yaml");
    let yaml = fs::read_to_string(yaml_path).expect("Cannot read ./commands.yaml, file missing");
    yaml2cmd_build::build_with_yaml(&yaml);
    println!("cargo:rerun-if-changed={}", yaml_path.display());
}
```

Generate the per-command Rust skeleton with `cmd-gen` (run from the repository root):

```sh
cargo run -p cmd-gen -- plugins/my-plugin
```

This creates `src/commands/` with one module per command and a `mod.rs` implementing the `CommandExecutor` trait. Generated files carry the `NOT-MODIFIED-TAG` header. **If you hand-edit a generated file, delete that header tag** so it is not overwritten on the next regeneration. New command directories follow this generated layout; do not hand-write an aggregated `mod.rs`.

## 4. Plugin entry point

`src/lib.rs` implements the FFI contract from [plugin-contract.md](plugin-contract.md). It holds metadata and the loaded core library, exports the entry functions, and dispatches commands through the clap `Command` built from the YAML:

```rust
use anyhow::Result;
use cli_core_types::{HostMetadata, PluginMetadata, PluginResult, Result as CmdResult};
use cli_core_types::option::TaggedOption;
use cli_core_macros::load_core_symbols;
use libloading::Library;
use safer_ffi::ffi_export;
use safer_ffi::prelude::*;
use std::sync::{LazyLock, OnceLock};

mod commands {
    include!(concat!(env!("OUT_DIR"), "/command.rs"));
    pub static CMD: LazyLock<clap::Command> = LazyLock::new(|| {
        add_commands(
            clap::Command::new("my")
                .version(env!("CARGO_PKG_VERSION"))
                .about("My plugin commands"),
        )
    });
}

static METADATA: LazyLock<PluginMetadata> = LazyLock::new(|| PluginMetadata {
    command_yaml: include_str!("../commands.yaml").into(),
    name: "my-plugin".into(),
    dylib_name: "my_plugin".into(),
    command_name: "my".into(),
    version: env!("CARGO_PKG_VERSION").into(),
    author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
    description: "my first plugin.".into(),
    homepage: "".into(),
    license: option_env!("CARGO_PKG_LICENSE").unwrap_or("UNLICENSED").into(),
    min_host_version: TaggedOption::Some("0.1.0".into()),
    max_host_version: TaggedOption::None,
    pb_len: 0,
});

static LIB: OnceLock<Library> = OnceLock::new();

fn init_library(path: &str) -> &'static Library {
    LIB.get_or_init(|| unsafe { Library::new(path).expect("Failed to load library") })
}

#[ffi_export]
pub fn get_plugin_metadata(out: Out<'_, PluginMetadata>) -> CmdResult {
    out.write(METADATA.clone());
    CmdResult::success()
}

#[ffi_export]
pub fn on_init_plugin(h_meta: HostMetadata) -> PluginResult {
    let lib = init_library(&h_meta.cli_core_path);
    // Resolve core hooks and register options / UI here.
    load_core_symbols!(lib, register_option);
    let _ = register_option(
        &safer_ffi::String::from("MY_OPTION"),
        &safer_ffi::String::from("My plugin option"),
    );
    PluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}

#[ffi_export]
pub fn run_command(args: &safer_ffi::Vec<safer_ffi::String>) -> CmdResult {
    let refs: Vec<&str> = args.iter().map(|s| s.as_ref()).collect();
    match commands::CMD.clone().try_get_matches_from(refs) {
        Ok(matches) => match commands::dispatch(&matches) {
            Ok(()) => CmdResult::success(),
            Err(e) => CmdResult::error(&e.to_string()),
        },
        Err(err) => CmdResult::error(&err.to_string()),
    }
}

#[ffi_export]
pub fn on_shutdown_plugin() -> PluginResult {
    PluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}
```

The `commands::dispatch` function and per-command executors are produced by `cmd-gen`; fill in each command's `execute(...)` body there.

## 5. Register UI and options

During `on_init_plugin`, resolve the hooks you need and register them. Examples (full signatures in [hooks.md](hooks.md)):

```rust
load_core_symbols!(lib, register_option, register_menu_item);

let _ = register_option(&"MY_OPTION".into(), &"My plugin option".into());

let _ = register_menu_item(
    &"Say hello".into(),
    &"My".into(),
    &"M".into(),
    &cli_core_types::ui::ui_action_kind::RUN,
    &"my hello world".into(),
    &"".into(),
);
```

Menus, forms, sidebar sections/items, and status-bar fragments are all registered the same way; the host TUI and GUI render from these registries only. Forms are unified multi-field dialogs: a hand-written `register_form_spec`/`register_form_field` pair overrides the automatically derived default for any command whose `commands.yaml` has value-taking arguments.

## Localized strings

Human-readable labels and messages go through the plugin dictionary, not hard-coded per language text:

1. Add a `translations.toml` next to `commands.yaml`. Each entry is a `[key]` section with four columns:

   ```toml
   [my.hello.label]
   en = "Say hello"
   zh = "打招呼"
   zh-tw = "問候"
   ja = "挨拶"
   ```

   Every shipped entry must carry a non-empty string in all four columns; `validate_schemas.py` fails on a missing or empty locale (the only exception is the documented `srv.test.zh_fallback_probe` test fixture). Placeholder tokens (`{name}`, `{ip}`) must stay identical across the four columns; the validator fails when a locale drops or renames one. At runtime a missing entry still falls back along the chain `ja → zh-tw → zh-cn → en`, `zh-tw → zh-cn → en`, `zh-cn → en`, with `en` as the final default.
2. `translations.toml` is compiled by your plugin's `build.rs`: `i18n-build` turns it into `$OUT_DIR/trans.rs`, which `lib.rs` includes with `include!(concat!(env!("OUT_DIR"), "/trans.rs"))`. Nothing generated is stored in the repository — never commit a `src/trans.rs`. Declare the entry as `[std.prompt.example]` with `en` / `zh` / `zh-tw` / `ja` values and validate it against `schemas/translations.schema.json` (`python3 scripts/validate_schemas.py`).
3. In `on_init_plugin`, walk the generated `i18n::entries()` five-tuple (`key, en, zh, zh_tw, ja`) and register each with `register_i18n_entry`. UI registrations pass the dictionary **key** (e.g. `my.hello.label`) as the label; core translates it through `lookup_i18n` on every read.
4. In a command executor, resolve a runtime message through the `lookup_i18n` hook instead of returning a hard-coded string. Placeholders (`{name}`, `{ip}`) are filled by the caller with `replace` / `format!`.

Command names, option keys, flags, identifier values and plugin/namespace names are not translated; keep them out of the dictionary.

## 6. Build and load locally

```sh
# Check the new crate
cargo check -p my-plugin --locked

# Build the workspace; the cdylib lands in target/
cargo build --locked
```

Start the client and load the plugin by name:

```
tc> /plugin load my-plugin
tc> /my hello world
```

`plugin list` should show `my-plugin`; `namespace list` shows the `my` namespace. If the library cannot be found, verify `dylib_name` matches the built cdylib stem and that the host's library search path includes the `target` directory.

## Server plugins differ

A server plugin does not implement `run_command`. In `on_init_plugin` it opens `srv-core`, registers a channel per RPC, and binds a `ChannelHandlerFn`. See `crates/plugins/srv-standard/src/lib.rs` and the [server hooks section](hooks.md#server-hooks). Handlers decode the base64/prost request from `Packet.payload`, process it against plugin-owned state, and return a `PacketResult` with the encoded response. A server plugin resolves its own dictionary through the generated module (`crate::i18n::t` / `t_lang`) at the point of use; it does not report entries into a shared core runtime dictionary.

## Talking to the server

Client plugins talk to the server through `cli-standard`'s connection API (`send_request`, `connect_now`, `disconnect_now`). Encryption is not something a plugin does: the shared `net-frame` codec encrypts every frame after the handshake inside its own read/write path, and the connection handle is a `TcpFramed` that never hands out a bare `TcpStream`. So a plugin only decides *what* to send; the ciphertext is produced below it. Do not open your own socket to the server — that traffic would bypass the session keys and stand out as plaintext.

## Next steps

- Re-read the [FFI contract](plugin-contract.md) for metadata fields and return codes.
- Look up specific hooks in [hooks.md](hooks.md).
- Start from `crates/plugins/example`: the smallest compilable client plugin. It registers one namespace (`example`) with a single `hello [who]` command (declared as the custom `GREETING_NAME` type), registers one example option in `on_init_plugin`, and exports the optional `tc_complete_arg` callback that supplies candidates for that custom concept; read it to understand the cdylib skeleton, metadata, dispatch, and completion hook before opening the full reference.
- Study `cli-standard` for a complete reference: command dispatch, forms, sidebar, status bar, remote RPC calls, and completion sources.
