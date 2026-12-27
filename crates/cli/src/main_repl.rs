/// Human-readable branch label. When HEAD is detached (e.g. a CI checkout), the
/// short commit hash is shown instead of a bare "no branch".
fn branch_label_of(head_ref: Option<&str>, short_hash: Option<&str>) -> String {
    match head_ref {
        Some(r) => r.strip_prefix("refs/heads/").unwrap_or(r).to_string(),
        None => {
            short_hash.map(|h| format!("detached:{h}")).unwrap_or_else(|| "unknown".to_string())
        }
    }
}

fn branch_label() -> String {
    branch_label_of(built_info::GIT_HEAD_REF, built_info::GIT_COMMIT_HASH_SHORT)
}

pub(crate) fn welcome_text(b: bool) -> String {
    let mut s = format!(
        "{} {}({}) ({}, {}, {})",
        built_info::PKG_NAME,
        built_info::PKG_VERSION,
        built_info::PROFILE,
        branch_label(),
        built_info::GIT_COMMIT_HASH_SHORT.unwrap_or("unknown"),
        built_info::BUILT_TIME_UTC,
    );
    s.push_str(&format!("\n[{}] on {}", built_info::RUSTC_VERSION, built_info::CFG_OS));
    if b {
        s.push_str(&format!("\n{}", crate::tr("repl.welcome_tip")));
    }
    s
}

fn welcome(b: bool) {
    println!("{}", welcome_text(b));
}

pub(crate) fn build_info_text() -> String {
    format!(
        r"=== built::info ===
PKG_NAME: {}
PKG_VERSION: {}
TARGET: {}
HOST: {} ({})
PROFILE: {} (OPT_LEVEL: {})
RUSTC_VERSION: {}
BUILT_TIME_UTC: {}
GIT_BRANCH :{}
GIT_VERSION: {:?}
GIT_DIRTY: {:?}
GIT_COMMIT_HASH: {:?}
=== end of built::info ===",
        built_info::PKG_NAME,
        built_info::PKG_VERSION,
        built_info::TARGET,
        built_info::HOST,
        built_info::CFG_OS,
        built_info::PROFILE,
        built_info::OPT_LEVEL,
        built_info::RUSTC_VERSION,
        built_info::BUILT_TIME_UTC,
        branch_label(),
        built_info::GIT_VERSION.unwrap_or("unknown"),
        built_info::GIT_DIRTY.unwrap_or(false),
        built_info::GIT_COMMIT_HASH.unwrap_or("unknown"),
    )
}

fn build_info() {
    println!("{}", build_info_text());
}

pub(crate) fn copyright_text() -> String {
    "Copyright (c) 2026 HFunction2013. All Rights Reserved.".to_string()
}

fn print_copyright() {
    println!("{}", copyright_text());
}

pub(crate) fn license_text() -> String {
    include_str!("../../../LICENSE").to_string()
}

fn print_license() {
    println!("{}", license_text());
}

/// 随机一句 fortune；供 REPL 与 TUI 内置命令复用。
pub(crate) fn saying_text() -> Option<String> {
    rs_fortune::choose_fortune(FORTUNE_TEXT).map(|s| s.to_string())
}

/// 内置 / 常用命令帮助文本；供 REPL 终端输出与 TUI 帮助弹窗复用。
pub(crate) fn builtin_help_lines() -> Vec<String> {
    let t = crate::tr;
    vec![
        t("help.line1").to_string(),
        t("help.line2").to_string(),
        t("help.line3").to_string(),
        t("help.line4").to_string(),
        t("help.line5").to_string(),
    ]
}

fn sha256_hex<T: AsRef<[u8]>>(data: T) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data.as_ref());
    format!("{:x}", hasher.finalize())
}

fn print_banner(colored: &String) {
    print!("{colored}");
}

fn colorize_string(cfg: &Config, input: &str) -> io::Result<String> {
    let mut output = Vec::new();
    let mut printer = Printer::new(cfg, true, choose_color_mode(cfg), initial_offset(cfg.seed));

    printer.print_text(input, &mut output)?;
    printer.finalize(&mut output)?;

    let colored =
        String::from_utf8(output).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(colored)
}

struct AtExit;
impl Drop for AtExit {
    fn drop(&mut self) {
        #[cfg(not(debug_assertions))]
        let _ = execute!(stdout(), LeaveAlternateScreen, Show);
    }
}

type SetStartupStateFn = unsafe extern "C" fn(&i32) -> cli_core_types::Result;

/// Notify cli-core that startup rc/command execution is in progress (#172).
fn set_startup_state(on: bool) {
    let Some(lib) = try_get_cli_core() else { return };
    if let Ok(f) = unsafe { lib.get::<SetStartupStateFn>(b"set_startup_state") } {
        let flag = i32::from(on);
        let _ = unsafe { f(&flag) };
    }
}

fn prepare_startup() -> String {
    set_startup_state(true);
    // TODO: stub tasks.
    let t = crate::tr;
    let tasks: Vec<(String, u64)> = vec![
        (t("start.loading_config").to_string(), 10),
        (t("start.initializing_modules").to_string(), 10),
        (t("start.connecting_server").to_string(), 10),
        (t("start.verifying_assets").to_string(), 20),
        (t("start.starting_services").to_string(), 10),
    ];

    let total_target: u64 = tasks.iter().map(|(_, t)| t).sum();

    let running = Arc::new(AtomicBool::new(true));
    let running_anim = running.clone();

    let progress = Arc::new(AtomicU64::new(0));
    let progress_pb = progress.clone();

    let pb = Arc::new(ProgressBar::new(total_target));
    pb.set_style(
        ProgressStyle::default_bar()
            .template("{spinner:.green} {msg:.bold} [{bar:20.cyan/blue}] {pos:.yellow}/{len:.yellow} ({elapsed_precise}) {percent:.bold}%")
            .unwrap()
            .progress_chars("█▓▒░"),
    );

    let colored = Arc::new(Mutex::new(String::new()));
    let colored_anim = colored.clone();
    let pb_anim = pb.clone();
    let pb_task = pb;

    let anim_handle = thread::spawn(move || {
        let Ok(font) = FIGlet::standard() else { return };
        let Some(art) = font.convert("Terminal Chat") else { return };
        let mut rng = rand::thread_rng();
        let mut i: u64 = rng.r#gen();
        let freq = 10;
        let note = String::from(crate::tr("start.starting_note"));
        let mut cfg = Config { speed: 4000.0, ..Default::default() };
        let mut display = note.clone();

        while running_anim.load(Ordering::SeqCst) {
            cfg.seed = i;
            pb_anim.suspend(|| {
                let _ = execute!(stdout(), MoveTo(0, 0));
                if let Ok(result) = colorize_string(&cfg, &art.as_str()) {
                    *colored_anim.lock().unwrap() = result.clone();
                    println!("{result}");
                }
            });

            pb_anim.set_position(progress_pb.load(Ordering::Relaxed));

            thread::sleep(Duration::from_secs_f64(1.0 / 60.0));
            i = i.wrapping_add(1);

            if i.is_multiple_of(freq) {
                let pos = ((i / freq) as usize) % note.len();
                let mut chars: Vec<char> = note.chars().collect();
                if let Some(c) = chars.get_mut(pos)
                    && c.is_ascii_alphabetic()
                {
                    *c = if c.is_ascii_uppercase() {
                        c.to_ascii_lowercase()
                    } else {
                        c.to_ascii_uppercase()
                    };
                }
                display = chars.into_iter().collect();
            }
            println!("{display}");
        }
    });

    let task_handle = thread::spawn(move || {
        for (name, target) in tasks {
            pb_task.set_message(name);

            // TODO: run task stub.
            for _ in 0..target {
                thread::sleep(Duration::from_millis(50));
                progress.fetch_add(1, Ordering::SeqCst);
                pb_task.inc(1);
            }
        }

        pb_task.finish_with_message(crate::tr("start.all_systems_ready"));
        running.store(false, Ordering::SeqCst);
    });

    task_handle.join().unwrap();
    anim_handle.join().unwrap();

    set_startup_state(false);
    colored.lock().unwrap().clone()
}

/// 输出指定 shell 的补全脚本（bash/zsh/fish/powershell/elvish）。
/// Default startup script: two order-independent default headers followed by
/// the explicit `std` namespace mount.
const DEFAULT_RC: &str =
    "# default mode = REPL\n# Initial plugin = cli-standard\nnamespace load std\n";

/// Resolve the front end with explicit CLI flags first, then the rc default
/// mode (lowest-priority user setting), then the built-in REPL fallback.
fn resolve_frontend(args: &[String], rc_mode: Option<&str>) -> &'static str {
    if args.iter().any(|a| a == "--gui") {
        "gui"
    } else if args.iter().any(|a| a == "--tui") {
        "tui"
    } else if args.iter().any(|a| a == "completion") {
        // Shell-completion generation is a non-interactive command; an rc
        // default mode must not launch a windowed front end for it.
        "repl"
    } else {
        match rc_mode {
            Some("gui") => "gui",
            Some("tui") => "tui",
            _ => "repl",
        }
    }
}

/// Initial plugin directive value, or the built-in `cli-standard` fallback.
fn initial_plugin_from_rc(defaults: &rc::RcDefaults) -> String {
    defaults.initial_plugin.clone().unwrap_or_else(|| "cli-standard".to_string())
}

/// Plugin manifest names use hyphens (`cli-standard`); dylib names use underscores.
fn plugin_dylib_name(plugin: &str) -> String {
    plugin.trim().replace('-', "_")
}

/// Read the lowest-priority startup defaults from `~/.tcclirc` then
/// `./.tcclirc`; for both directives the later valid occurrence wins.
fn merge_rc_defaults(into: &mut rc::RcDefaults, next: rc::RcDefaults) {
    if next.mode.is_some() {
        into.mode = next.mode;
    }
    if next.initial_plugin.is_some() {
        into.initial_plugin = next.initial_plugin;
    }
}

fn load_rc_defaults() -> rc::RcDefaults {
    ensure_default_rc();
    let mut defaults = rc::RcDefaults::default();
    for path in rc_paths() {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let (parsed, warnings) = rc::parse_directives_reporting(&text);
        for (lineno, warning) in warnings {
            eprintln!("{}:{}: {warning}", path.display(), lineno);
        }
        merge_rc_defaults(&mut defaults, parsed);
    }
    defaults
}

/// Whether a command's YAML `type` list includes `frontend`.
///
/// Mirrors the core `type` semantics: items are case-sensitive `repl`, `tui`,
/// `gui`, and `ui` (which matches both TUI and GUI). A missing/empty list or
/// one with no recognized item matches every front end.
fn command_type_allows(cmd: &serde_yaml::Value, frontend: &str) -> bool {
    let Some(ty) = cmd.as_mapping().and_then(|m| m.get("type")) else { return true };
    let Some(items) = ty.as_sequence() else { return true };
    if items.is_empty() {
        return true;
    }
    let mut mask = 0u8;
    for item in items {
        mask |= match item.as_str() {
            Some("repl") => 1,
            Some("tui") => 2,
            Some("gui") => 4,
            Some("ui") => 2 | 4,
            _ => 0,
        };
    }
    if mask == 0 {
        return true;
    }
    let bit = match frontend {
        "tui" => 2,
        "gui" => 4,
        _ => 1,
    };
    mask & bit != 0
}

fn retain_available_commands(commands: &mut Vec<serde_yaml::Value>, frontend: &str) {
    commands.retain_mut(|cmd| {
        if !command_type_allows(cmd, frontend) {
            return false;
        }
        if let Some(subs) = cmd
            .as_mapping_mut()
            .and_then(|m| m.get_mut("subcommands"))
            .and_then(|subs| subs.as_sequence_mut())
        {
            retain_available_commands(subs, frontend);
        }
        true
    });
}

/// Filter a plugin's `commands.yaml` for the host clap command tree so help
/// and completion in the REPL only expose commands available in `frontend`.
/// Falls back to the original text when the YAML has an unexpected shape.
fn filter_command_yaml_for_frontend(yaml: &str, frontend: &str) -> String {
    let Ok(mut doc) = serde_yaml::from_str::<serde_yaml::Value>(yaml) else {
        return yaml.to_string();
    };
    let Some(commands) = doc.get_mut("commands").and_then(|c| c.as_sequence_mut()) else {
        return yaml.to_string();
    };
    retain_available_commands(commands, frontend);
    serde_yaml::to_string(&doc).unwrap_or_else(|_| yaml.to_string())
}

fn rc_paths() -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        paths.push(std::path::PathBuf::from(home).join(".tcclirc"));
    }
    paths.push(std::path::PathBuf::from(".tcclirc"));
    paths
}

/// 首次启动时写入默认 `~/.tcclirc`，让 `std` 的挂载可见、可改。
fn ensure_default_rc() {
    let Some(user_rc) = rc_paths().first().cloned() else { return };
    if user_rc.exists() {
        return;
    }
    if let Some(parent) = user_rc.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let _ = std::fs::write(&user_rc, DEFAULT_RC);
}

/// 执行启动脚本。`namespace load|unload` 由 core 的挂载原语处理，其余整行交给
/// 命令路由；单行失败只报错并继续，不阻断启动。
/// Startup-script lines that should be executed: blank lines and `#` comments
/// are dropped, and each surviving line keeps its 1-based line number so a
/// failure can point back at the file. Lines are single commands; there is no
/// continuation syntax. A `--` style trailing comment is not supported either,
/// because `#` may be part of a command's own argument.
#[cfg(test)]
fn rc_commands(text: &str, mode: &str) -> Vec<(usize, String)> {
    rc::parse_commands(text, mode)
}

/// Set the core's front-end flags for rc execution (`gui` also enables the TUI
/// output buffering the GUI uses, matching `gui::imp::run`).
fn set_core_frontend_mode(frontend: &str) {
    let lib = get_cli_core();
    let set_tui: Option<host_api::SetTuiModeFn> =
        unsafe { lib.get(b"tc_cli_set_tui_mode\0") }.ok().map(|s| *s);
    let set_gui: Option<host_api::SetGuiModeFn> =
        unsafe { lib.get(b"tc_cli_set_gui_mode\0") }.ok().map(|s| *s);
    match frontend {
        "gui" => {
            if let Some(f) = set_tui {
                unsafe { f(true) };
            }
            if let Some(f) = set_gui {
                unsafe { f(true) };
            }
        }
        "tui" => {
            if let Some(f) = set_tui {
                unsafe { f(true) };
            }
        }
        _ => {}
    }
}

fn apply_rc_files(
    run_command: &Symbol<RunCommandFn>,
    mount_namespace: &Symbol<MountNamespaceFn>,
    mode: &str,
) {
    ensure_default_rc();
    set_startup_state(true);
    // `mode=tui` matches only the TUI, `mode=gui` only the GUI, and `mode=ui`
    // matches both windowed front ends.
    for path in rc_paths() {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let (commands, warnings) = rc::parse_commands_reporting(&text, mode);
        for (lineno, warning) in warnings {
            eprintln!("{}:{}: {warning}", path.display(), lineno);
        }
        for (lineno, line) in commands {
            let words: Vec<String> = split(&line).unwrap_or_else(|_| vec![line.clone()]);
            let res = match words.as_slice() {
                [ns, verb, target] if ns == "namespace" && verb == "load" => {
                    let r = mount_namespace(&target.clone().into());
                    if r.code != 0 {
                        Err(format!("namespace load {target}: {}", r.message))
                    } else {
                        Ok(())
                    }
                }
                _ => {
                    let argv: safer_ffi::vec::Vec<safer_ffi::String> =
                        words.iter().cloned().map(Into::into).collect::<Vec<_>>().into();
                    let r = run_command(&argv);
                    if r.code != 0 { Err(r.message.to_string()) } else { Ok(()) }
                }
            };
            if let Err(msg) = res {
                eprintln!("{}:{}: {} ({msg})", path.display(), lineno, line);
            }
        }
    }
    set_startup_state(false);
}

fn print_completions(cli: &Command, shell_name: &str) -> Result<(), String> {
    use clap_complete::Shell;
    let shell = match shell_name.to_ascii_lowercase().as_str() {
        "bash" => Shell::Bash,
        "zsh" => Shell::Zsh,
        "fish" => Shell::Fish,
        "powershell" | "ps" => Shell::PowerShell,
        "elvish" => Shell::Elvish,
        "" => return Err("usage: tc-cli completion <bash|zsh|fish|powershell|elvish>".into()),
        other => {
            return Err(format!(
                "unsupported shell `{other}` (use bash/zsh/fish/powershell/elvish)"
            ));
        }
    };
    let mut cmd = cli.clone();
    clap_complete::generate(shell, &mut cmd, "tc-cli", &mut io::stdout());
    Ok(())
}

