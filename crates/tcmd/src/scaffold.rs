//! Plugin scaffolding for `tcmd plugin new`.

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};

/// Which side of the protocol the generated plugin targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cli,
    Srv,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Cli => "client",
            Kind::Srv => "server",
        }
    }
}

/// Locate the repository root from this crate's manifest directory.
pub fn workspace_root() -> Result<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .context("tcmd crate sits two levels under the workspace root")
}

fn validate_ident(kind: &str, value: &str) -> Result<()> {
    let valid = !value.is_empty()
        && value.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        bail!("invalid {kind} `{value}`: use letters, digits, '-' or '_', starting with a letter");
    }
    Ok(())
}

/// Insert `"crates/plugins/<name>",` into the workspace `members = [...]` list.
fn register_workspace_member(root: &Path, name: &str) -> Result<()> {
    let manifest = root.join("Cargo.toml");
    let text = fs::read_to_string(&manifest)
        .with_context(|| format!("cannot read {}", manifest.display()))?;
    let entry = format!("\"crates/plugins/{name}\"");
    if text.contains(&entry) {
        return Ok(());
    }
    let mut out = String::new();
    let mut in_members = false;
    let mut inserted = false;
    for line in text.lines() {
        if !in_members && line.trim_start().starts_with("members = [") {
            in_members = true;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_members && line.trim() == "]" {
            out.push_str(&format!("    {entry},\n"));
            out.push_str(line);
            out.push('\n');
            in_members = false;
            inserted = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if !inserted {
        bail!("workspace Cargo.toml has no `members = [...]` block to extend");
    }
    fs::write(&manifest, out).with_context(|| format!("cannot write {}", manifest.display()))?;
    Ok(())
}

fn write_file(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    fs::write(path, content).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

fn render(template: &str, name: &str, namespace: &str, dylib: &str) -> String {
    template
        .replace("__NAME__", name)
        .replace("__NAMESPACE__", namespace)
        .replace("__DYLIB__", dylib)
}

const CLI_CARGO_TOML: &str = r#"[package]
name = "__NAME__"
version.workspace = true
edition.workspace = true
license.workspace = true
authors.workspace = true
rust-version.workspace = true
repository.workspace = true

[lib]
crate-type = ["cdylib"]

[dependencies]
clap = { workspace = true }
anyhow = { workspace = true }
safer-ffi = { workspace = true }
cli-core-types = { workspace = true }
cli-core-macros = { workspace = true }
libloading = { workspace = true }

[build-dependencies]
yaml2cmd-build = { workspace = true }
i18n-build = { path = "../../helper/i18n-build" }

[lints]
workspace = true
"#;

const CLI_BUILD_RS: &str = r#"// Build script: compile the command tree from `commands.yaml` and the plugin
// dictionary from `translations.toml` into `OUT_DIR`.
use std::fs;
use std::path::PathBuf;

fn main() {
    let yaml_path = PathBuf::from("./commands.yaml");
    let yaml = fs::read_to_string(&yaml_path).expect("Cannot read ./commands.yaml, file missing");
    yaml2cmd_build::build_with_yaml(&yaml);
    println!("cargo:rerun-if-changed={}", yaml_path.display());

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let toml_path = PathBuf::from("./translations.toml");
    let code = match fs::read_to_string(&toml_path) {
        Ok(toml) => i18n_build::generate(&toml),
        Err(_) => "// no translations.toml for this plugin\n".to_string(),
    };
    fs::write(out_dir.join("trans.rs"), code).expect("write generated trans module");
    println!("cargo:rerun-if-changed={}", toml_path.display());
}
"#;

const CLI_COMMANDS_YAML: &str = r#"# yaml-language-server: $schema=../../../schemas/commands.schema.json
# Minimal usable command list: valid as-is with no commands.
# Uncomment and adapt the sample below to add commands. Besides `about`,
# command metadata also accepts `aliases`, `hidden`, `args`, `subcommands`,
# `multiple_values` and `debug_only`; see schemas/commands.schema.json.
commands: []
# commands:
#   - name: hello
#     about: Print a greeting from this plugin
#     # aliases: ["hi"]
#     # hidden: false
#     # args:
#     #   - name: who
#     #     required: false
#     #     value_name: WHO
#     #     help: Who to greet
#     #     type: GREETING_NAME
"#;

const CLI_TRANSLATIONS_TOML: &str = r#"#:schema ../../../schemas/translations.schema.json
# Commented sample dictionary. Uncomment entries and read them through
# `crate::i18n::t("hello.greeting")`. Every key needs an `en` value; the other
# locales are optional fallbacks (en / zh / zh-tw / ja).
#
# [hello.greeting]
# en = "Hello from __NAME__"
# zh = "你好，来自 __NAME__"
# zh-tw = "你好，來自 __NAME__"
# ja = "こんにちは、__NAME__ より"
"#;

const CLI_LIB_RS: &str = r#"//! Generated client plugin `__NAME__` (namespace `__NAMESPACE__`).
//!
//! Loads `cli-core`, prints a greeting during initialization, and dispatches
//! commands declared in `commands.yaml`.

use cli_core_types::{HostMetadata, PluginMetadata, PluginResult, Result as CmdResult};
use libloading::Library;
use safer_ffi::ffi_export;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::sync::{LazyLock, OnceLock};

mod commands;

#[allow(dead_code)]
mod i18n {
    include!(concat!(env!("OUT_DIR"), "/trans.rs"));
}

static METADATA: LazyLock<PluginMetadata> = LazyLock::new(|| PluginMetadata {
    command_yaml: include_str!("../commands.yaml").into(),
    name: "__NAME__".into(),
    dylib_name: "__DYLIB__".into(),
    command_name: "__NAMESPACE__".into(),
    version: env!("CARGO_PKG_VERSION").into(),
    author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
    description: "generated client plugin".into(),
    homepage: "".into(),
    license: option_env!("CARGO_PKG_LICENSE").unwrap_or("UNLICENSED").into(),
    min_host_version: TaggedOption::Some("0.1.0".into()),
    max_host_version: TaggedOption::None,
});

static LIB: OnceLock<Library> = OnceLock::new();

fn init_library(path: &str) -> &'static Library {
    LIB.get_or_init(|| unsafe { Library::new(path).expect("Failed to load library") })
}

mod command {
    use crate::METADATA;
    use std::sync::LazyLock;

    include!(concat!(env!("OUT_DIR"), "/command.rs"));
    pub static CMD: LazyLock<clap::Command> = LazyLock::new(|| {
        add_commands(
            clap::Command::new(&*METADATA.command_name)
                .version(&*METADATA.version)
                .about(&*METADATA.description),
        )
    });
}

#[ffi_export]
pub fn get_plugin_metadata(out: Out<'_, PluginMetadata>) -> CmdResult {
    out.write(METADATA.clone());
    CmdResult::success()
}

#[ffi_export]
pub fn on_init_plugin(h_meta: HostMetadata) -> PluginResult {
    let lib = init_library(&h_meta.cli_core_path);
    cli_core_macros::load_core_symbols!(lib, print_content);
    let greeting: safer_ffi::String = "hello from plugin __NAME__".into();
    let _ = print_content(&greeting);
    PluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}

#[ffi_export]
pub fn run_command(args: &safer_ffi::Vec<safer_ffi::String>) -> CmdResult {
    let refs: Vec<&str> = args.iter().map(|s| s.as_ref()).collect();
    match command::CMD.clone().try_get_matches_from(refs) {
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
"#;

const CLI_COMMANDS_MOD_RS: &str = r#"//! Command executors for this plugin.
//!
//! Add one module per command declared in `commands.yaml`, implement
//! `CommandExecutor` for it, and return an instance from `all_commands`.

use anyhow::Result;
use clap::ArgMatches;
use std::sync::Arc;

pub trait CommandExecutor {
    fn name(&self) -> &'static str;

    fn run(&self, matches: &ArgMatches) -> Result<()>;
}

pub fn all_commands() -> Vec<Arc<dyn CommandExecutor>> {
    vec![
        // Arc::new(hello::HelloCommand),
    ]
}

pub fn dispatch(matches: &ArgMatches) -> Result<()> {
    for cmd in all_commands() {
        if let Some(sub_matches) = matches.subcommand_matches(cmd.name()) {
            return cmd.run(sub_matches);
        }
    }
    eprintln!("No matching command found. Use --help for usage information.");
    Ok(())
}
"#;

const SRV_CARGO_TOML: &str = r#"[package]
name = "__NAME__"
version.workspace = true
edition.workspace = true
license.workspace = true
authors.workspace = true
rust-version.workspace = true
repository.workspace = true

[lib]
crate-type = ["cdylib"]

[dependencies]
libloading = { workspace = true }
safer-ffi = { workspace = true }
srv-core-types = { workspace = true }

[lints]
workspace = true
"#;

const SRV_LIB_RS: &str = r#"//! Generated server plugin `__NAME__` (namespace `__NAMESPACE__`).
//!
//! Skeleton only: registers no channels yet. The comments in `on_init_plugin`
//! show how a channel and its handler are bound through `srv-core`.

use libloading::Library;
use safer_ffi::ffi_export;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use srv_core_types::Result as SrvResult;
use srv_core_types::plugins::{SrvHostMetadata, SrvPluginMetadata, SrvPluginResult};
use std::sync::{LazyLock, OnceLock};

static METADATA: LazyLock<SrvPluginMetadata> = LazyLock::new(|| SrvPluginMetadata {
    name: "__NAME__".into(),
    dylib_name: "__DYLIB__".into(),
    version: env!("CARGO_PKG_VERSION").into(),
    author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
    description: "generated server plugin".into(),
    homepage: "".into(),
    license: option_env!("CARGO_PKG_LICENSE").unwrap_or("UNLICENSED").into(),
    min_host_version: TaggedOption::Some("0.1.0".into()),
    max_host_version: TaggedOption::None,
});

static LIB: OnceLock<Library> = OnceLock::new();

#[allow(dead_code)]
fn core_library(path: &str) -> &'static Library {
    LIB.get_or_init(|| unsafe { Library::new(path).expect("Failed to load library") })
}

#[ffi_export]
pub fn get_plugin_metadata(out: Out<'_, SrvPluginMetadata>) -> SrvResult {
    out.write(METADATA.clone());
    SrvResult::success()
}

#[ffi_export]
pub fn on_init_plugin(h_meta: SrvHostMetadata) -> SrvPluginResult {
    let _lib = core_library(&h_meta.srv_core_path);
    // Register channels and bind handlers here. Sketch:
    //
    // use prost::Message;
    // use srv_core_types::channels::{channel_type, ChannelMetadata};
    // use srv_core_types::packets::{Packet, PacketResult};
    // use srv_core_types::plugin_fn_types::{ChannelHandlerFn, SetChannelHandlerFn};
    // use srv_core_types::RegisterChannelFn;
    //
    // extern "C" fn on_ping(_packet: &Packet) -> PacketResult {
    //     PacketResult { handled: 1, code: 0, message: "".into(), payload: "".into() }
    // }
    //
    // let meta = ChannelMetadata {
    //     name: "__NAMESPACE__".into(),
    //     channel_type: channel_type::CHAT,
    //     description: "sample channel".into(),
    //     version: env!("CARGO_PKG_VERSION").into(),
    //     author: "".into(),
    //     capacity: -1,
    // };
    // let register_channel: libloading::Symbol<RegisterChannelFn> =
    //     unsafe { _lib.get(b"register_channel") }.expect("register_channel");
    // let set_channel_handler: libloading::Symbol<SetChannelHandlerFn> =
    //     unsafe { _lib.get(b"set_channel_handler") }.expect("set_channel_handler");
    // let _ = register_channel(&meta);
    // let _ = set_channel_handler(&meta.name, on_ping as ChannelHandlerFn);
    SrvPluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}

#[ffi_export]
pub fn on_shutdown_plugin() -> SrvPluginResult {
    // Unregister every channel registered above.
    SrvPluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}
"#;

/// Create `crates/plugins/<name>` with the requested plugin skeleton.
pub fn create_plugin(root: &Path, name: &str, namespace: &str, kind: Kind) -> Result<PathBuf> {
    validate_ident("plugin name", name)?;
    validate_ident("namespace name", namespace)?;
    let dir = root.join("crates").join("plugins").join(name);
    if dir.exists() {
        bail!("{} already exists", dir.display());
    }
    let dylib = name.replace('-', "_");
    let render_one = |template: &str| render(template, name, namespace, &dylib);

    match kind {
        Kind::Cli => {
            write_file(&dir.join("Cargo.toml"), &render_one(CLI_CARGO_TOML))?;
            write_file(&dir.join("build.rs"), &render_one(CLI_BUILD_RS))?;
            write_file(&dir.join("commands.yaml"), &render_one(CLI_COMMANDS_YAML))?;
            write_file(&dir.join("translations.toml"), &render_one(CLI_TRANSLATIONS_TOML))?;
            write_file(&dir.join("src/lib.rs"), &render_one(CLI_LIB_RS))?;
            write_file(&dir.join("src/commands/mod.rs"), &render_one(CLI_COMMANDS_MOD_RS))?;
        }
        Kind::Srv => {
            write_file(&dir.join("Cargo.toml"), &render_one(SRV_CARGO_TOML))?;
            write_file(&dir.join("src/lib.rs"), &render_one(SRV_LIB_RS))?;
        }
    }
    register_workspace_member(root, name)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("tcmd-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\n    \"crates/cli\",\n]\nresolver = \"2\"\n",
        )
        .unwrap();
        root
    }

    #[test]
    fn cli_scaffold_creates_commented_templates_and_registers_member() {
        let root = scratch_root("cli");
        let dir = create_plugin(&root, "my-plugin", "myplugin", Kind::Cli).unwrap();
        let lib = fs::read_to_string(dir.join("src/lib.rs")).unwrap();
        assert!(lib.contains("hello from plugin my-plugin"));
        assert!(lib.contains("command_name: \"myplugin\""));
        assert!(lib.contains("dylib_name: \"my_plugin\""));
        let yaml = fs::read_to_string(dir.join("commands.yaml")).unwrap();
        assert!(yaml.contains("commands: []"));
        assert!(yaml.contains("#   - name: hello"));
        let toml = fs::read_to_string(dir.join("translations.toml")).unwrap();
        assert!(toml.contains("# [hello.greeting]"));
        let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
        assert!(manifest.contains("\"crates/plugins/my-plugin\","));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn srv_scaffold_is_skeleton_only_and_rejects_duplicates() {
        let root = scratch_root("srv");
        let dir = create_plugin(&root, "srv-sample", "srv_sample", Kind::Srv).unwrap();
        let lib = fs::read_to_string(dir.join("src/lib.rs")).unwrap();
        assert!(lib.contains("SrvPluginMetadata"));
        assert!(lib.contains("// Register channels and bind handlers here."));
        assert!(!lib.contains("fn on_ping(") || lib.contains("// extern \"C\" fn on_ping"));
        assert!(!dir.join("commands.yaml").exists());
        assert!(create_plugin(&root, "srv-sample", "srv_sample", Kind::Srv).is_err());
        assert!(create_plugin(&root, "bad name", "ns", Kind::Srv).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
