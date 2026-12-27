use super::*;

#[test]
fn rc_commands_skips_blanks_and_comments_but_keeps_numbers() {
    let text = "# terminal_chat startup commands\n\nnamespace load std\n   \n  # indented comment\nstatus busy\n";
    let lines = rc_commands(text, "repl");
    assert_eq!(lines, vec![(3, "namespace load std".to_string()), (6, "status busy".to_string())]);
}

#[test]
fn rc_commands_rejects_continuations_and_trailing_comments() {
    // No continuation syntax: a trailing backslash stays part of the command.
    let lines = rc_commands(
        "say hi \\
say bye
status away # not a comment
",
        "repl",
    );
    assert_eq!(lines[0].1, "say hi \\");
    assert_eq!(lines[1].1, "say bye");
    assert_eq!(lines[2].1, "status away # not a comment");
}

#[test]
fn default_rc_declares_both_order_independent_headers() {
    let text = include_str!("../../../examples/default.tcclirc");
    assert_eq!(text, DEFAULT_RC, "packaged example must match the seeded default rc");
    let (defaults, warnings) = rc::parse_directives_reporting(text);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(defaults.mode.as_deref(), Some("repl"));
    assert_eq!(defaults.initial_plugin.as_deref(), Some("cli-standard"));
    // Header comments are not executable; only namespace load std remains.
    assert_eq!(rc_commands(text, "repl"), vec![(3, "namespace load std".to_string())]);

    // Swapping the two header lines yields the same defaults and commands.
    let swapped = "# Initial plugin = cli-standard\n# default mode = REPL\nnamespace load std\n";
    assert_eq!(rc::parse_directives_reporting(swapped).0, defaults);
    assert_eq!(rc_commands(swapped, "repl"), rc_commands(text, "repl"));
}

#[test]
fn frontend_priority_cli_flags_over_rc_default_over_builtin() {
    let args = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(resolve_frontend(&args(&["tccli"]), None), "repl");
    assert_eq!(resolve_frontend(&args(&["tccli"]), Some("tui")), "tui");
    assert_eq!(resolve_frontend(&args(&["tccli"]), Some("gui")), "gui");
    assert_eq!(resolve_frontend(&args(&["tccli", "--tui"]), Some("gui")), "tui");
    assert_eq!(resolve_frontend(&args(&["tccli", "--gui"]), Some("tui")), "gui");
    // Non-interactive completion generation ignores the rc default mode unless
    // the user explicitly passed a frontend flag.
    assert_eq!(resolve_frontend(&args(&["tccli", "completion", "bash"]), Some("gui")), "repl");
    assert_eq!(
        resolve_frontend(&args(&["tccli", "--gui", "completion", "bash"]), Some("tui")),
        "gui"
    );
}

#[test]
fn later_rc_file_defaults_override_earlier_ones() {
    let mut merged = rc::RcDefaults {
        mode: Some("repl".to_string()),
        initial_plugin: Some("cli-standard".to_string()),
    };
    merge_rc_defaults(
        &mut merged,
        rc::RcDefaults { mode: Some("tui".to_string()), initial_plugin: None },
    );
    assert_eq!(merged.mode.as_deref(), Some("tui"));
    assert_eq!(merged.initial_plugin.as_deref(), Some("cli-standard"));
    merge_rc_defaults(
        &mut merged,
        rc::RcDefaults { mode: None, initial_plugin: Some("example".to_string()) },
    );
    assert_eq!(merged.mode.as_deref(), Some("tui"));
    assert_eq!(merged.initial_plugin.as_deref(), Some("example"));
}

#[test]
fn initial_plugin_uses_rc_value_with_builtin_fallback() {
    let empty = rc::RcDefaults::default();
    assert_eq!(initial_plugin_from_rc(&empty), "cli-standard");
    let custom = rc::RcDefaults { mode: None, initial_plugin: Some("example-plugin".to_string()) };
    assert_eq!(initial_plugin_from_rc(&custom), "example-plugin");
    assert_eq!(plugin_dylib_name("cli-standard"), "cli_standard");
    assert_eq!(plugin_dylib_name("example-plugin"), "example_plugin");
}

#[test]
fn command_yaml_is_filtered_for_the_active_frontend() {
    let yaml = r#"commands:
  - name: repl-only
    type: [repl]
  - name: tui-only
    type: [tui]
  - name: gui-only
    type: [gui]
  - name: windowed
    type: [ui]
    subcommands:
      - name: inner
      - name: repl-inner
        type: [repl]
  - name: everywhere
"#;
    let has = |doc: &str, name: &str| doc.contains(&format!("name: {name}"));
    let repl = filter_command_yaml_for_frontend(yaml, "repl");
    assert!(has(&repl, "repl-only") && has(&repl, "everywhere"), "{repl}");
    assert!(
        !has(&repl, "tui-only") && !has(&repl, "gui-only") && !has(&repl, "windowed"),
        "{repl}"
    );
    let tui = filter_command_yaml_for_frontend(yaml, "tui");
    assert!(has(&tui, "tui-only") && has(&tui, "windowed") && has(&tui, "inner"), "{tui}");
    assert!(!has(&tui, "repl-inner"), "repl-only subcommand removed: {tui}");
    assert!(!has(&tui, "gui-only") && !has(&tui, "repl-only"), "{tui}");
    let gui = filter_command_yaml_for_frontend(yaml, "gui");
    assert!(has(&gui, "gui-only") && has(&gui, "windowed") && has(&gui, "inner"), "{gui}");
    assert!(!has(&gui, "tui-only") && !has(&gui, "repl-only"), "{gui}");
    let parsed: serde_yaml::Value = serde_yaml::from_str(&repl).unwrap();
    assert!(parsed.get("commands").and_then(|c| c.as_sequence()).is_some());
}

#[test]
fn i18n_lookup_en_zh_and_fallback() {
    use crate::i18n::{Lang, t_lang};
    assert_eq!(t_lang(Lang::En, "menu.file"), "File");
    assert_eq!(t_lang(Lang::ZhCn, "menu.file"), "文件");
    // Unknown key resolves to the generic fallback; the key is never echoed back.
    assert_eq!(t_lang(Lang::En, "no.such.key"), "(message unavailable)");
    assert_eq!(t_lang(Lang::ZhCn, "no.such.key"), "（消息不可用）");
}

static STUB_CMDS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STUB_SPEC: Mutex<Vec<(String, i32, i32, String)>> = Mutex::new(Vec::new());
static STUB_CUSTOM: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STUB_OPTIONS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STUB_OPTION_VALUE_ROWS: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

unsafe extern "C" fn stub_list_commands(
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> cli_core_types::Result {
    let rows: Vec<safer_ffi::String> =
        STUB_CMDS.lock().unwrap().iter().map(|s| s.clone().into()).collect();
    out.write(rows.into());
    cli_core_types::Result::success()
}
const STUB_LIST_COMMANDS: tui::ListCommandsFn = stub_list_commands;

unsafe extern "C" fn stub_arg_spec(
    path: &safer_ffi::String,
    arg_index: &i32,
    out: Out<'_, safer_ffi::String>,
) -> cli_core_types::Result {
    let table = STUB_SPEC.lock().unwrap().clone();
    let parts: Vec<&str> = path.split_whitespace().collect();
    let mut best: Option<(String, usize)> = None;
    for entry in &table {
        let key_parts: Vec<&str> = entry.0.split_whitespace().collect();
        if parts.starts_with(&key_parts[..]) {
            match &best {
                Some((_, d)) if *d >= key_parts.len() => {}
                _ => best = Some((entry.0.clone(), key_parts.len())),
            }
        }
    }
    let row = match best {
        Some((key, depth)) => {
            let param = arg_index - depth as i32 + 1;
            table
                .iter()
                .find(|(p, i, _, _)| p == &key && *i == param)
                .map(|(_, _, k, c)| format!("{k}|{c}"))
                .unwrap_or_else(|| "8|".to_string())
        }
        None => "8|".to_string(),
    };
    out.write(row.into());
    cli_core_types::Result::success()
}
const STUB_ARG_SPEC: tui::ArgSpecFn = stub_arg_spec;

unsafe extern "C" fn stub_complete_arg(
    _argv: &safer_ffi::Vec<safer_ffi::String>,
    _arg_index: &i32,
    prefix: &safer_ffi::String,
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> cli_core_types::Result {
    let needle = prefix.to_string();
    let rows: Vec<safer_ffi::String> = STUB_CUSTOM
        .lock()
        .unwrap()
        .iter()
        .cloned()
        .filter(|s| s.starts_with(&needle))
        .map(|s| s.into())
        .collect();
    out.write(rows.into());
    cli_core_types::Result::success()
}
const STUB_COMPLETE_ARG: tui::CompleteArgHostFn = stub_complete_arg;

unsafe extern "C" fn stub_registered_options(
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> cli_core_types::Result {
    let rows: Vec<safer_ffi::String> =
        STUB_OPTIONS.lock().unwrap().iter().map(|s| s.clone().into()).collect();
    out.write(rows.into());
    cli_core_types::Result::success()
}
const STUB_REG_OPTIONS: tui::GetRegisteredOptionsFn = stub_registered_options;

unsafe extern "C" fn stub_option_values(
    key: &safer_ffi::String,
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> cli_core_types::Result {
    let needle = key.trim().to_uppercase();
    let values: Vec<String> = STUB_OPTION_VALUE_ROWS
        .lock()
        .unwrap()
        .iter()
        .find(|(k, _)| k.to_uppercase() == needle)
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let rows: Vec<safer_ffi::String> = values.into_iter().map(|s| s.into()).collect();
    out.write(rows.into());
    cli_core_types::Result::success()
}
const STUB_OPTION_VALUES: tui::GetOptionValuesFn = stub_option_values;

fn stub_helper() -> ClapHelper {
    ClapHelper {
        cli: Command::new("tc-cli").no_binary_name(true),
        options: Vec::new(),
        plugins: Vec::new(),
        list_commands: Some(STUB_LIST_COMMANDS),
        list_subcommands: None,
        arg_spec: Some(STUB_ARG_SPEC),
        complete_arg: Some(STUB_COMPLETE_ARG),
        remote_list_dir: None,
        get_all_plugins: None,
        get_registered_options: Some(STUB_REG_OPTIONS),
        get_option_values: Some(STUB_OPTION_VALUES),
    }
}

#[test]
fn repl_command_names_come_from_core_table() {
    *STUB_CMDS.lock().unwrap() = vec!["msg".into(), "ls".into()];
    let h = stub_helper();
    assert_eq!(h.core_candidates(&[], 0, "m"), vec!["msg".to_string()]);
    assert_eq!(h.core_candidates(&[], 0, ""), vec!["msg", "ls"]);
}

#[test]
fn repl_plugin_arg_uses_plugin_snapshot() {
    *STUB_SPEC.lock().unwrap() = vec![("plugin load".into(), 1, 6, String::new())];
    let mut h = stub_helper();
    h.plugins = vec![("cli-standard".into(), "std".into())];
    assert_eq!(
        h.core_candidates(&["plugin".to_string(), "load".to_string()], 2, "cli"),
        vec!["cli-standard".to_string()]
    );
}

#[test]
fn repl_custom_arg_routes_to_plugin_callback() {
    *STUB_SPEC.lock().unwrap() = vec![("do thing".into(), 1, 0, "USER".into())];
    *STUB_CUSTOM.lock().unwrap() = vec!["alice".into(), "bob".into()];
    let h = stub_helper();
    assert_eq!(
        h.core_candidates(&["do".to_string(), "thing".to_string()], 2, "a"),
        vec!["alice".to_string()]
    );
}

#[test]
fn repl_option_value_completes_registered_key_candidates() {
    *STUB_OPTIONS.lock().unwrap() = vec!["LANGUAGE".into(), "PREFER_COMMAND_LINE".into()];
    *STUB_OPTION_VALUE_ROWS.lock().unwrap() = vec![
        ("LANGUAGE".into(), vec!["en-us".into(), "zh-cn".into(), "zh-tw".into(), "ja-jp".into()]),
        ("PREFER_COMMAND_LINE".into(), vec!["yes".into(), "no".into()]),
    ];
    let h = stub_helper();
    // 值位置：已注册 LANGUAGE 返回语言码候选，按前缀过滤。
    assert_eq!(
        h.core_candidates(&["setg".into(), "LANGUAGE".into()], 2, "zh"),
        vec!["zh-cn".to_string(), "zh-tw".to_string()]
    );
    // 未注册 key 不进入值位置补全。
    assert!(h.core_candidates(&["setg".into(), "SERVER".into()], 2, "127").is_empty());
}
#[test]
fn option_candidates_match_prefix_case_insensitive() {
    let opts = vec!["SERVER".into(), "PORT".into(), "PREFER_COMMAND_LINE".into()];
    let c = option_candidates(&opts, Some("set"), 1, "pre");
    assert_eq!(c, vec!["PREFER_COMMAND_LINE".to_string()]);
}

#[test]
fn option_candidates_empty_wrong_command_or_position() {
    let opts = vec!["SERVER".into()];
    // 非选项命令不补全选项 key。
    assert!(option_candidates(&opts, Some("msg"), 1, "se").is_empty());
    // 第 2 参（值位置）不补全选项 key。
    assert!(option_candidates(&opts, Some("set"), 2, "se").is_empty());
    // 无命令首词时不补全。
    assert!(option_candidates(&opts, None, 1, "se").is_empty());
}

#[test]
fn repl_echo_line_prefixes_command() {
    assert_eq!(repl_echo_line("unload plugin cli-standard"), "tc> unload plugin cli-standard");
}

#[test]
fn branch_label_strips_prefix_and_falls_back_to_detached_hash() {
    assert_eq!(branch_label_of(Some("refs/heads/main"), Some("897f7d5")), "main");
    assert_eq!(branch_label_of(Some("refs/tags/v1"), Some("897f7d5")), "refs/tags/v1");
    assert_eq!(branch_label_of(None, Some("897f7d5")), "detached:897f7d5");
    assert_eq!(branch_label_of(None, None), "unknown");
}
