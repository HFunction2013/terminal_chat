use cli_core_types::Result as CmdResult;
use cli_core_types::{HostMetadata, LookupI18nFn, PluginMetadata, PluginResult};
use libloading::Library;
use safer_ffi::ffi_export;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;
use std::sync::LazyLock;
use std::sync::OnceLock;

#[allow(dead_code)] // 生成模块的 t / t_lang / Lang 保留供测试与兜底，生产路径走 `tr()`。
mod i18n {
    include!(concat!(env!("OUT_DIR"), "/trans.rs"));
}

/// core `lookup_i18n` 符号缓存；旧核心无此符号时为 `None`，取通用回退文本。
static LOOKUP_I18N: OnceLock<Option<LookupI18nFn>> = OnceLock::new();

/// Last-resort text when the lookup is unavailable; the internal key is never
/// surfaced to the user.
const GENERIC_FALLBACK: &str = "(message unavailable)";

fn lookup_fn() -> Option<LookupI18nFn> {
    *LOOKUP_I18N.get_or_init(|| {
        let lib = LIB.get()?;
        unsafe { lib.get::<LookupI18nFn>(b"lookup_i18n\0").ok().map(|s| *s) }
    })
}

/// 插件侧翻译辅助：经 core `lookup_i18n` 按当前语言取译文；符号缺失 / 未知 key
/// 回退安全通用文本，绝不回显 key。供本批次 UI 与下一批命令提示复用。
pub(crate) fn tr(key: &str) -> String {
    let Some(f) = lookup_fn() else { return GENERIC_FALLBACK.to_string() };
    let mut buf: ManuallyDrop<safer_ffi::String> =
        ManuallyDrop::new(safer_ffi::String::from(String::new()));
    let _ = f(&key.into(), Out::from(&mut buf));
    ManuallyDrop::into_inner(buf).to_string()
}

static METADATA: LazyLock<PluginMetadata> = LazyLock::new(|| PluginMetadata {
    command_yaml: include_str!(concat!(env!("OUT_DIR"), "/commands.yaml")).into(),
    name: "cli-standard".into(),
    dylib_name: "cli_standard".into(),
    command_name: "std".into(),
    version: env!("CARGO_PKG_VERSION").into(),
    author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
    description: "cli standard commands.".into(),
    homepage: "".into(),
    license: option_env!("CARGO_PKG_LICENSE").unwrap_or("UNLICENSED").into(),
    min_host_version: TaggedOption::Some("0.1.0".into()),
    max_host_version: TaggedOption::None,
});

static LIB: OnceLock<Library> = OnceLock::new();

fn init_library(path: &str) -> &Library {
    LIB.get_or_init(|| unsafe { Library::new(path).expect("Failed to load library") })
}

mod cmd_i18n;
mod commands;
mod connection;
pub mod editor;
mod forms;
pub mod local;
mod menu;
mod session;
mod setting_report;
mod sidebar;
mod statusbar;
mod terminal;
mod views;
mod command {
    use std::sync::LazyLock;

    use crate::METADATA;

    include!(concat!(env!("OUT_DIR"), "/command.rs"));
    pub static CMD: LazyLock<Command> = LazyLock::new(|| {
        add_commands(
            Command::new(&*METADATA.command_name)
                .version(&*METADATA.version)
                .author(&*METADATA.author)
                .about(&*METADATA.description),
        )
    });
}
#[ffi_export]
pub fn get_plugin_metadata(out: Out<'_, PluginMetadata>) -> CmdResult {
    out.write(METADATA.clone());
    CmdResult::success()
}

/// 本插件认识的内置选项 key 与可读说明（与代码读取处保持同步）。
const BUILTIN_OPTIONS: &[(&str, &str)] = &[
    ("SERVER", "Server address to connect to"),
    ("PORT", "Server port"),
    ("USERNAME", "Display nickname"),
    ("QUIET", "Mute pushed messages"),
    ("PREFER_COMMAND_LINE", "Prefer command-line entry over parameter forms"),
    ("EDITOR", "External editor command"),
    ("LANGUAGE", "Interface language code"),
    ("LOGLEVEL", "Client log level (error|info|verbose|silly)"),
    ("PORTABLE", "Keep the client data directory under the current working directory (yes/no)"),
    ("HISTORY_FILE", "Command history file path (overrides the default .tcclihistory location)"),
    ("FEEDBACK", "Website feedback endpoint URL"),
    ("REGISTRY", "Plugin registry directory or URL (no built-in default)"),
    ("SHOW_SIDEBAR", "Show the sidebar in the TUI and GUI (yes/no)"),
    ("SHOW_STATUSBAR", "Show the status bar in the TUI and GUI (yes/no)"),
    (
        "SHOW_NOTIFICATION",
        "Show the notification badge and right-side message bar in the TUI and GUI (yes/no)",
    ),
    ("TIMESTAMP", "Status-bar timestamp format: human (default) or raw epoch seconds"),
    (
        "VERIFY_SERVER_CERTIFICATE",
        "Verify the server certificate and handshake signature (on/off, default off)",
    ),
    (
        "SERVER_CA_CERTIFICATE",
        "PEM file with trusted CA certificates for VERIFY_SERVER_CERTIFICATE",
    ),
    ("SERVER_PASSWORD", "Optional server password"),
];

#[ffi_export]
pub fn on_init_plugin(h_meta: HostMetadata) -> PluginResult {
    let lib = init_library(&h_meta.cli_core_path);
    // 把内置选项登记进宿主注册表；未注册的 key 在 set/setg 时会被拒绝。
    cli_core_macros::load_core_symbols!(
        lib,
        register_option,
        register_i18n_entry,
        register_completion_category
    );
    // savedInstance 基准目录跟随标准插件的本地数据目录（portable/TC_DATA_DIR 一致，#208）。
    if let Ok(set_base) =
        unsafe { lib.get::<cli_core_types::SetSavedInstanceBaseFn>(b"set_saved_instance_base\0") }
    {
        let _ = set_base(&local::base_dir().to_string_lossy().as_ref().to_string().into());
    }
    for (key, description) in BUILTIN_OPTIONS {
        let _ =
            register_option(&safer_ffi::String::from(*key), &safer_ffi::String::from(*description));
    }
    let _ = register_completion_category(
        &"UI_COMPONENT".into(),
        &"sidebar,statusbar,notification".into(),
    );
    // 上报编译期词典条目；归属由 core 初始化上下文记为 `cli-standard`，
    // 卸载时随 `unregister_by_owner` 一并清理，插件侧不手写清理表。
    for (key, en, zh, zh_tw, ja) in crate::i18n::entries() {
        let _ = register_i18n_entry(
            &safer_ffi::String::from(*key),
            &safer_ffi::String::from(*en),
            &safer_ffi::String::from(*zh),
            &safer_ffi::String::from(*zh_tw),
            &safer_ffi::String::from(*ja),
        );
    }
    load_user_translations(lib);
    views::register_views(lib);
    menu::register_menu(lib);
    forms::register_forms(lib);
    forms::register_form_menu_items(lib);
    sidebar::register_sidebar(lib);
    statusbar::register_statusbar(lib);
    PluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}

/// 取走异步推送队列（QUIET on 时静默），供 cli 主程序后台线程显示。
#[ffi_export]
pub fn cli_take_pushes() -> safer_ffi::Vec<safer_ffi::String> {
    crate::connection::take_pushes().into_iter().map(|s| s.into()).collect::<Vec<_>>().into()
}

#[ffi_export]
pub fn run_command(args: &safer_ffi::Vec<safer_ffi::String>) -> CmdResult {
    crate::views::invalidate_remote_view();
    // `run_command_impl`` will get `std` added;
    // let full_args: Vec<String> =
    //     std::iter::once("tc-cli".to_string()).chain(args.iter().map(|s| s.to_string())).collect();

    let full_args_refs: Vec<&str> = args.iter().map(|s| s.as_ref()).collect();
    let recorded = full_args_refs.join(" ");
    if !recorded.trim().is_empty() {
        crate::local::append_cmd_history(&recorded);
    }

    // 每次执行前按当前语言现译命令树：`CMD` 只保留原始英文骨架，避免首次构建时
    // 把 about/help 固化成当时语言，之后 `setg LANGUAGE` 切换不生效。
    let cmd = crate::cmd_i18n::localize_commands((*command::CMD).clone());
    match cmd.try_get_matches_from(&full_args_refs) {
        Ok(matches) => {
            // IN_CMD.store(true, Ordering::SeqCst);
            // cli_core will store it.
            // let _guard = CommandGuard;
            let result = commands::dispatch(&matches);
            match result {
                Ok(()) => CmdResult::success(),
                Err(e) => CmdResult::error(&e.to_string()),
            }
        }
        Err(err) => CmdResult::error(&err.to_string()),
    }
}

#[ffi_export]
pub fn on_shutdown_plugin() -> PluginResult {
    PluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}

/// 列举远端目录条目名（供 TUI 路径补全同步取候选）。失败或目录为空时回填空列表。
#[ffi_export]
pub fn list_remote_dir(
    dir: &safer_ffi::String,
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> CmdResult {
    let req = protos::remote::fs::LsRequest { dir: dir.to_string() };
    let resp: protos::remote::fs::LsResponse = match crate::connection::rpc("remote_ls", &req) {
        Ok(r) => r,
        Err(e) => {
            out.write(Vec::new().into());
            return CmdResult::error(&e.to_string());
        }
    };
    let names: Vec<safer_ffi::String> = if resp.success {
        resp.entries
            .iter()
            .map(|e| {
                let name = if e.is_dir { format!("{}/", e.name) } else { e.name.clone() };
                name.into()
            })
            .collect()
    } else {
        Vec::new()
    };
    out.write(names.into());
    CmdResult::success()
}

/// 查询当前是否已建立 TCP 连接（1=已连接，0=未连接），供 TUI 闸门判断。
#[ffi_export]
pub fn is_connected() -> i32 {
    crate::connection::is_connected() as i32
}

#[cfg(test)]
mod option_tests {
    #[test]
    fn verify_certificate_options_are_registered() {
        assert!(crate::BUILTIN_OPTIONS.iter().any(|(key, _)| *key == "VERIFY_SERVER_CERTIFICATE"));
        assert!(crate::BUILTIN_OPTIONS.iter().any(|(key, _)| *key == "SERVER_CA_CERTIFICATE"));
        assert!(crate::BUILTIN_OPTIONS.iter().any(|(key, _)| *key == "SERVER_PASSWORD"));
    }
}

#[cfg(test)]
mod alias_tests {
    /// Short aliases from `commands.yaml` must survive the per-run tree rebuild
    /// and route to the real subcommand (#215): `ls` for every `list`, and
    /// `rm`/`del`/`delete` for destructive commands.
    #[test]
    fn yaml_aliases_route_to_the_real_subcommand() {
        let cmd = crate::cmd_i18n::localize_commands((*crate::command::CMD).clone());
        fn deepest(matches: &clap::ArgMatches) -> Option<String> {
            match matches.subcommand() {
                Some((name, next)) => deepest(next).or(Some(name.to_string())),
                None => None,
            }
        }
        let sub = |args: &[&str]| -> Option<String> {
            let matches = cmd.clone().try_get_matches_from(args).ok()?;
            deepest(&matches)
        };
        assert_eq!(sub(&["tccli", "sessions", "ls"]).as_deref(), Some("list"));
        assert_eq!(sub(&["tccli", "plugin", "ls"]).as_deref(), Some("list"));
        assert_eq!(sub(&["tccli", "namespace", "ls"]).as_deref(), Some("list"));
        assert_eq!(sub(&["tccli", "tcpm", "ls"]).as_deref(), Some("list"));
        // `plugin unload` answers to the removal verbs; `tcpm uninstall` keeps its own.
        for alias in ["uninstall", "remove", "rm", "del"] {
            assert_eq!(
                sub(&["tccli", "plugin", alias, "some-plugin"]).as_deref(),
                Some("unload"),
                "`plugin {alias}` routes to `plugin unload`"
            );
        }
        assert_eq!(
            sub(&["tccli", "tcpm", "rm", "some-plugin"]).as_deref(),
            Some("uninstall"),
            "`tcpm rm` routes to `tcpm uninstall`"
        );
        // `workspace delete` gained `rm`/`remove`; the parent keeps it unambiguous.
        assert_eq!(sub(&["tccli", "workspace", "rm", "-w", "work"]).as_deref(), Some("delete"));
        assert_eq!(sub(&["tccli", "workspace", "remove", "-w", "work"]).as_deref(), Some("delete"));
        assert_eq!(sub(&["tccli", "ui", "component", "rm", "sidebar"]).as_deref(), Some("remove"));
    }
}

#[cfg(test)]
mod i18n_tests {
    use super::i18n::{Lang, t_lang};

    #[test]
    fn prompt_entries_lookup_both_languages() {
        assert_eq!(t_lang(Lang::En, "std.prompt.task.cancelled"), "[*] Task #{id} cancelled.");
        assert_eq!(t_lang(Lang::ZhCn, "std.prompt.task.cancelled"), "[*] 任务 #{id} 已取消。");
    }

    #[test]
    fn unknown_key_falls_back_to_generic_text() {
        assert_eq!(t_lang(Lang::En, "std.prompt.missing.key"), "(message unavailable)");
        assert_eq!(t_lang(Lang::ZhCn, "std.prompt.missing.key"), "（消息不可用）");
    }

    #[test]
    fn help_metadata_entries_lookup_both_languages() {
        assert_eq!(t_lang(Lang::En, "std.help.setg.about"), "Set global options");
        assert_eq!(t_lang(Lang::ZhCn, "std.help.setg.about"), "设置全局选项");
        assert_eq!(t_lang(Lang::En, "std.help.create.alias.cmd.help"), "alias source");
        assert_eq!(t_lang(Lang::ZhCn, "std.help.create.alias.cmd.help"), "别名来源命令");
    }

    #[test]
    fn deprecated_legacy_about_entries_both_languages() {
        // Legacy top-level load/unload about entries must carry the deprecation marker.
        let legacy = [
            "std.help.load.about",
            "std.help.load.plugin.about",
            "std.help.load.namespace.about",
            "std.help.unload.about",
            "std.help.unload.plugin.about",
            "std.help.unload.namespace.about",
        ];
        for key in legacy {
            let en = t_lang(Lang::En, key);
            let zh = t_lang(Lang::ZhCn, key);
            assert!(en.to_lowercase().contains("deprecated"), "{key} en: {en}");
            assert!(zh.contains("已弃用"), "{key} zh: {zh}");
        }
        // Replacement grouped commands must NOT be marked deprecated.
        let grouped = [
            "std.help.plugin.load.about",
            "std.help.plugin.unload.about",
            "std.help.namespace.load.about",
            "std.help.namespace.unload.about",
        ];
        for key in grouped {
            let en = t_lang(Lang::En, key);
            let zh = t_lang(Lang::ZhCn, key);
            assert!(!en.to_lowercase().contains("deprecated"), "{key} en: {en}");
            assert!(!zh.contains("已弃用"), "{key} zh: {zh}");
        }
    }

    #[test]
    fn zh_tw_and_ja_entries_populated() {
        // Every cli-standard entry must carry a Traditional Chinese and Japanese
        // translation; an empty column would silently fall back to English.
        for (key, _en, _zh, zh_tw, ja) in super::i18n::entries() {
            assert!(!zh_tw.is_empty(), "missing zh-tw: {key}");
            assert!(!ja.is_empty(), "missing ja: {key}");
        }
    }

    #[test]
    fn four_language_lookup_sample() {
        assert_eq!(t_lang(Lang::ZhTw, "std.group.connection"), "連線");
        assert_eq!(t_lang(Lang::Ja, "std.group.connection"), "接続");
        assert_eq!(
            t_lang(Lang::ZhTw, "std.msg.restart.soft"),
            "執行態已重載（別名、巨集、配置）；連線與插件保持不變。"
        );
        assert_eq!(
            t_lang(Lang::Ja, "std.msg.restart.soft"),
            "実行状態を再読み込みしました（エイリアス、マクロ、設定）。接続とプラグインは保持されます。"
        );
    }
}

/// Load user overrides from `<data-dir>/translations.toml`. Format: each
/// top-level key is an i18n key mapped to a table with `en`, `zh`, `zh_tw`
/// and/or `ja`; user entries override built-in entries registered above.
fn load_user_translations(lib: &Library) {
    let path = crate::local::base_dir().join("translations.toml");
    let Ok(text) = std::fs::read_to_string(path) else { return };
    let Ok(value) = toml::from_str::<toml::Value>(&text) else { return };
    let Some(table) = value.as_table() else { return };
    cli_core_macros::load_core_symbols!(lib, register_i18n_entry);
    for (key, v) in table {
        let Some(fields) = v.as_table() else { continue };
        let get = |name: &str| fields.get(name).and_then(|x| x.as_str()).unwrap_or("");
        let _ = register_i18n_entry(
            &safer_ffi::String::from(key.as_str()),
            &safer_ffi::String::from(get("en")),
            &safer_ffi::String::from(get("zh")),
            &safer_ffi::String::from(get("zh_tw")),
            &safer_ffi::String::from(get("ja")),
        );
    }
}
