/// A member entry is a recipient completion candidate when it matches the prefix
/// and is not the current user's own nickname. The sender never lists itself as a
/// recipient.
fn member_completion_candidate(member: &str, prefix: &str, own_username: &str) -> bool {
    member.starts_with(prefix) && member != own_username
}

/// 判断命令是否需要先建立服务器连接（云端 RPC）。按首词判定，覆盖复合命令
/// （如 `workspace switch`、`load namespace`）；本地命令不在此列。
pub(crate) fn needs_connection(cmd: &str) -> bool {
    let first = cmd.split_whitespace().next().unwrap_or(cmd);
    matches!(
        first,
        "join_freq"
            | "create_freq"
            | "msg"
            | "reply"
            | "call"
            | "schedule_msg"
            | "cancel"
            | "mute"
            | "unmute"
            | "ignore"
            | "unignore"
            | "kick"
            | "ban"
            | "unban"
            | "op"
            | "deop"
            | "trop"
            | "user_info"
            | "freq_info"
            | "active_users"
            | "active_freqs"
            | "ls"
            | "cd"
            | "mkdir"
            | "rm"
            | "mv"
            | "cp"
            | "upload"
            | "download"
            | "checksum"
            | "file_info"
            | "tree"
            | "away"
            | "background"
            | "foreground"
            | "leave_freq"
            | "disband"
            | "sessions"
            | "ping"
            | "status"
            | "whoami"
            | "pwd"
            | "route"
            | "notifications"
    )
}

/// 判定是否为需要二次确认的危险操作（解散频点、踢人、封禁、删远端文件）。
fn is_dangerous(cmd: &str) -> bool {
    matches!(cmd, "disband" | "kick" | "ban" | "rm")
}

/// 需要二次确认的命令：破坏性操作，以及会采集并外发本地信息的 `feedback`
/// （#184：TUI 必须先确认，REPL 直接发送）。
pub(crate) fn needs_confirm(cmd: &str) -> bool {
    is_dangerous(cmd) || cmd == "feedback"
}

/// 按命令与目标参数生成确认弹窗文案。
pub(crate) fn confirm_message(cmd: &str, argv: &[String]) -> String {
    let target = argv.get(1).cloned().unwrap_or_default();
    match cmd {
        "disband" => crate::tr("confirm.disband").to_string(),
        "kick" => crate::tr("confirm.kick").replace("{target}", &target),
        "ban" => crate::tr("confirm.ban").replace("{target}", &target),
        "rm" => crate::tr("confirm.rm").replace("{target}", &target),
        "feedback" => crate::tr("confirm.feedback").to_string(),
        _ => crate::tr("confirm.run").replace("{argv}", &argv.join(" ")),
    }
}

/// 单个字符在等宽终端的显示列宽：ASCII 记 1，CJK 表意文字 / 假名 / 谚文 /
/// 全角形式记 2。不引入 unicode-width 依赖，覆盖本项目实际用到的字符区间。
fn char_display_width(c: char) -> usize {
    let cp = c as u32;
    let wide = matches!(cp,
        0x1100..=0x115F            // Hangul Jamo
        | 0x2E80..=0x2EFF         // CJK Radicals Supplement
        | 0x3000..=0x303F         // CJK symbols and punctuation
        | 0x3040..=0x30FF         // Hiragana / Katakana
        | 0x3400..=0x4DBF         // CJK Unified Extension A
        | 0x4E00..=0x9FFF         // CJK Unified Ideographs
        | 0xAC00..=0xD7A3         // Hangul Syllables
        | 0xF900..=0xFAFF         // CJK Compatibility Ideographs
        | 0xFE30..=0xFE4F         // CJK Compatibility Forms
        | 0xFF00..=0xFF60         // Fullwidth Forms
        | 0xFFE0..=0xFFE6         // Fullwidth signs
    );
    if wide { 2 } else { 1 }
}

/// 字符串在等宽终端的显示列宽（按字符宽度求和，不按字符个数）。
fn display_width(s: &str) -> usize {
    s.chars().map(char_display_width).sum()
}

/// 侧栏栏目标题行文本：左标题、右侧状态符号，空格补到侧栏内宽。
/// 侧栏宽 26，左右各 1 格内边距，内宽 24。宽度按终端列宽计算，避免 CJK
/// 全角字符被按 1 列计数后把尾部 `#`/`>` 挤出侧栏。
pub(crate) fn section_header_text(title: &str, glyph: &str) -> String {
    const SIDEBAR_INNER: usize = 24;
    let used = display_width(title) + display_width(glyph);
    let pad = SIDEBAR_INNER.saturating_sub(used).max(1);
    format!("{title}{:pad$}{glyph}", "")
}

/// 拆分路径前缀为 `(父目录, 基名)`；父目录保留尾斜杠，空表示当前目录。
fn split_path_prefix(prefix: &str) -> (&str, &str) {
    match prefix.rfind('/') {
        Some(i) => (&prefix[..=i], &prefix[i + 1..]),
        None => ("", prefix),
    }
}

/// 把 `host:port` 拆成 `(host, 可选 port)`；末段非纯数字时整串视为 host。
fn split_host_port(input: &str) -> (String, Option<String>) {
    let input = input.trim();
    match input.rfind(':') {
        Some(i) => {
            let host = &input[..i];
            let port = &input[i + 1..];
            if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) {
                return (host.to_string(), Some(port.to_string()));
            }
            (input.to_string(), None)
        }
        None => (input.to_string(), None),
    }
}

/// 列举本机目录条目，按基名前缀过滤；目录条目补 `/` 后缀。
fn local_candidates(parent: &str, base: &str) -> Vec<String> {
    let base_dir = if parent.is_empty() {
        std::env::current_dir().unwrap_or_default()
    } else {
        std::path::PathBuf::from(parent)
    };
    let Ok(rd) = std::fs::read_dir(&base_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(base) {
            continue;
        }
        let suffix = if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) { "/" } else { "" };
        out.push(format!("{parent}{name}{suffix}"));
    }
    // 非根目录时补上上级目录入口，便于向上导航；同样按基名前缀过滤。
    if base_dir.parent().is_some() && "..".starts_with(base) {
        out.push(format!("{parent}../"));
    }
    out.sort();
    out
}

/// 向成员列表追加一个去重后的非空名字。
fn push_unique(list: &mut Vec<String>, name: &str) {
    let n = name.trim().to_string();
    if !n.is_empty() && !list.iter().any(|x| x == &n) {
        list.push(n);
    }
}

/// 判断一行是否为命令汇总/提示文本，而非成员条目（避免把计数行回填进侧栏）。
fn looks_like_summary_line(t: &str) -> bool {
    let lower = t.to_lowercase();
    lower.contains("user(s)")
        || lower.contains("in freq")
        || lower.contains("not found")
        || lower.contains("not in any freq")
        || lower.starts_with("freq:")
        || lower.starts_with("members:")
        || lower.starts_with("password:")
        || t.split_whitespace()
            .next()
            .map(|first| first.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or(false)
}

/// 终端模式恢复：退出时写回 alt screen / 鼠标 / 粘贴模式。
struct RestoreModes;

impl Drop for RestoreModes {
    fn drop(&mut self) {
        sys::write_stdout("\x1b[0 q\x1b[?25h\x1b]0;\x07\x1b[?1000;1002;1006;2004l\x1b[?1049l");
    }
}
