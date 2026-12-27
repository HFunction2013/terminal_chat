//! translation-cli: user translation dictionaries for the terminal client (#180).
//!
//! Loads `<data dir>/translations/*.toml` at startup and on
//! `translation reload`, reporting every row through the host hook
//! `register_i18n_entry`. Because the host dictionary is keyed by message id
//! and the last writer wins, a user row silently overrides the built-in text
//! without touching the compiled dictionaries.

mod commands;
mod dict;

use cli_core_types::{HostMetadata, PluginMetadata, PluginResult, Result as CmdResult};
use libloading::Library;
use safer_ffi::ffi_export;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::sync::{LazyLock, OnceLock};

static METADATA: LazyLock<PluginMetadata> = LazyLock::new(|| PluginMetadata {
    command_yaml: include_str!(concat!(env!("OUT_DIR"), "/commands.yaml")).into(),
    name: "translation-cli".into(),
    dylib_name: "translation_cli".into(),
    command_name: "translation".into(),
    version: env!("CARGO_PKG_VERSION").into(),
    author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
    description: "user translation dictionaries that override built-in text.".into(),
    homepage: "".into(),
    license: option_env!("CARGO_PKG_LICENSE").unwrap_or("UNLICENSED").into(),
    min_host_version: TaggedOption::Some("0.1.0".into()),
    max_host_version: TaggedOption::None,
});

static LIB: OnceLock<Library> = OnceLock::new();

/// Host library handle, available once `on_init_plugin` ran.
pub(crate) fn core_lib() -> Option<&'static Library> {
    LIB.get()
}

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
    init_library(&h_meta.cli_core_path);
    let snap = dict::reload();
    PluginResult {
        success: true.into(),
        exit_code: 0,
        msg: TaggedOption::Some(format!("loaded {} translation rows", snap.total).into()),
    }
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
