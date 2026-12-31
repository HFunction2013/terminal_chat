//! 统一命令表与参数规格注册表。
//!
//! 首词命令、子命令与参数补全类别统一由 core 维护：宿主内置命令在表初始化时登记，
//! 插件 load 时从其 `command_yaml` 解析顶层命令 / 子命令 / 参数类型写入。宿主 TUI 与
//! REPL 只从本表查询命令名、子命令与参数规格，不再在宿主侧硬编码命令清单。
//!
//! 参数类型分两类：
//! - 内置类型（成员 / 远端路径 / 本地路径 / 选项 key / 插件 / 命名空间等）：宿主按既有
//!   快照与注册表补全；
//! - 插件自定义概念（本表不认识的类型名）：参数规格记录自定义类型名，宿主回退到归属
//!   插件的可选 `tc_complete_arg` 回调取候选。

use ::safer_ffi::prelude::*;
use cli_core_types::Result;
use cli_core_types::ui::ui_field_kind;
use hook_macro::register_hook;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

/// 单个参数规格（内部模型）。
struct ArgSpec {
    /// Argument name from commands.yaml.
    name: String,
    /// Built-in completion category (see [`ui_field_kind`]).
    kind: i32,
    /// Plugin-defined category name, or empty when built in.
    custom: String,
    /// Whether this arg is an option rather than a positional argument.
    option: bool,
    /// Whether this arg consumes a value (false for set_true flags).
    takes_value: bool,
    /// Required marker from YAML.
    required: bool,
    /// Canonical option flag (`--long` / `-short`), empty for positionals.
    flag: String,
    /// Human-facing label used by auto-generated forms.
    label: String,
    /// Split whitespace-separated values into multiple argv tokens (num_args ranges).
    split: bool,
}

/// 一条命令 / 子命令条目（内部模型）。
struct CommandEntry {
    name: String,
    /// Full command path (e.g. `ui component remove`), used by auto forms.
    path: String,
    /// 父命令名；顶层命令为 `None`。
    parent: Option<String>,
    args: Vec<ArgSpec>,
    /// Command description from YAML, used as auto-form title.
    about: String,
    /// 归属插件名；内置命令为空串。
    owner: String,
    /// 该命令的别名（yaml `aliases`）；别名不单独建条目，只在路由时归一到本名。
    aliases: Vec<String>,
    /// 前端可用位掩码（`repl`/`tui`/`gui`/`ui` 的并集，父子取交集）。
    frontends: u8,
    /// 不出现在补全候选中（沿父命令继承）。
    hidden: bool,
}

impl CommandEntry {
    /// Whether this command is available in the active front end.
    fn available_now(&self) -> bool {
        self.frontends & crate::frontend::Frontend::current().bit() != 0
    }
}

/// 宿主内置命令：本地分发，不归属任何插件，卸载插件时保留。
const BUILTIN_COMMANDS: &[&str] = &[
    "exit",
    "quit",
    "q",
    "clear",
    "version",
    "build_info",
    "about",
    "copyright",
    "license",
    "coffee",
    "saying",
    "help",
    "banner",
    "train",
];

static TABLE: LazyLock<Mutex<Vec<CommandEntry>>> = LazyLock::new(|| {
    let mut entries: Vec<CommandEntry> = BUILTIN_COMMANDS
        .iter()
        .map(|name| CommandEntry {
            name: (*name).to_string(),
            path: (*name).to_string(),
            parent: None,
            args: Vec::new(),
            about: String::new(),
            owner: String::new(),
            aliases: Vec::new(),
            frontends: crate::frontend::FRONT_ALL,
            hidden: false,
        })
        .collect();
    // 插件条目在 load 时追加。
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Mutex::new(entries)
});

/// 插件注册的补全类别：类别名（大写）→ 候选值 + 归属插件。
struct Category {
    owner: String,
    values: Vec<String>,
}

static CATEGORIES: LazyLock<Mutex<HashMap<String, Category>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 顶层命令名被多个插件同时占用的集合（冲突策略 4：都保留、短名报歧义）。
static AMBIGUOUS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// 登记一个插件补全类别：`values` 为逗号分隔候选；yaml 参数 `type: <name>` 即可引用。
#[register_hook]
fn register_completion_category(name: &safer_ffi::String, values: &safer_ffi::String) -> Result {
    let owner = crate::plugins::current_owner().unwrap_or_default();
    let key = name.trim().to_uppercase();
    if key.is_empty() {
        return Result::error("empty category name");
    }
    let list: Vec<String> =
        values.split(',').map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect();
    CATEGORIES.lock().unwrap().insert(key, Category { owner, values: list });
    Result::success()
}

/// 移除归属为 `owner` 的全部补全类别（卸载插件时调用）。
pub(crate) fn unregister_categories_by_owner(owner: &str) {
    CATEGORIES.lock().unwrap().retain(|_, c| c.owner != owner);
}

/// 按前缀取某类别的候选；未注册返回 `None`（交由插件回调兜底）。
fn category_candidates(name: &str, prefix: &str) -> Option<Vec<String>> {
    let map = CATEGORIES.lock().unwrap();
    map.get(&name.trim().to_uppercase())
        .map(|c| c.values.iter().filter(|v| v.starts_with(prefix)).cloned().collect::<Vec<_>>())
}

/// 命令名在当前表内是否由多个插件同时提供（冲突策略 4 的短名歧义）。
pub(crate) fn ambiguous_top_level(name: &str) -> bool {
    AMBIGUOUS.lock().unwrap().contains(name)
}

/// 冲突策略：全局选项 `COMMAND_CONFLICT_POLICY`，缺省 3（整个插件加载失败）。
/// 1=先注册者胜，2=后注册者覆盖，3=插件加载失败，4=都保留、短名报歧义、前缀可路由。
pub(crate) fn conflict_policy() -> u8 {
    match crate::global_settings::raw_option("COMMAND_CONFLICT_POLICY").as_deref() {
        Some("1") => 1,
        Some("2") => 2,
        Some("4") => 4,
        _ => 3,
    }
}

/// 把 yaml 声明的类型名映射为 (内置类别序号, 自定义类型名)；未识别类型落入自定义。
fn map_type(raw: &str) -> (i32, String) {
    match raw.trim().to_uppercase().as_str() {
        "PLAIN" | "TEXT" | "STRING" => (ui_field_kind::PLAIN, String::new()),
        "MEMBER" => (ui_field_kind::MEMBER, String::new()),
        "REMOTE_PATH" | "REMOTE" => (ui_field_kind::REMOTE_PATH, String::new()),
        "LOCAL_PATH" | "LOCAL" => (ui_field_kind::LOCAL_PATH, String::new()),
        "OPTION_KEY" | "OPTION" => (ui_field_kind::OPTION_KEY, String::new()),
        "SUBCOMMAND" => (ui_field_kind::SUBCOMMAND, String::new()),
        "PLUGIN" => (ui_field_kind::PLUGIN, String::new()),
        "NAMESPACE" => (ui_field_kind::NAMESPACE, String::new()),
        "NO_COMPLETION" | "NONE" => (ui_field_kind::NO_COMPLETION, String::new()),
        "COMMAND" | "COMMAND_NAME" => (ui_field_kind::COMMAND, String::new()),
        "VIEW_ACTIVE" | "VIEW_REMOVED" => (ui_field_kind::PLAIN, raw.trim().to_uppercase()),
        _ => (ui_field_kind::PLAIN, raw.trim().to_string()),
    }
}

/// Map a YAML arg type to the host form-field category. View types are
/// custom-completion categories in the command table but have dedicated
/// built-in form kinds on the host.
fn form_kind_for(kind: i32, custom: &str) -> i32 {
    match custom.trim().to_ascii_uppercase().as_str() {
        "VIEW_ACTIVE" => ui_field_kind::VIEW_ACTIVE,
        "VIEW_REMOVED" => ui_field_kind::VIEW_REMOVED,
        _ => kind,
    }
}

/// Keep auto-generated titles/labels safe for the `|`-delimited FFI rows.
fn clean_form_label(raw: &str) -> String {
    raw.lines().next().unwrap_or("").replace('|', "/").trim().to_string()
}

#[derive(serde::Deserialize)]
struct YamlDoc {
    commands: Vec<YamlCmd>,
}

#[derive(serde::Deserialize)]
struct YamlCmd {
    name: String,
    #[serde(default)]
    about: Option<String>,
    #[serde(default, rename = "type")]
    frontends: Option<Vec<String>>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    args: Vec<YamlArg>,
    #[serde(default)]
    subcommands: Vec<YamlCmd>,
}

#[derive(serde::Deserialize)]
struct YamlArg {
    name: String,
    #[serde(default)]
    r#type: Option<String>,
    #[serde(default)]
    short: Option<String>,
    #[serde(default)]
    long: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    value_name: Option<String>,
    #[serde(default)]
    help: Option<String>,
    #[serde(default)]
    num_args: Option<String>,
}

impl YamlCmd {
    /// 递归展开为命令条目，`parent` 为父命令名（顶层传 `None`）。
    ///
    /// `type` 列表决定可用的前端；子命令的列表与父命令取交集，缺省则继承父命令。
    /// `hidden` 命令仍写入表（用于路由与前端门控），只是不出现在补全候选中。
    fn into_entries(
        self,
        parent: Option<String>,
        parent_path: &str,
        parent_frontends: u8,
        parent_hidden: bool,
        owner: &str,
        out: &mut Vec<CommandEntry>,
    ) {
        let frontends =
            parent_frontends & crate::frontend::mask_for_types(self.frontends.as_deref());
        let hidden = parent_hidden || self.hidden;
        let name = self.name.clone();
        let path =
            if parent_path.is_empty() { name.clone() } else { format!("{parent_path} {name}") };
        let args = self
            .args
            .into_iter()
            .map(|a| {
                let (kind, custom) = a
                    .r#type
                    .as_deref()
                    .map(map_type)
                    .unwrap_or((ui_field_kind::PLAIN, String::new()));
                let action = a.action.clone().unwrap_or_default();
                let is_flag = action == "set_true";
                let long = a.long.clone().unwrap_or_default();
                let short = a.short.clone().unwrap_or_default();
                let option = !long.is_empty() || !short.is_empty() || !action.is_empty();
                let flag = if is_flag {
                    String::new()
                } else if !long.is_empty() {
                    format!("--{long}")
                } else if !short.is_empty() {
                    format!("-{short}")
                } else {
                    String::new()
                };
                let label = a
                    .value_name
                    .clone()
                    .filter(|v| !v.trim().is_empty())
                    .or_else(|| a.help.clone().filter(|v| !v.trim().is_empty()))
                    .unwrap_or_else(|| a.name.clone());
                let split = a.num_args.as_deref().map(|v| v.contains("..")).unwrap_or(false);
                ArgSpec {
                    label: clean_form_label(&label),
                    name: a.name,
                    kind,
                    custom,
                    option,
                    takes_value: !is_flag,
                    required: a.required,
                    flag,
                    split,
                }
            })
            .collect();
        for sub in self.subcommands {
            sub.into_entries(Some(name.clone()), &path, frontends, hidden, owner, out);
        }
        out.push(CommandEntry {
            name,
            path,
            parent,
            args,
            about: self.about.unwrap_or_default(),
            owner: owner.to_string(),
            aliases: self.aliases,
            frontends,
            hidden,
        });
    }
}

/// 解析插件 `command_yaml` 并写入命令表（归属 `owner`）。
///
/// 解析失败容错为空，不阻断加载。命令名（命令 + 父命令）与其它插件冲突时按
/// [`conflict_policy`] 处理；策略 3 返回 `Err`，调用方据此让整个插件挂载失败。
pub(crate) fn register_yaml(yaml: &str, owner: &str) -> std::result::Result<(), String> {
    let doc: YamlDoc = match serde_yaml::from_str(yaml) {
        Ok(doc) => doc,
        Err(_) => return Ok(()),
    };
    let mut entries: Vec<CommandEntry> = Vec::new();
    for cmd in doc.commands {
        cmd.into_entries(None, "", crate::frontend::FRONT_ALL, false, owner, &mut entries);
    }
    let mut table = TABLE.lock().unwrap();

    let conflicts: Vec<(String, Option<String>, String)> = entries
        .iter()
        .filter_map(|entry| {
            table
                .iter()
                .find(|e| {
                    e.name == entry.name && e.parent == entry.parent && e.owner != entry.owner
                })
                .map(|e| (entry.name.clone(), entry.parent.clone(), e.owner.clone()))
        })
        .collect();

    if !conflicts.is_empty() {
        let listing = conflicts
            .iter()
            .map(|(name, parent, old)| match parent {
                Some(p) => format!("{p} {name} (held by `{old}`)"),
                None => format!("{name} (held by `{old}`)"),
            })
            .collect::<Vec<_>>()
            .join(", ");
        match conflict_policy() {
            1 => {
                // 先注册者胜：丢弃冲突条目，其余照常写入。
                entries.retain(|entry| {
                    !conflicts
                        .iter()
                        .any(|(name, parent, _)| &entry.name == name && &entry.parent == parent)
                });
                eprintln!("[core] `{owner}` keeps the first registration for: {listing}");
            }
            2 => {
                // 后注册者覆盖：先移除旧归属的同名条目。
                table.retain(|e| {
                    !conflicts.iter().any(|(name, parent, old)| {
                        &e.name == name && &e.parent == parent && &e.owner == old
                    })
                });
                eprintln!("[core] `{owner}` overrides the existing registration for: {listing}");
            }
            4 => {
                // 都保留：短名在路由时报歧义，`<namespace> <cmd>` 前缀仍可命中。
                let mut ambiguous = AMBIGUOUS.lock().unwrap();
                for (name, parent, _) in &conflicts {
                    if parent.is_none() {
                        ambiguous.insert(name.clone());
                    }
                }
            }
            _ => {
                return Err(format!(
                    "command name conflict in plugin `{owner}`: {listing}; \
                     set COMMAND_CONFLICT_POLICY to 1, 2 or 4 to allow it"
                ));
            }
        }
    }

    let mut auto_forms = Vec::new();
    for entry in entries {
        let exists = table
            .iter()
            .any(|e| e.name == entry.name && e.parent == entry.parent && e.owner == entry.owner);
        if !exists {
            let fields: Vec<crate::registered_ui::AutoFormField> = entry
                .args
                .iter()
                .filter(|a| a.takes_value)
                .map(|a| crate::registered_ui::AutoFormField {
                    label: a.label.clone(),
                    required: a.required,
                    secret: a.name.to_ascii_lowercase().contains("password"),
                    kind: form_kind_for(a.kind, &a.custom),
                    flag: a.flag.clone(),
                    split: a.split,
                })
                .collect();
            if !fields.is_empty() {
                auto_forms.push((
                    entry.path.clone(),
                    clean_form_label(&if entry.about.trim().is_empty() {
                        entry.path.clone()
                    } else {
                        entry.about.clone()
                    }),
                    entry.path.clone(),
                    fields,
                ));
            }
            table.push(entry);
        }
    }
    drop(table);
    for (cmd, title, prefill, fields) in auto_forms {
        crate::registered_ui::register_auto_form(
            owner,
            &cmd,
            &title,
            &format!("{prefill} "),
            fields,
        );
    }
    Ok(())
}

/// 把别名归一为命令本名；未知名字原样返回。
///
/// yaml 的 `aliases` 只影响路由，不进入补全候选表，也不允许遮蔽真实命令：
/// 真实命令名优先，别名只在其本名未被占用时解析。
pub(crate) fn canonical_name(name: &str) -> String {
    let table = TABLE.lock().unwrap();
    if table.iter().any(|e| e.name == name) {
        return name.to_string();
    }
    // Top-level routing resolves the first word, so nested subcommand aliases
    // (for example `plugin unload`'s `del`) must not shadow a top-level alias
    // such as `rm`'s `del`.
    table
        .iter()
        .filter(|e| e.parent.is_none())
        .find(|e| e.aliases.iter().any(|a| a == name))
        .map(|e| e.name.clone())
        .unwrap_or_else(|| name.to_string())
}

/// 移除归属为 `owner` 的全部命令条目（卸载插件时调用）；内置条目保留。
/// 重新计算短名歧义集合，避免卸载后仍报歧义。
pub(crate) fn unregister_by_owner(owner: &str) {
    let mut table = TABLE.lock().unwrap();
    table.retain(|e| e.owner != owner);
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for entry in table.iter().filter(|e| e.parent.is_none()) {
        *counts.entry(entry.name.as_str()).or_default() += 1;
    }
    let mut ambiguous = AMBIGUOUS.lock().unwrap();
    ambiguous.clear();
    for (name, count) in counts {
        if count > 1 {
            ambiguous.insert(name.to_string());
        }
    }
}

/// 清空插件命令条目（内置命令保留）。
pub(crate) fn clear_all() {
    TABLE.lock().unwrap().retain(|e| e.owner.is_empty());
}

/// 在表内按命令路径（空格分隔，如 `plugin unload`）定位条目。
///
/// 宿主传入的 committed 路径可能已包含填好的参数词；逐层匹配时，遇到找不到对应
/// 子命令的词即视为参数起点并停止。返回条目与其命令层级词数（顶层命令为 1）。
fn locate<'a>(table: &'a [CommandEntry], path: &str) -> Option<(&'a CommandEntry, usize)> {
    let parts: Vec<&str> = path.split_whitespace().collect();
    if parts.is_empty() {
        return None;
    }
    let mut parent: Option<&str> = None;
    let mut current: Option<&CommandEntry> = None;
    let mut depth = 0usize;
    for &part in &parts {
        match table.iter().find(|e| e.name == part && e.parent.as_deref() == parent) {
            Some(entry) => {
                current = Some(entry);
                parent = Some(part);
                depth += 1;
            }
            None => break,
        }
    }
    current.map(|entry| (entry, depth))
}

/// Whether the command path `words` (namespace prefix already stripped) is
/// available in the active front end. Unknown paths stay allowed: built-ins
/// and plugins without YAML metadata are not front-end gated.
pub(crate) fn path_available(words: &[String]) -> bool {
    let path = words.join(" ");
    let table = TABLE.lock().unwrap();
    match locate(&table, &path) {
        Some((entry, _)) => entry.available_now(),
        None => true,
    }
}

/// 列出全部首词命令名（顶层命令，排序去重）。
#[register_hook]
fn list_commands(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let table = TABLE.lock().unwrap();
    // 裸命令顶层候选只保留内置命令、当前前端可用且已挂载（活跃）的归属；摘除
    // namespace 的插件其裸命令不再全局解析，但其命名空间前缀仍由
    // `all_command_namespaces` 列出。
    let mut names: Vec<String> = table
        .iter()
        .filter(|e| {
            e.parent.is_none()
                && !e.hidden
                && e.available_now()
                && crate::plugins::owner_is_active(&e.owner)
        })
        .map(|e| e.name.clone())
        .collect();
    // 已加载插件的命令命名空间（command_name）同样可作为首词路由执行，并入顶层候选。
    names.extend(crate::plugins::all_command_namespaces());
    names.sort();
    names.dedup();
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        names.into_iter().map(|n| n.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 列出指定父命令的直接子命令名（排序去重）。
///
/// 若父词是一个已挂载的命名空间别名（`command_name`，如 `std`），命令表里没有以它
/// 为 `parent` 的行；此时回退返回归属该插件的顶层命令，使 `std <空格>` 后能补全插件命令。
#[register_hook]
fn list_subcommands(
    parent: &safer_ffi::String,
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> Result {
    let table = TABLE.lock().unwrap();
    let parent_s = parent.to_string();
    let mut names: Vec<String> = Vec::new();
    // Resolve the full command path first so nested subcommands such as
    // `ui component` list the children registered under `component`.
    if let Some((entry, _)) = locate(&table, &parent_s) {
        names = table
            .iter()
            .filter(|e| {
                e.parent.as_deref() == Some(entry.name.as_str())
                    && e.owner == entry.owner
                    && !e.hidden
                    && e.available_now()
            })
            .map(|e| e.name.clone())
            .collect();
    }
    if names.is_empty() {
        // A namespace prefix may lead a nested path (`std ui component`).
        if let Some((ns, rest)) = parent_s.split_once(' ') {
            if crate::plugins::plugin_by_command_name(ns).is_some() {
                if let Some((entry, _)) = locate(&table, rest) {
                    if entry.owner
                        == crate::plugins::plugin_by_command_name(ns).unwrap().name.to_string()
                    {
                        names = table
                            .iter()
                            .filter(|e| {
                                e.parent.as_deref() == Some(entry.name.as_str())
                                    && e.owner == entry.owner
                                    && !e.hidden
                                    && e.available_now()
                            })
                            .map(|e| e.name.clone())
                            .collect();
                    }
                }
            }
        }
    }
    if names.is_empty() {
        if let Some(meta) = crate::plugins::plugin_by_command_name(&parent_s) {
            names = table
                .iter()
                .filter(|e| {
                    e.owner == meta.name.to_string()
                        && e.parent.is_none()
                        && !e.hidden
                        && e.available_now()
                })
                .map(|e| e.name.clone())
                .collect();
        }
    }
    names.sort();
    names.dedup();
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        names.into_iter().map(|n| n.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 查询命令路径在某参数位置的规格：出参一行 `kind|custom`；未命中返回空缓冲。
/// `arg_index` 为命令后第几个参数（1 起）。
#[register_hook]
fn arg_spec(
    command_path: &safer_ffi::String,
    arg_index: &i32,
    out: Out<'_, safer_ffi::String>,
) -> Result {
    let table = TABLE.lock().unwrap();
    let row = match locate(&table, &command_path.to_string())
        .filter(|(entry, _)| entry.available_now())
    {
        Some((entry, depth)) => {
            // 传入序号对应整条 committed 路径；前 depth 个词是命令层级，剩余为已填参数。
            // 选项（flag / 带值 option）不占位置参数序号，只在位置参数中按序号取规格。
            let param_index = (*arg_index - depth as i32).max(0) as usize;
            entry
                .args
                .iter()
                .filter(|a| !a.option)
                .nth(param_index)
                .map(|a| format!("{}|{}", a.kind, a.custom))
                .unwrap_or_default()
        }
        None => String::new(),
    };
    out.write(row.into());
    Result::success()
}

/// 参数补全转发：按首词路由到归属插件，调用其可选 `tc_complete_arg` 回调。
/// 插件未导出符号或未命中归属时回写空候选，不阻断宿主内置类型补全。
#[register_hook]
fn complete_arg(
    argv: &safer_ffi::Vec<safer_ffi::String>,
    arg_index: &i32,
    prefix: &safer_ffi::String,
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> Result {
    let first = argv.first().map(|s| s.to_string()).unwrap_or_default();
    // 插件注册的补全类别优先在 core 内解析：候选是静态列表，无需回调插件。
    let mut words: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
    words.pop();
    let path = words.join(" ");
    if !path.is_empty() {
        let custom = {
            let table = TABLE.lock().unwrap();
            locate(&table, &path).and_then(|(entry, depth)| {
                if !entry.available_now() {
                    return None;
                }
                let param_index = (*arg_index - depth as i32).max(0) as usize;
                entry.args.iter().filter(|a| !a.option).nth(param_index).map(|a| a.custom.clone())
            })
        };
        if let Some(custom) = custom.as_deref().filter(|c| !c.is_empty()) {
            let cands = if custom.eq_ignore_ascii_case("VIEW_ACTIVE") {
                crate::registered_ui::view_completion_candidates("active", &prefix.to_string())
            } else if custom.eq_ignore_ascii_case("VIEW_REMOVED") {
                crate::registered_ui::view_completion_candidates("removed", &prefix.to_string())
            } else {
                category_candidates(custom, &prefix.to_string())
            };
            if let Some(cands) = cands {
                let items: Vec<safer_ffi::String> = cands.into_iter().map(Into::into).collect();
                out.write(items.into());
                return Result::success();
            }
        }
    }

    let meta = crate::plugins::command_name_registered(&first)
        .then(|| crate::plugins::plugin_by_command_name(&first))
        .flatten()
        .or_else(|| crate::plugins::global_plugin_by_command(&first));

    let Some(meta) = meta else {
        out.write(Vec::new().into());
        return Result::success();
    };

    let Some(lib) = crate::plugins::get_plugin_library(&meta.name.to_string()) else {
        out.write(Vec::new().into());
        return Result::success();
    };

    let complete: cli_core_types::plugin_fn_types::CompleteArgFn = match unsafe {
        lib.get::<cli_core_types::plugin_fn_types::CompleteArgFn>(b"tc_complete_arg")
    } {
        Ok(f) => *f,
        Err(_) => {
            out.write(Vec::new().into());
            return Result::success();
        }
    };

    complete(argv, *arg_index, prefix, out);
    Result::success()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;

    fn list_rows<F>(fill: F) -> Vec<String>
    where
        F: FnOnce(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>),
    {
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        fill(Out::from(&mut buf));
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn builtin_commands_listed_without_owner() {
        let rows = list_rows(|out| unsafe {
            let _ = list_commands(out);
        });
        assert!(rows.iter().any(|c| c == "exit"));
        assert!(rows.iter().any(|c| c == "help"));
    }

    #[test]
    fn list_commands_include_plugin_namespace() {
        let mut meta = cli_core_types::PluginMetadata::default();
        meta.name = "ns-plug".into();
        meta.command_name = "nst".into();
        meta.command_yaml = "commands:\n  - name: hello\n".into();
        unsafe {
            let _ = crate::plugins::register_plugin(&meta);
        }
        let rows = list_rows(|out| unsafe {
            let _ = list_commands(out);
        });
        // 顶层命令名与可作为首词路由的命名空间都应进入候选。
        assert!(rows.iter().any(|c| c == "hello"));
        assert!(rows.iter().any(|c| c == "nst"));
        unsafe {
            let _ = crate::plugins::unregister_plugin(&"ns-plug".into());
        }
        let after = list_rows(|out| unsafe {
            let _ = list_commands(out);
        });
        assert!(!after.iter().any(|c| c == "nst"));
        assert!(!after.iter().any(|c| c == "hello"));
    }

    #[test]
    fn list_subcommands_expands_namespace_alias_to_top_level() {
        let mut meta = cli_core_types::PluginMetadata::default();
        meta.name = "ns-plug-sub".into();
        meta.command_name = "nst".into();
        meta.command_yaml = "commands:\n  - name: hello\n  - name: world\n".into();
        unsafe {
            let _ = crate::plugins::register_plugin(&meta);
        }
        let subs = list_rows(|out| unsafe {
            let _ = list_subcommands(&"nst".into(), out);
        });
        // 命名空间别名后应补出该插件的顶层命令。
        assert!(subs.iter().any(|c| c == "hello"));
        assert!(subs.iter().any(|c| c == "world"));
        unsafe {
            let _ = crate::plugins::unregister_plugin(&"ns-plug-sub".into());
        }
    }

    #[test]
    fn detach_keeps_namespace_prefix_routing_and_completion() {
        let mut meta = cli_core_types::PluginMetadata::default();
        meta.name = "detach-plug".into();
        meta.command_name = "dpns".into();
        meta.command_yaml = "commands:\n  - name: dfoo\n  - name: dbar\n".into();
        unsafe {
            let _ = crate::plugins::register_plugin(&meta);
        }

        // 摘除 namespace：保留前缀路由与命令表行，仅摘裸命令全局别名与活跃标记。
        unsafe {
            let _ = crate::plugins::detach_namespace(&"dpns".into());
        }

        // 前缀别名仍可路由；裸命令全局别名已移除。
        assert!(crate::plugins::command_name_registered("dpns"));
        assert!(crate::plugins::global_plugin_by_command("dfoo").is_none());

        // 顶层补全列出命名空间前缀，但不列出裸命令名。
        let top = list_rows(|out| unsafe {
            let _ = list_commands(out);
        });
        assert!(top.iter().any(|c| c == "dpns"));
        assert!(!top.iter().any(|c| c == "dfoo"));

        // 前缀后的子命令补全仍归属该插件。
        let subs = list_rows(|out| unsafe {
            let _ = list_subcommands(&"dpns".into(), out);
        });
        assert!(subs.iter().any(|c| c == "dfoo"));
        assert!(subs.iter().any(|c| c == "dbar"));

        unsafe {
            let _ = crate::plugins::unregister_plugin(&"detach-plug".into());
        }
    }

    #[test]
    fn nested_subcommand_paths_list_their_direct_children() {
        let yaml = r#"
commands:
  - name: ui
    subcommands:
      - name: view
        subcommands:
          - name: switch
      - name: component
        subcommands:
          - name: add
          - name: remove
"#;
        let mut meta = cli_core_types::PluginMetadata::default();
        meta.name = "nested-completion-plug".into();
        meta.command_name = "ncns".into();
        meta.command_yaml = yaml.into();
        unsafe {
            let _ = crate::plugins::register_plugin(&meta);
        }

        let ui_subs = list_rows(|out| unsafe {
            let _ = list_subcommands(&"ui".into(), out);
        });
        assert_eq!(ui_subs, vec!["component".to_string(), "view".to_string()]);

        let component_subs = list_rows(|out| unsafe {
            let _ = list_subcommands(&"ui component".into(), out);
        });
        assert_eq!(component_subs, vec!["add".to_string(), "remove".to_string()]);

        let view_subs = list_rows(|out| unsafe {
            let _ = list_subcommands(&"ui view".into(), out);
        });
        assert_eq!(view_subs, vec!["switch".to_string()]);

        unsafe {
            let _ = crate::plugins::unregister_plugin(&"nested-completion-plug".into());
        }
    }

    #[test]
    fn yaml_registers_commands_subcommands_and_types() {
        let yaml = r#"
commands:
  - name: set
    args:
      - name: key
        type: OPTION_KEY
  - name: proxy
    subcommands:
      - name: on
      - name: off
  - name: join
    args:
      - name: user
        type: USER
"#;
        let mut meta = cli_core_types::PluginMetadata::default();
        meta.name = "test-plug".into();
        meta.command_name = "tpns".into();
        meta.command_yaml = yaml.into();
        unsafe {
            let _ = crate::plugins::register_plugin(&meta);
        }

        let cmds = list_rows(|out| unsafe {
            let _ = list_commands(out);
        });
        assert!(cmds.iter().any(|c| c == "set"));
        assert!(cmds.iter().any(|c| c == "proxy"));

        let subs = list_rows(|out| unsafe {
            let _ = list_subcommands(&"proxy".into(), out);
        });
        assert_eq!(subs, vec!["off".to_string(), "on".to_string()]);

        // 内置类型：custom 为空。
        let mut spec: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        unsafe {
            let _ = arg_spec(&"set".into(), &1, Out::from(&mut spec));
        }
        assert_eq!(&*ManuallyDrop::into_inner(spec), "4|");

        // 自定义类型 USER：kind 落 PLAIN，custom 保留类型名。
        let mut spec2: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        unsafe {
            let _ = arg_spec(&"join".into(), &1, Out::from(&mut spec2));
        }
        assert_eq!(&*ManuallyDrop::into_inner(spec2), "0|USER");

        unsafe {
            let _ = crate::plugins::unregister_plugin(&"test-plug".into());
        }
        let after = list_rows(|out| unsafe {
            let _ = list_commands(out);
        });
        assert!(!after.iter().any(|c| c == "set"));
        assert!(!after.iter().any(|c| c == "proxy"));
    }

    #[test]
    fn command_arg_kind_is_builtin() {
        register_yaml(
            "commands:\n  - name: aliasx\n    args:\n      - name: cmd\n        type: COMMAND\n",
            "cmd-kind",
        )
        .unwrap();
        let mut spec: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        unsafe {
            let _ = arg_spec(&"aliasx".into(), &1, Out::from(&mut spec));
        }
        assert_eq!(&*ManuallyDrop::into_inner(spec), "10|");
        unregister_by_owner("cmd-kind");
    }

    #[test]
    fn registered_category_feeds_completion_without_plugin_callback() {
        let reg = unsafe {
            register_completion_category(&"FRUIT".into(), &"apple,apricot,banana".into())
        };
        assert_eq!(reg.code, 0);
        register_yaml(
            "commands:\n  - name: grab\n    args:\n      - name: what\n        type: FRUIT\n",
            "cat-owner",
        )
        .unwrap();
        let argv: Vec<safer_ffi::String> = vec!["grab".to_string().into(), "ap".to_string().into()];
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        unsafe {
            let _ = complete_arg(
                &safer_ffi::vec::Vec::from(argv),
                &1,
                &"ap".into(),
                Out::from(&mut buf),
            );
        }
        let got: Vec<String> =
            ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect();
        assert_eq!(got, vec!["apple".to_string(), "apricot".to_string()]);
        unregister_categories_by_owner("");
        unregister_by_owner("cat-owner");
    }

    #[test]
    fn command_conflicts_follow_the_selected_policy() {
        register_yaml("commands:\n  - name: dup\n", "first-owner").unwrap();

        // 默认策略 3：整个插件失败，且其其它命令也不写入。
        let err =
            register_yaml("commands:\n  - name: dup\n  - name: only-second\n", "second-owner")
                .unwrap_err();
        assert!(err.contains("conflict"), "{err}");
        // 失败时整份 yaml 都不写入（不留半套命令）。
        assert!(!TABLE.lock().unwrap().iter().any(|e| e.name == "only-second"));

        // 策略 1：先注册者胜，非冲突条目照常写入。
        crate::global_settings::set_raw_option("COMMAND_CONFLICT_POLICY", "1");
        register_yaml("commands:\n  - name: dup\n  - name: only-second\n", "second-owner").unwrap();
        assert!(TABLE.lock().unwrap().iter().any(|e| e.name == "only-second"));

        // 策略 2：后注册者覆盖归属。
        crate::global_settings::set_raw_option("COMMAND_CONFLICT_POLICY", "2");
        register_yaml("commands:\n  - name: dup\n", "third-owner").unwrap();
        assert!(TABLE.lock().unwrap().iter().any(|e| e.name == "dup" && e.owner == "third-owner"));

        // 策略 4：都保留，短名标记歧义。
        crate::global_settings::set_raw_option("COMMAND_CONFLICT_POLICY", "4");
        register_yaml("commands:\n  - name: dup\n", "fourth-owner").unwrap();
        assert!(ambiguous_top_level("dup"));

        crate::global_settings::remove_raw_option("COMMAND_CONFLICT_POLICY");
        unregister_by_owner("fourth-owner");
        unregister_by_owner("third-owner");
        unregister_by_owner("second-owner");
        unregister_by_owner("first-owner");
        assert!(!ambiguous_top_level("dup"));
    }

    #[test]
    fn arg_spec_tolerates_trailing_filled_args() {
        let _ = register_yaml(
            r#"
commands:
  - name: mv
    args:
      - name: src
        type: REMOTE_PATH
      - name: dst
        type: REMOTE_PATH
"#,
            "t",
        );
        // committed 为 `mv src`，当前在第二参位置；core 需截断到命令 `mv` 并取 dst 规格。
        let mut spec: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        unsafe {
            let _ = arg_spec(&"mv src".into(), &2, Out::from(&mut spec));
        }
        assert_eq!(&*ManuallyDrop::into_inner(spec), "2|");
        unregister_by_owner("t");
    }

    #[test]
    fn flags_do_not_occupy_positional_arg_index() {
        let _ = register_yaml(
            r#"
commands:
  - name: load
    subcommands:
      - name: plugin
        args:
          - name: load_namespace
            long: load-namespace
            action: set_true
          - name: plugin
            type: PLUGIN
  - name: unsetg
    args:
      - name: key
        type: OPTION_KEY
      - name: all
        long: all
        action: set_true
"#,
            "flag-plug",
        );
        // `load plugin <plugin>`：flag 在前，位置参数 plugin 仍解析为 PLUGIN(6)。
        let mut spec: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        unsafe {
            let _ = arg_spec(&"load plugin".into(), &2, Out::from(&mut spec));
        }
        assert_eq!(&*ManuallyDrop::into_inner(spec), "6|");

        // `unsetg <key>`：第一个位置参数为 OPTION_KEY(4)；`all` 是 flag，第二位置无规格。
        let mut spec2: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        unsafe {
            let _ = arg_spec(&"unsetg".into(), &1, Out::from(&mut spec2));
        }
        assert_eq!(&*ManuallyDrop::into_inner(spec2), "4|");

        let mut spec3: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        unsafe {
            let _ = arg_spec(&"unsetg".into(), &2, Out::from(&mut spec3));
        }
        assert_eq!(&*ManuallyDrop::into_inner(spec3), "");

        unregister_by_owner("flag-plug");
    }

    #[test]
    fn hidden_command_is_not_listed_as_completion() {
        let yaml = r#"
commands:
  - name: visible
  - name: hidden-cmd
    hidden: true
"#;
        let mut meta = cli_core_types::PluginMetadata::default();
        meta.name = "hidden-plug".into();
        meta.command_name = "hpns".into();
        meta.command_yaml = yaml.into();
        unsafe {
            let _ = crate::plugins::register_plugin(&meta);
        }
        let rows = list_rows(|out| unsafe {
            let _ = list_commands(out);
        });
        assert!(rows.iter().any(|c| c == "visible"));
        assert!(!rows.iter().any(|c| c == "hidden-cmd"));
        unsafe {
            let _ = crate::plugins::unregister_plugin(&"hidden-plug".into());
        }
    }

    /// Runtime front-end enforcement: `type: [repl]` is REPL-only, `tui`/`gui`
    /// match their own front end, and `ui` matches TUI and GUI together. The
    /// filter applies to completion listings and to dispatch availability
    /// checks, for top-level commands and subcommands.
    #[test]
    fn frontend_type_filter_applies_to_completion_and_dispatch() {
        let _guard = crate::frontend::TEST_LOCK.lock().unwrap();
        crate::print_content::tc_cli_set_tui_mode(false);
        crate::frontend::tc_cli_set_gui_mode(false);
        let yaml = r#"
commands:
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
  - name: hidden-tui
    type: [tui]
    hidden: true
  - name: everywhere
"#;
        let mut meta = cli_core_types::PluginMetadata::default();
        meta.name = "front-plug".into();
        meta.command_name = "fpns".into();
        meta.command_yaml = yaml.into();
        unsafe {
            let _ = crate::plugins::register_plugin(&meta);
        }
        let words = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let listed = || {
            list_rows(|out| unsafe {
                let _ = list_commands(out);
            })
        };

        // REPL: only repl-only among the typed commands is listed and routable.
        let repl = listed();
        assert!(repl.iter().any(|c| c == "repl-only"), "{repl:?}");
        assert!(repl.iter().any(|c| c == "everywhere"), "{repl:?}");
        for name in ["tui-only", "gui-only", "windowed", "hidden-tui"] {
            assert!(!repl.iter().any(|c| c == name), "repl should hide {name}: {repl:?}");
        }
        assert!(path_available(&words(&["repl-only"])));
        assert!(!path_available(&words(&["tui-only"])));
        assert!(!path_available(&words(&["gui-only"])));
        assert!(!path_available(&words(&["windowed"])));
        assert!(!path_available(&words(&["windowed", "inner"])));

        // TUI: tui-only and the `ui`-typed tree are available; gui-only and
        // repl-only are not. A repl-only subcommand under a `ui` parent is not.
        crate::print_content::tc_cli_set_tui_mode(true);
        let tui = listed();
        assert!(tui.iter().any(|c| c == "tui-only"), "{tui:?}");
        assert!(tui.iter().any(|c| c == "windowed"), "{tui:?}");
        assert!(tui.iter().any(|c| c == "everywhere"), "{tui:?}");
        for name in ["repl-only", "gui-only", "hidden-tui"] {
            assert!(!tui.iter().any(|c| c == name), "tui should hide {name}: {tui:?}");
        }
        assert!(path_available(&words(&["tui-only"])));
        assert!(path_available(&words(&["windowed"])));
        assert!(path_available(&words(&["windowed", "inner"])));
        assert!(!path_available(&words(&["windowed", "repl-inner"])));
        assert!(path_available(&words(&["hidden-tui"])));
        assert!(!path_available(&words(&["repl-only"])));
        assert!(!path_available(&words(&["gui-only"])));
        let tui_subs = list_rows(|out| unsafe {
            let _ = list_subcommands(&"windowed".into(), out);
        });
        assert_eq!(tui_subs, vec!["inner".to_string()]);

        // GUI: gui-only and the `ui`-typed tree are available; tui-only is not.
        crate::frontend::tc_cli_set_gui_mode(true);
        let gui = listed();
        assert!(gui.iter().any(|c| c == "gui-only"), "{gui:?}");
        assert!(gui.iter().any(|c| c == "windowed"), "{gui:?}");
        for name in ["repl-only", "tui-only", "hidden-tui"] {
            assert!(!gui.iter().any(|c| c == name), "gui should hide {name}: {gui:?}");
        }
        assert!(path_available(&words(&["gui-only"])));
        assert!(path_available(&words(&["windowed"])));
        assert!(path_available(&words(&["windowed", "inner"])));
        assert!(!path_available(&words(&["windowed", "repl-inner"])));
        assert!(!path_available(&words(&["tui-only"])));
        assert!(!path_available(&words(&["repl-only"])));

        crate::frontend::tc_cli_set_gui_mode(false);
        crate::print_content::tc_cli_set_tui_mode(false);
        unsafe {
            let _ = crate::plugins::unregister_plugin(&"front-plug".into());
        }
    }

    #[test]
    fn yaml_derives_auto_form_fields_with_flags_and_split() {
        let yaml = r#"
commands:
  - name: tools
    subcommands:
      - name: rename
        about: Rename workspace
        args:
          - name: name
            type: PLAIN
            required: true
            value_name: NAME
          - name: target
            long: target
            value_name: TARGET
          - name: local
            short: l
            value_name: DIR
            type: LOCAL_PATH
          - name: force
            long: force
            action: set_true
          - name: tags
            long: tags
            value_name: TAGS
            num_args: "1.."
"#;
        for key in ["Rename workspace", "NAME", "TARGET", "DIR", "TAGS"] {
            crate::i18n::register_entry("auto-form-plug", key, key, key, key, key);
        }
        let mut meta = cli_core_types::PluginMetadata::default();
        meta.name = "auto-form-plug".into();
        meta.dylib_name = "auto_form_plug".into();
        meta.command_name = "afp".into();
        meta.command_yaml = yaml.into();
        unsafe {
            let _ = crate::plugins::register_plugin(&meta);
        }
        let rows = crate::registered_ui::form_rows_for_test("tools rename");
        assert_eq!(rows.len(), 5, "spec + 4 value-taking fields: {rows:?}");
        assert_eq!(rows[0], "SPEC|Rename workspace|tools rename|tools rename ");
        assert_eq!(rows[1], "FIELD|NAME|1|0|0");
        assert_eq!(rows[2], "FIELD|TARGET|0|0|0|--target|0");
        assert_eq!(rows[3], "FIELD|DIR|0|0|3|-l|0");
        assert_eq!(rows[4], "FIELD|TAGS|0|0|0|--tags|1");

        unsafe {
            let _ = crate::plugins::unregister_plugin(&"auto-form-plug".into());
        }
        crate::i18n::unregister_by_owner("auto-form-plug");
        assert!(crate::registered_ui::form_rows_for_test("tools rename").is_empty());
    }
}
