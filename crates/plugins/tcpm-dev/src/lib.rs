//! tcpm-dev: client-side plugin manager (#181).
//!
//! Commands live under `tcpm`; the registry comes from `setg REGISTRY <value>`
//! (see `source.rs`). Local registry directories are read directly, GitHub
//! repositories are fetched through the `gh` CLI, and a connected server can
//! install, remove and receive published plugins over the `tcpm_*` channels
//! that `tcpm-srv` registers.

mod commands;
mod registry;
mod source;

use base64::Engine;
use cli_core_types::{
    HostMetadata, PluginMetadata, PluginResult, Result as CmdResult, ui_action_kind,
};
use libloading::Library;
use prost::Message;
use safer_ffi::ffi_export;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;
use std::sync::{LazyLock, OnceLock};

static METADATA: LazyLock<PluginMetadata> = LazyLock::new(|| PluginMetadata {
    command_yaml: include_str!(concat!(env!("OUT_DIR"), "/commands.yaml")).into(),
    name: "tcpm-dev".into(),
    dylib_name: "tcpm_dev".into(),
    command_name: "tcpm".into(),
    version: env!("CARGO_PKG_VERSION").into(),
    author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
    description: "browse, install, remove and publish plugins from a registry.".into(),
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

/// Send one RPC over the session and return the response payload bytes.
pub(crate) fn send_request(channel: &str, payload: &[u8]) -> anyhow::Result<Vec<u8>> {
    let lib = LIB.get().ok_or_else(|| anyhow::anyhow!("`cli-core` not initialized"))?;
    cli_core_macros::load_core_symbols!(lib, server_request);

    let encoded = base64::engine::general_purpose::STANDARD.encode(payload);
    let mut out: ManuallyDrop<safer_ffi::String> = ManuallyDrop::new("".into());
    let res = server_request(&channel.into(), &encoded.into(), Out::from(&mut out));
    if res.code != 0 {
        return Err(anyhow::anyhow!(res.message.to_string()));
    }
    let reply = ManuallyDrop::into_inner(out).to_string();
    if reply.is_empty() {
        return Ok(Vec::new());
    }
    base64::engine::general_purpose::STANDARD
        .decode(reply)
        .map_err(|e| anyhow::anyhow!("server reply is not valid base64: {e}"))
}

/// Whether a server session is active.
pub(crate) fn server_connected() -> bool {
    let Some(lib) = LIB.get() else { return false };
    cli_core_macros::load_core_symbols!(lib, server_connected);
    let mut out: ManuallyDrop<i32> = ManuallyDrop::new(0);
    let res = server_connected(Out::from(&mut out));
    res.code == 0 && ManuallyDrop::into_inner(out) != 0
}

/// Decode a response, treating an empty payload as an empty message.
pub(crate) fn decode<T: Message + Default>(bytes: &[u8]) -> anyhow::Result<T> {
    if bytes.is_empty() {
        return Ok(T::default());
    }
    T::decode(bytes).map_err(|e| anyhow::anyhow!("bad response: {e}"))
}

/// Menu labels and command descriptions reported to the host dictionary.
fn register_translations(lib: &Library) {
    cli_core_macros::load_core_symbols!(lib, register_i18n_entry, register_option);
    let rows: [(&str, &str, &str, &str, &str); 5] = [
        ("tcpm.group", "Plugins", "插件", "外掛", "プラグイン"),
        ("tcpm.menu.list", "Browse registry", "浏览注册表", "瀏覽註冊表", "レジストリを見る"),
        (
            "tcpm.menu.installed",
            "Installed plugins",
            "已安装插件",
            "已安裝外掛",
            "インストール済み",
        ),
        ("tcpm.menu.registry", "Registry source", "注册表源", "註冊表來源", "レジストリ元"),
        (
            "REGISTRY",
            "Plugin registry (directory or GitHub repository)",
            "插件注册表（目录或 GitHub 仓库）",
            "外掛註冊表（目錄或 GitHub 儲存庫）",
            "プラグイン レジストリ",
        ),
    ];
    for (key, en, zh, zh_tw, ja) in rows {
        if key == "REGISTRY" {
            let _ = register_option(&key.into(), &en.into());
            continue;
        }
        let _ = register_i18n_entry(&key.into(), &en.into(), &zh.into(), &zh_tw.into(), &ja.into());
    }
}

/// TUI menu entries: one group holding the three read-only views.
fn register_menu(lib: &Library) {
    cli_core_macros::load_core_symbols!(lib, register_menu_item);
    let rows: [(&str, &str); 3] = [
        ("tcpm.menu.list", "tcpm list"),
        ("tcpm.menu.installed", "tcpm installed"),
        ("tcpm.menu.registry", "tcpm registry"),
    ];
    for (label, argv) in rows {
        let _ = register_menu_item(
            &label.into(),
            &"tcpm.group".into(),
            &"M".into(),
            &ui_action_kind::RUN,
            &argv.into(),
            &"".into(),
        );
    }
}

#[ffi_export]
pub fn get_plugin_metadata(out: Out<'_, PluginMetadata>) -> CmdResult {
    out.write(METADATA.clone());
    CmdResult::success()
}

#[ffi_export]
pub fn on_init_plugin(h_meta: HostMetadata) -> PluginResult {
    let lib = init_library(&h_meta.cli_core_path);
    register_translations(lib);
    register_menu(lib);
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
