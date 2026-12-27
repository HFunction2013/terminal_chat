//! 宿主 UI 注册表（菜单 / 侧栏 / 底部片段）。
//!
//! 插件在初始化阶段通过注册原语登记菜单项、侧栏可折叠大项 / 小项与底部栏片段；
//! 宿主 cli 只从注册表渲染，不内嵌具体插件的菜单 / 侧栏知识。
//!
//! 受当前 safer_ffi 版本限制，ReprC 结构体内不能内嵌 `Vec`（`String` 为 Opaque），
//! 故条目模型保留在本模块内部；跨 FFI 注册原语只收标量 / 字符串，查询经
//! `Out<Vec<String>>` 回传扁平记录行（字段以 `|` 分隔）。
//!
//! 可译字段（菜单 label/group、表单 title/field label、侧栏 title/label、底部
//! 静态片段 label）存的是 i18n key；注册时不固化译文快照，查询时按当前语言
//! 经 [`crate::i18n::translate`] 现译。命令名、选项 key、前缀符号、命令行参数、
//! 标识符等非译字段原样存储与输出。

use ::safer_ffi::prelude::*;
use cli_core_types::Result;
use cli_core_types::ui::{BottomFragmentFn, ViewComponentFn};
use hook_macro::register_hook;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

/// 表单输入字段（内部模型）。
#[derive(Clone, Debug, PartialEq)]
struct FormField {
    label: String,
    required: bool,
    secret: bool,
    kind: i32,
    /// Canonical option flag (`--long` / `-short`) for auto-generated forms.
    flag: String,
    /// Split whitespace-separated values into multiple argv tokens.
    split: bool,
}

/// Description of one auto-derived form field (from commands.yaml metadata).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AutoFormField {
    pub label: String,
    pub required: bool,
    pub secret: bool,
    pub kind: i32,
    pub flag: String,
    pub split: bool,
}

/// 待提交命令的表单规格（内部模型）。
#[derive(Clone, Debug, PartialEq, Default)]
struct FormSpec {
    title: String,
    cmd: String,
    prefill: String,
    fields: Vec<FormField>,
    owner: String,
}

/// 菜单项动作。
#[derive(Clone, Debug, PartialEq)]
enum MenuAction {
    /// 直接执行命令行参数。
    Run(Vec<String>),
    /// 弹出参数表单；按 `cmd` 关联已注册字段。
    Form(FormSpec),
}

/// 已注册菜单项（内部模型）。
#[derive(Clone, Debug, PartialEq)]
struct MenuItem {
    label: String,
    group: String,
    accel: String,
    action: MenuAction,
    owner: String,
    view: String,
}

/// 侧栏可折叠大项（栏目壳）。
#[derive(Clone, Debug, PartialEq)]
struct SideSection {
    id: String,
    title: String,
    default_open: bool,
    source: String,
    owner: String,
    view: String,
}

/// 侧栏小项（条目模板：归属栏目 + 前缀符号 + 内容占位；动态条目内容由宿主快照回填）。
/// `highlight` 标记该模板用于当前高亮条目（如当前会话整行着色）；`line` 区分
/// 主行（0）与次行（1，如插件名下方的命名空间行）。
#[derive(Clone, Debug, PartialEq)]
struct SideItem {
    section: String,
    prefix: String,
    label: String,
    highlight: bool,
    line: i32,
    /// Text inserted into the input bar on single click (`{name}`/`{namespace}` filled by host).
    click: String,
    /// Command invoked on double click.
    double_cmd: String,
    owner: String,
    view: String,
}

static MENU_ITEMS: LazyLock<Mutex<Vec<MenuItem>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static FORM_SPECS: LazyLock<Mutex<HashMap<String, FormSpec>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static SIDE_SECTIONS: LazyLock<Mutex<Vec<SideSection>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static SIDE_ITEMS: LazyLock<Mutex<Vec<SideItem>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static BOTTOM_FRAGMENTS: LazyLock<Mutex<Vec<(String, String, String)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
/// 底部片段逐帧回调表：(回调, 归属插件名, 所属 View)；宿主查询时逐个调用取当前文本。
static BOTTOM_FRAGMENT_FNS: LazyLock<Mutex<Vec<(BottomFragmentFn, String, String)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// View 定义（#207）。
#[derive(Clone, Debug, PartialEq)]
struct ViewDef {
    name: String,
    /// i18n key 或空串（显示时回退到 name）。
    title: String,
    owner: String,
    removed: bool,
    /// 被 remove 后又被 add 恢复（`--added` 过滤）。
    added: bool,
}

/// View 输出区组件（#207）。
#[derive(Clone, Debug, PartialEq)]
struct ViewComponent {
    id: String,
    kind: i32,
    payload: String,
    view: String,
    owner: String,
}

static VIEWS: LazyLock<Mutex<Vec<ViewDef>>> = LazyLock::new(|| {
    Mutex::new(vec![ViewDef {
        name: "main".to_string(),
        title: String::new(),
        owner: String::new(),
        removed: false,
        added: false,
    }])
});
static CURRENT_VIEW: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new("main".to_string()));
/// 每个插件（owner）当前的注册目标 View；未设置时默认 `main`。
static VIEW_SCOPES: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static VIEW_COMPONENTS: LazyLock<Mutex<Vec<ViewComponent>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
/// Dynamic View component callbacks: (id, callback, owner, view).
static VIEW_COMPONENT_FNS: LazyLock<Mutex<Vec<(String, ViewComponentFn, String, String)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn current_owner_key() -> String {
    crate::plugins::current_owner().unwrap_or_default()
}

/// 当前插件注册 UI 条目时应归属的 View（未显式设置时为 `main`）。
fn target_view() -> String {
    let owner = current_owner_key();
    VIEW_SCOPES.lock().unwrap().get(&owner).cloned().unwrap_or_else(|| "main".to_string())
}

/// 当前活动 View 名；若被删除则回退 `main`。
pub(crate) fn current_view_name() -> String {
    CURRENT_VIEW.lock().unwrap().clone()
}

/// 拆分命令行字符串为参数（空白分隔）。
fn split_argv(argv: &str) -> Vec<String> {
    argv.split_whitespace().map(|s| s.to_string()).collect()
}

/// 登记一个菜单项（幂等：同标签 / 组 / 动作已存在则不重复插入）。
///
/// `action_kind` 见 [`cli_core_types::ui::ui_action_kind`]；`argv` 为空格分隔命令行；
/// `form_cmd` 非空时按表单动作关联已注册字段。
#[register_hook]
fn register_menu_item(
    label: &safer_ffi::String,
    group: &safer_ffi::String,
    accel: &safer_ffi::String,
    action_kind: &i32,
    argv: &safer_ffi::String,
    form_cmd: &safer_ffi::String,
) -> Result {
    let action = if *action_kind == cli_core_types::ui::ui_action_kind::FORM {
        let spec =
            FORM_SPECS.lock().unwrap().get(&form_cmd.to_string()).cloned().unwrap_or_default();
        MenuAction::Form(spec)
    } else {
        MenuAction::Run(split_argv(&argv.to_string()))
    };
    let owner = current_owner_key();
    let item = MenuItem {
        label: label.to_string(),
        group: group.to_string(),
        accel: accel.to_string(),
        action,
        owner,
        view: target_view(),
    };
    let mut items = MENU_ITEMS.lock().unwrap();
    if !items.iter().any(|existing| existing == &item) {
        items.push(item);
    }
    Result::success()
}

/// 登记表单骨架（标题 / 命令 / 输入框前缀）；字段由 [`register_form_field`] 按
/// `form_cmd` 追加。已存在时只补全标题 / 前缀，不清空已登记字段。
#[register_hook]
fn register_form_spec(
    title: &safer_ffi::String,
    cmd: &safer_ffi::String,
    prefill: &safer_ffi::String,
) -> Result {
    let mut specs = FORM_SPECS.lock().unwrap();
    let spec = specs.entry(cmd.to_string()).or_default();
    spec.title = title.to_string();
    spec.cmd = cmd.to_string();
    spec.prefill = prefill.to_string();
    spec.owner = crate::plugins::current_owner().unwrap_or_default();
    // A manually registered spec is the rich override for any auto-derived
    // default with the same command; replace its fields instead of appending.
    spec.fields.clear();
    Result::success()
}

/// 登记表单字段，按 `form_cmd` 关联到对应表单规格。
#[register_hook]
fn register_form_field(
    form_cmd: &safer_ffi::String,
    label: &safer_ffi::String,
    required: &i32,
    secret: &i32,
    kind: &i32,
) -> Result {
    let mut specs = FORM_SPECS.lock().unwrap();
    let spec = specs.entry(form_cmd.to_string()).or_default();
    if spec.owner.is_empty() {
        spec.owner = crate::plugins::current_owner().unwrap_or_default();
    }
    spec.fields.push(FormField {
        label: label.to_string(),
        required: *required != 0,
        secret: *secret != 0,
        kind: *kind,
        flag: String::new(),
        split: false,
    });
    Result::success()
}

/// Store a default form derived from commands.yaml for a command that has
/// no manual spec. Manual `register_form_spec` calls later replace it.
pub(crate) fn register_auto_form(
    owner: &str,
    cmd: &str,
    title: &str,
    prefill: &str,
    fields: Vec<AutoFormField>,
) {
    let spec = FormSpec {
        title: title.to_string(),
        cmd: cmd.to_string(),
        prefill: prefill.to_string(),
        fields: fields
            .into_iter()
            .map(|f| FormField {
                label: f.label,
                required: f.required,
                secret: f.secret,
                kind: f.kind,
                flag: f.flag,
                split: f.split,
            })
            .collect(),
        owner: owner.to_string(),
    };
    // Manual forms register during plugin init before commands.yaml runs;
    // never let an auto default replace a hand-written rich spec.
    FORM_SPECS.lock().unwrap().entry(cmd.to_string()).or_insert(spec);
}

/// 登记一个侧栏可折叠大项（栏目壳）。
#[register_hook]
fn register_side_section(
    id: &safer_ffi::String,
    title: &safer_ffi::String,
    default_open: &i32,
    source: &safer_ffi::String,
) -> Result {
    let section = SideSection {
        id: id.to_string(),
        title: title.to_string(),
        default_open: *default_open != 0,
        source: source.to_string(),
        owner: current_owner_key(),
        view: target_view(),
    };
    let mut sections = SIDE_SECTIONS.lock().unwrap();
    if !sections.iter().any(|s| s.id == section.id) {
        sections.push(section);
    }
    Result::success()
}

/// 往指定大项下登记一个侧栏条目模板：归属栏目 + 前缀符号 + 内容占位；
/// `highlight` 非 0 表示该模板用于高亮当前条目；`line` 0 为主行、1 为次行。
#[register_hook]
fn register_side_item(
    section: &safer_ffi::String,
    prefix: &safer_ffi::String,
    label: &safer_ffi::String,
    highlight: &i32,
    line: &i32,
) -> Result {
    let item = SideItem {
        section: section.to_string(),
        prefix: prefix.to_string(),
        label: label.to_string(),
        highlight: *highlight != 0,
        line: *line,
        click: String::new(),
        double_cmd: String::new(),
        owner: current_owner_key(),
        view: target_view(),
    };
    let mut items = SIDE_ITEMS.lock().unwrap();
    if !items.iter().any(|existing| existing == &item) {
        items.push(item);
    }
    Result::success()
}

/// Declare single-click (inserted text) and double-click (command) behavior
/// for a registered sidebar item template (#173).
#[register_hook]
fn register_side_item_action(
    section: &safer_ffi::String,
    label: &safer_ffi::String,
    click: &safer_ffi::String,
    double_cmd: &safer_ffi::String,
) -> Result {
    let mut items = SIDE_ITEMS.lock().unwrap();
    for item in items
        .iter_mut()
        .filter(|i| i.section == section.to_string() && i.label == label.to_string())
    {
        item.click = click.to_string();
        item.double_cmd = double_cmd.to_string();
    }
    Result::success()
}

/// 登记一个底部状态栏追加片段。
#[register_hook]
fn register_bottom(label: &safer_ffi::String) -> Result {
    let owner = current_owner_key();
    let view = target_view();
    let mut fragments = BOTTOM_FRAGMENTS.lock().unwrap();
    if !fragments.iter().any(|(f, _, v)| f == &label.to_string() && v == &view) {
        fragments.push((label.to_string(), owner, view));
    }
    Result::success()
}

/// 登记一个底部片段逐帧回调；宿主查询时调用已注册回调取当前片段文本。
/// 未注册回调的插件不参与逐帧查询。
#[register_hook]
fn register_bottom_callback(cb: &BottomFragmentFn) -> Result {
    let owner = current_owner_key();
    let view = target_view();
    let mut fns = BOTTOM_FRAGMENT_FNS.lock().unwrap();
    if !fns.iter().any(|(existing, _, _)| std::ptr::fn_addr_eq(*existing, *cb)) {
        fns.push((*cb, owner, view));
    }
    Result::success()
}

/// 登记一个 View（#207）。同名内置 `main` 允许补充标题；其余重名报错。
/// 成功后把当前插件的后续注册作用域切到该 View（等价于自动 attach）。
#[register_hook]
fn register_view(name: &safer_ffi::String, title: &safer_ffi::String) -> Result {
    let name = name.to_string().trim().to_string();
    if name.is_empty() {
        return Result::error("empty view name");
    }
    let owner = current_owner_key();
    {
        let mut views = VIEWS.lock().unwrap();
        if let Some(existing) = views.iter_mut().find(|v| v.name == name) {
            if existing.name == "main" && existing.owner.is_empty() {
                existing.title = title.to_string();
            } else if existing.owner == owner {
                existing.title = title.to_string();
            } else {
                return Result::error(&format!("view `{name}` already registered"));
            }
        } else {
            views.push(ViewDef {
                name: name.clone(),
                title: title.to_string(),
                owner: owner.clone(),
                removed: false,
                added: false,
            });
        }
    }
    VIEW_SCOPES.lock().unwrap().insert(owner, name);
    Result::success()
}

/// 附加到已存在的 View：之后本插件登记的菜单 / 侧栏 / 底部 / 输出组件归入该 View。
#[register_hook]
fn attach_view(name: &safer_ffi::String) -> Result {
    let name = name.to_string().trim().to_string();
    let exists = VIEWS.lock().unwrap().iter().any(|v| v.name == name);
    if !exists {
        return Result::error(&format!("unknown view `{name}`"));
    }
    VIEW_SCOPES.lock().unwrap().insert(current_owner_key(), name);
    Result::success()
}

/// 清除当前插件的 View 注册作用域（后续条目回到 `main`）。
#[register_hook]
fn reset_view_scope() -> Result {
    VIEW_SCOPES.lock().unwrap().remove(&current_owner_key());
    Result::success()
}

/// 切换当前活动 View；已移除 / 未知的 View 拒绝切换。
#[register_hook]
fn set_current_view(name: &safer_ffi::String) -> Result {
    let name = name.to_string().trim().to_string();
    let views = VIEWS.lock().unwrap();
    match views.iter().find(|v| v.name == name) {
        Some(v) if !v.removed => {
            *CURRENT_VIEW.lock().unwrap() = name;
            Result::success()
        }
        Some(_) => {
            Result::error(&format!("view `{name}` is removed; run `ui view add {name}` first"))
        }
        None => Result::error(&format!("unknown view `{name}`")),
    }
}

/// 读取当前活动 View 名。
#[register_hook]
fn get_current_view(out: Out<'_, safer_ffi::String>) -> Result {
    out.write(current_view_name().into());
    Result::success()
}

/// 移除一个 View：隐藏但保留其注册内容；`main` 不可移除；移除当前 View 会切回 `main`。
#[register_hook]
fn remove_view(name: &safer_ffi::String) -> Result {
    let name = name.to_string().trim().to_string();
    if name == "main" {
        return Result::error("cannot remove the main view");
    }
    let mut views = VIEWS.lock().unwrap();
    let Some(view) = views.iter_mut().find(|v| v.name == name) else {
        return Result::error(&format!("unknown view `{name}`"));
    };
    view.removed = true;
    view.added = false;
    let mut current = CURRENT_VIEW.lock().unwrap();
    if *current == name {
        *current = "main".to_string();
    }
    Result::success()
}

/// 恢复一个已移除的 View（`--added` 过滤据此判定）。
#[register_hook]
fn add_view(name: &safer_ffi::String) -> Result {
    let name = name.to_string().trim().to_string();
    let mut views = VIEWS.lock().unwrap();
    let Some(view) = views.iter_mut().find(|v| v.name == name) else {
        return Result::error(&format!("unknown view `{name}`"));
    };
    if view.removed {
        view.removed = false;
        view.added = true;
    }
    Result::success()
}

/// 列出全部 View：每行 `name|title|removed|current|added|owner`。
#[register_hook]
fn list_views(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let views = VIEWS.lock().unwrap();
    let current = CURRENT_VIEW.lock().unwrap().clone();
    let rows: Vec<String> = views
        .iter()
        .map(|v| {
            let title =
                if v.title.is_empty() { String::new() } else { crate::i18n::translate(&v.title) };
            format!(
                "{}|{}|{}|{}|{}|{}",
                v.name,
                title,
                i32::from(v.removed),
                i32::from(v.name == current),
                i32::from(v.added),
                v.owner
            )
        })
        .collect();
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        rows.into_iter().map(|r| r.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 为当前活动的 View 登记一个输出区组件（#207）。
/// `kind` 见 [`cli_core_types::ui::ui_view_component_kind`]。
#[register_hook]
fn register_view_component(
    id: &safer_ffi::String,
    kind: &i32,
    payload: &safer_ffi::String,
) -> Result {
    let id = id.to_string().trim().to_string();
    if id.is_empty() {
        return Result::error("empty component id");
    }
    let component = ViewComponent {
        id: id.clone(),
        kind: *kind,
        payload: payload.to_string(),
        view: target_view(),
        owner: current_owner_key(),
    };
    let mut components = VIEW_COMPONENTS.lock().unwrap();
    if let Some(existing) =
        components.iter_mut().find(|c| c.view == component.view && c.id == component.id)
    {
        *existing = component;
    } else {
        components.push(component);
    }
    Result::success()
}

/// Register a dynamic output component for the current View. The callback is
/// invoked when the host queries components; each returned line becomes one
/// `TEXT` row with the same component id.
#[register_hook]
fn register_view_component_callback(id: &safer_ffi::String, cb: &ViewComponentFn) -> Result {
    let id = id.to_string().trim().to_string();
    if id.is_empty() {
        return Result::error("empty component id");
    }
    let owner = current_owner_key();
    let view = target_view();
    let mut fns = VIEW_COMPONENT_FNS.lock().unwrap();
    if let Some(existing) =
        fns.iter_mut().find(|(i, _, o, v)| *i == id && *o == owner && *v == view)
    {
        existing.1 = *cb;
    } else {
        fns.push((id, *cb, owner, view));
    }
    Result::success()
}

/// 列出当前活动 View 的输出区组件：每行 `id|kind|payload`（TEXT_KEY 已现译）。
#[register_hook]
fn get_view_components(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let current = current_view_name();
    let components = VIEW_COMPONENTS.lock().unwrap();
    let mut rows: Vec<String> = components
        .iter()
        .filter(|c| c.view == current)
        .map(|c| {
            let payload = if c.kind == cli_core_types::ui::ui_view_component_kind::TEXT_KEY {
                crate::i18n::translate(&c.payload)
            } else {
                c.payload.clone()
            };
            format!("{}|{}|{}", c.id, c.kind, payload)
        })
        .collect();
    drop(components);
    let fns = VIEW_COMPONENT_FNS.lock().unwrap();
    for (id, cb, _, view) in fns.iter() {
        if *view != current {
            continue;
        }
        let text = unsafe { cb() }.to_string();
        for line in text.lines() {
            rows.push(format!("{id}|{}|{line}", cli_core_types::ui::ui_view_component_kind::TEXT));
        }
    }
    drop(fns);
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        rows.into_iter().map(|r| r.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 命令补全候选：`mode` 为 `active`（未移除）或 `removed`（已移除）。
pub(crate) fn view_completion_candidates(mode: &str, prefix: &str) -> Option<Vec<String>> {
    let want_removed = match mode {
        "active" => false,
        "removed" => true,
        _ => return None,
    };
    let views = VIEWS.lock().unwrap();
    Some(
        views
            .iter()
            .filter(|v| v.removed == want_removed && v.name.starts_with(prefix))
            .map(|v| v.name.clone())
            .collect(),
    )
}

/// 固定侧栏大项：`View` 列表（只读快照；条目内容由宿主从 `list_views` 渲染）。
fn fixed_view_section() -> SideSection {
    SideSection {
        id: "sec-views".to_string(),
        title: "View".to_string(),
        default_open: true,
        source: "views".to_string(),
        owner: String::new(),
        view: current_view_name(),
    }
}

/// 列出全部已注册菜单项；每行 `label|group|accel|kind|argv|form_cmd`。
#[register_hook]
fn get_menu_items(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let current = current_view_name();
    let items = MENU_ITEMS.lock().unwrap();
    let rows: Vec<String> = items
        .iter()
        .filter(|item| item.view == current)
        .map(|item| {
            let (kind, argv, form_cmd) = match &item.action {
                MenuAction::Run(argv) => {
                    (cli_core_types::ui::ui_action_kind::RUN, argv.join(" "), String::new())
                }
                MenuAction::Form(spec) => {
                    (cli_core_types::ui::ui_action_kind::FORM, String::new(), spec.cmd.clone())
                }
            };
            format!(
                "{}|{}|{}|{}|{}|{}",
                crate::i18n::translate(&item.label),
                crate::i18n::translate(&item.group),
                item.accel,
                kind,
                argv,
                form_cmd
            )
        })
        .collect();
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        rows.into_iter().map(|r| r.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 列出全部已注册侧栏大项；每行 `id|title|default_open|source`。
#[register_hook]
fn get_side_sections(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let current = current_view_name();
    let sections = SIDE_SECTIONS.lock().unwrap();
    let mut rows: Vec<String> = vec![{
        let fixed = fixed_view_section();
        format!("{}|{}|{}|{}", fixed.id, fixed.title, i32::from(fixed.default_open), fixed.source)
    }];
    rows.extend(sections.iter().filter(|s| s.view == current).map(|s| {
        format!(
            "{}|{}|{}|{}",
            s.id,
            crate::i18n::translate(&s.title),
            i32::from(s.default_open),
            s.source
        )
    }));
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        rows.into_iter().map(|r| r.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 列出全部已注册侧栏条目模板；每行 `section|prefix|label|highlight|line`。
#[register_hook]
fn get_side_items(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let current = current_view_name();
    let items = SIDE_ITEMS.lock().unwrap();
    let rows: Vec<String> = items
        .iter()
        .filter(|i| i.view == current)
        .map(|i| {
            format!(
                "{}|{}|{}|{}|{}|{}|{}",
                i.section,
                i.prefix,
                // Side-item labels are snapshot template placeholders (`{name}` /
                // `{namespace}`), not i18n keys; they are substituted by the
                // TUI and must pass through unchanged.
                i.label,
                i32::from(i.highlight),
                i.line,
                i.click,
                i.double_cmd
            )
        })
        .collect();
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        rows.into_iter().map(|r| r.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 列出全部已注册底部片段：静态登记文本 + 各逐帧回调当前返回的非空文本；每行 `label`。
#[register_hook]
fn get_bottom_fragments(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let current = current_view_name();
    let mut rows: Vec<String> = BOTTOM_FRAGMENTS
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, _, view)| *view == current)
        .map(|(label, _, _)| crate::i18n::translate(label))
        .collect();
    for (cb, _, view) in BOTTOM_FRAGMENT_FNS.lock().unwrap().iter() {
        if *view != current {
            continue;
        }
        let text = unsafe { cb() }.to_string();
        if !text.trim().is_empty() {
            rows.push(text);
        }
    }
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        rows.into_iter().map(|r| r.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 按 `form_cmd` 取回表单规格：首行 `SPEC|title|cmd|prefill`，其后每行
/// `FIELD|label|required|secret|kind`；未注册时返回空缓冲。
#[register_hook]
fn get_form_spec(
    form_cmd: &safer_ffi::String,
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> Result {
    let specs = FORM_SPECS.lock().unwrap();
    let mut rows: Vec<String> = Vec::new();
    if let Some(spec) = specs.get(&form_cmd.to_string()) {
        rows.push(format!(
            "SPEC|{}|{}|{}",
            crate::i18n::translate(&spec.title),
            spec.cmd,
            spec.prefill
        ));
        for f in &spec.fields {
            let mut row = format!(
                "FIELD|{}|{}|{}|{}",
                crate::i18n::translate(&f.label),
                i32::from(f.required),
                i32::from(f.secret),
                f.kind
            );
            if !f.flag.is_empty() || f.split {
                row.push_str(&format!("|{}|{}", f.flag, i32::from(f.split)));
            }
            rows.push(row);
        }
    }
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        rows.into_iter().map(|r| r.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 移除归属为 `owner` 的全部 UI 注册项（卸载插件时调用）。
pub(crate) fn unregister_by_owner(owner: &str) {
    MENU_ITEMS.lock().unwrap().retain(|i| i.owner != owner);
    FORM_SPECS.lock().unwrap().retain(|_, s| s.owner != owner);
    SIDE_SECTIONS.lock().unwrap().retain(|s| s.owner != owner);
    SIDE_ITEMS.lock().unwrap().retain(|i| i.owner != owner);
    BOTTOM_FRAGMENTS.lock().unwrap().retain(|(_, o, _)| o != owner);
    BOTTOM_FRAGMENT_FNS.lock().unwrap().retain(|(_, o, _)| o != owner);
    VIEW_COMPONENTS.lock().unwrap().retain(|c| c.owner != owner);
    VIEW_COMPONENT_FNS.lock().unwrap().retain(|(_, _, o, _)| o != owner);
    VIEW_SCOPES.lock().unwrap().remove(owner);
    let mut views = VIEWS.lock().unwrap();
    views.retain(|v| v.owner != owner);
    if !views.iter().any(|v| v.name == "main") {
        views.push(ViewDef {
            name: "main".to_string(),
            title: String::new(),
            owner: String::new(),
            removed: false,
            added: false,
        });
    }
    let mut current = CURRENT_VIEW.lock().unwrap();
    if !views.iter().any(|v| v.name == *current) {
        *current = "main".to_string();
    }
}

/// 清空全部 UI 注册项（清空插件时调用）。
pub(crate) fn clear_all() {
    MENU_ITEMS.lock().unwrap().clear();
    FORM_SPECS.lock().unwrap().clear();
    SIDE_SECTIONS.lock().unwrap().clear();
    SIDE_ITEMS.lock().unwrap().clear();
    BOTTOM_FRAGMENTS.lock().unwrap().clear();
    BOTTOM_FRAGMENT_FNS.lock().unwrap().clear();
    VIEW_COMPONENTS.lock().unwrap().clear();
    VIEW_COMPONENT_FNS.lock().unwrap().clear();
    VIEW_SCOPES.lock().unwrap().clear();
    *VIEWS.lock().unwrap() = vec![ViewDef {
        name: "main".to_string(),
        title: String::new(),
        owner: String::new(),
        removed: false,
        added: false,
    }];
    *CURRENT_VIEW.lock().unwrap() = "main".to_string();
}

/// Expose form spec rows to sibling module tests (auto-form coverage).
#[cfg(test)]
pub(crate) fn form_rows_for_test(form_cmd: &str) -> Vec<String> {
    let mut buf: std::mem::ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
        std::mem::ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
    unsafe {
        let _ = get_form_spec(&form_cmd.into(), Out::from(&mut buf));
    }
    std::mem::ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;

    /// 这些测试共享全局 UI 注册表 / 当前 View，串行执行避免互相清空或切 View。
    static TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

    fn set_lang(value: &str) {
        crate::global_settings::set_raw_option("LANGUAGE", value);
    }

    fn clear_lang() {
        crate::global_settings::remove_raw_option("LANGUAGE");
    }

    fn menu_rows() -> Vec<String> {
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        unsafe {
            let _ = get_menu_items(Out::from(&mut buf));
        }
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    fn spec_rows(form_cmd: &str) -> Vec<String> {
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        unsafe {
            let _ = get_form_spec(&form_cmd.into(), Out::from(&mut buf));
        }
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn register_menu_item_is_idempotent() {
        let _guard = TEST_LOCK.lock().unwrap();
        clear_lang();
        crate::i18n::register_entry("ui-test", "menu.connect", "Connect", "连接", "", "");
        crate::i18n::register_entry("ui-test", "menu.group.conn", "Connection", "连接组", "", "");
        set_lang("en");
        unsafe {
            let _ = register_menu_item(
                &"menu.connect".into(),
                &"menu.group.conn".into(),
                &"C".into(),
                &cli_core_types::ui::ui_action_kind::RUN,
                &"connect".into(),
                &"".into(),
            );
            let _ = register_menu_item(
                &"menu.connect".into(),
                &"menu.group.conn".into(),
                &"C".into(),
                &cli_core_types::ui::ui_action_kind::RUN,
                &"connect".into(),
                &"".into(),
            );
        }
        let rows = menu_rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0], "Connect|Connection|C|0|connect|");

        set_lang("zh");
        let rows = menu_rows();
        assert_eq!(rows[0], "连接|连接组|C|0|connect|");

        clear_lang();
        unregister_by_owner("ui-test");
        crate::i18n::unregister_by_owner("ui-test");
    }

    #[test]
    fn form_fields_aggregate_by_cmd() {
        let _guard = TEST_LOCK.lock().unwrap();
        unsafe {
            let _ = register_form_field(&"join_freq".into(), &"field.freq_id".into(), &1, &0, &0);
            let _ = register_form_field(&"join_freq".into(), &"field.password".into(), &0, &1, &0);
        }
        let specs = FORM_SPECS.lock().unwrap();
        let spec = specs.get("join_freq").expect("form spec created");
        assert_eq!(spec.fields.len(), 2);
        assert!(spec.fields[0].required);
        assert!(spec.fields[1].secret);
        // 内部模型保存的是 i18n key，不是译文快照。
        assert_eq!(spec.fields[0].label, "field.freq_id");
    }

    #[test]
    fn form_spec_round_trips_via_out() {
        let _guard = TEST_LOCK.lock().unwrap();
        clear_lang();
        crate::i18n::register_entry("ui-test", "spec.join", "Join Frequency", "加入频道", "", "");
        crate::i18n::register_entry(
            "ui-test",
            "field.freq_id",
            "Frequency ID:",
            "频道 ID:",
            "",
            "",
        );
        set_lang("en");
        unsafe {
            let _ = register_form_spec(&"spec.join".into(), &"join_rt".into(), &"join_rt ".into());
            let _ = register_form_field(&"join_rt".into(), &"field.freq_id".into(), &1, &0, &0);
        }
        let rows = spec_rows("join_rt");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], "SPEC|Join Frequency|join_rt|join_rt ");
        assert_eq!(rows[1], "FIELD|Frequency ID:|1|0|0");

        set_lang("zh");
        let rows = spec_rows("join_rt");
        assert_eq!(rows[0], "SPEC|加入频道|join_rt|join_rt ");
        assert_eq!(rows[1], "FIELD|频道 ID:|1|0|0");

        clear_lang();
        unregister_by_owner("ui-test");
        crate::i18n::unregister_by_owner("ui-test");
    }

    #[test]
    fn side_item_templates_round_trip_via_out() {
        let _guard = TEST_LOCK.lock().unwrap();
        clear_lang();
        crate::i18n::register_entry("ui-test", "side.plugin", "Plugin", "插件", "", "");
        set_lang("en");
        unsafe {
            let _ = register_side_section(
                &"sec-rt".into(),
                &"side.plugin".into(),
                &1,
                &"plugins".into(),
            );
            let _ = register_side_item(&"sec-rt".into(), &" • ".into(), &"{name}".into(), &0, &0);
            let _ =
                register_side_item(&"sec-rt".into(), &" : ".into(), &"{namespace}".into(), &0, &1);
        }
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        unsafe {
            let _ = get_side_items(Out::from(&mut buf));
        }
        let rows: Vec<String> =
            ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect();
        // 占位符模板与 prefix 符号都不是 i18n key，原样保留。
        let matched: Vec<&String> = rows.iter().filter(|r| r.starts_with("sec-rt|")).collect();
        assert_eq!(matched.len(), 2);
        // Seven columns: section|prefix|label|highlight|line|click|double-click.
        // The action columns stay empty until `register_side_item_action` runs (#173).
        assert_eq!(matched[0], "sec-rt| • |{name}|0|0||");
        assert_eq!(matched[1], "sec-rt| : |{namespace}|0|1||");

        // Declaring the actions fills those two columns in place.
        unsafe {
            let _ = register_side_item_action(
                &"sec-rt".into(),
                &"{name}".into(),
                &"{name}".into(),
                &"msg {name}".into(),
            );
        }
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        unsafe {
            let _ = get_side_items(Out::from(&mut buf));
        }
        let rows: Vec<String> =
            ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect();
        assert!(
            rows.iter().any(|r| r == "sec-rt| • |{name}|0|0|{name}|msg {name}"),
            "side item actions must round-trip: {rows:?}"
        );

        set_lang("zh");
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        unsafe {
            let _ = get_side_sections(Out::from(&mut buf));
        }
        let rows: Vec<String> =
            ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect();
        assert!(rows.iter().any(|r| r == "sec-rt|插件|1|plugins"));

        clear_lang();
        unregister_by_owner("ui-test");
        crate::i18n::unregister_by_owner("ui-test");
    }

    fn view_rows() -> Vec<String> {
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        unsafe {
            let _ = list_views(Out::from(&mut buf));
        }
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    fn component_rows() -> Vec<String> {
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        unsafe {
            let _ = get_view_components(Out::from(&mut buf));
        }
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    unsafe extern "C" fn dynamic_component() -> safer_ffi::String {
        "first line\nsecond line".into()
    }

    #[test]
    fn dynamic_view_component_callback_emits_each_line() {
        let _guard = TEST_LOCK.lock().unwrap();
        clear_lang();
        crate::plugins::set_current_owner(None);
        unsafe {
            let _ = set_current_view(&"main".into());
            let _ = reset_view_scope();
            crate::plugins::set_current_owner(Some("dyn-view-test".to_string()));
            let _ = register_view(&"files".into(), &"".into());
            let cb: ViewComponentFn = dynamic_component;
            let _ = register_view_component_callback(&"remote-files".into(), &cb);
            let _ = set_current_view(&"files".into());
            let mut name: std::mem::ManuallyDrop<safer_ffi::String> =
                std::mem::ManuallyDrop::new(safer_ffi::String::from(String::new()));
            let _ = get_current_view(Out::from(&mut name));
            assert_eq!(std::mem::ManuallyDrop::into_inner(name).to_string(), "files");
        }
        let rows = component_rows();
        assert!(rows.iter().any(|r| r == "remote-files|1|first line"), "{rows:?}");
        assert!(rows.iter().any(|r| r == "remote-files|1|second line"), "{rows:?}");
        crate::registered_ui::unregister_by_owner("dyn-view-test");
        unsafe {
            let _ = set_current_view(&"main".into());
        }
    }

    #[test]
    fn views_register_attach_switch_remove_add_and_filter_queries() {
        let _guard = TEST_LOCK.lock().unwrap();
        clear_lang();
        crate::plugins::set_current_owner(None);
        unsafe {
            let _ = set_current_view(&"main".into());
            let _ = reset_view_scope();
            crate::plugins::set_current_owner(Some("view-test-a".to_string()));
            crate::i18n::register_entry(
                "view-test-a",
                "view.menu.files",
                "Files Menu",
                "Files Menu",
                "",
                "",
            );
            crate::i18n::register_entry(
                "view-test-a",
                "view.menu.extra",
                "Main Extra",
                "Main Extra",
                "",
                "",
            );
            let _ = register_view(&"files".into(), &"".into());
            let _ = register_menu_item(
                &"view.menu.files".into(),
                &"Files".into(),
                &"F".into(),
                &cli_core_types::ui::ui_action_kind::RUN,
                &"ls".into(),
                &"".into(),
            );
            let _ = register_view_component(
                &"hint".into(),
                &cli_core_types::ui::ui_view_component_kind::TEXT,
                &"hello".into(),
            );
            let _ = attach_view(&"main".into());
            let _ = register_menu_item(
                &"view.menu.extra".into(),
                &"Main".into(),
                &"M".into(),
                &cli_core_types::ui::ui_action_kind::RUN,
                &"whoami".into(),
                &"".into(),
            );
        }
        // `main` 是内置 View；`files` 进入列表但当前仍为 `main`。
        let rows = view_rows();
        assert!(rows.iter().any(|r| r.starts_with("main|") && r.split('|').nth(3) == Some("1")));
        assert!(rows.iter().any(|r| r.starts_with("files|") && r.split('|').nth(2) == Some("0")));
        assert_eq!(view_completion_candidates("active", "").unwrap(), vec!["main", "files"]);
        assert!(view_completion_candidates("removed", "").unwrap().is_empty());
        // 菜单按当前 View 过滤：main 上只有 Main Extra，不含 files 的菜单项。
        let rows = menu_rows();
        assert!(rows.iter().any(|r| r.starts_with("Main Extra|")));
        assert!(!rows.iter().any(|r| r.starts_with("Files Menu|")));
        // 输出区组件只在所属 View 可见。
        assert!(component_rows().is_empty());

        unsafe {
            let _ = set_current_view(&"files".into());
        }
        let rows = menu_rows();
        assert!(rows.iter().any(|r| r.starts_with("Files Menu|")));
        assert!(!rows.iter().any(|r| r.starts_with("Main Extra|")));
        assert_eq!(component_rows(), vec!["hint|1|hello"]);

        // 未知 View 切换被拒绝；移除当前 View 后回退 main。
        unsafe {
            assert_eq!(set_current_view(&"nope".into()).code, 1);
            assert_eq!(remove_view(&"files".into()).code, 0);
            assert_eq!(remove_view(&"main".into()).code, 1);
        }
        assert_eq!(current_view_name(), "main");
        assert!(view_completion_candidates("active", "").unwrap().iter().all(|n| n == "main"));
        assert_eq!(view_completion_candidates("removed", "").unwrap(), vec!["files"]);
        unsafe {
            assert_eq!(set_current_view(&"files".into()).code, 1);
            assert_eq!(add_view(&"files".into()).code, 0);
            assert_eq!(set_current_view(&"files".into()).code, 0);
        }
        let rows = view_rows();
        let files = rows.iter().find(|r| r.starts_with("files|")).unwrap();
        assert_eq!(files.split('|').nth(2), Some("0"));
        assert_eq!(files.split('|').nth(4), Some("1"));
        assert_eq!(component_rows(), vec!["hint|1|hello"]);

        // 卸载归属插件清理其 View / 条目，并回退到 main。
        unregister_by_owner("view-test-a");
        assert_eq!(current_view_name(), "main");
        assert!(!view_rows().iter().any(|r| r.starts_with("files|")));
        let rows = menu_rows();
        assert!(!rows.iter().any(|r| r.starts_with("Main Extra|") || r.starts_with("Files Menu|")));
        assert!(component_rows().is_empty());
        crate::i18n::unregister_by_owner("view-test-a");
        crate::plugins::set_current_owner(None);
    }

    #[test]
    fn unregister_by_owner_removes_owner_ui_and_dict_entries() {
        let _guard = TEST_LOCK.lock().unwrap();
        clear_lang();
        unsafe {
            crate::plugins::set_current_owner(Some("ui-plug-a".to_string()));
            crate::i18n::register_entry("ui-plug-a", "menu.a", "Owner A Menu", "A 菜单", "", "");
            let _ = register_menu_item(
                &"menu.a".into(),
                &"menu.g".into(),
                &"".into(),
                &cli_core_types::ui::ui_action_kind::RUN,
                &"connect".into(),
                &"".into(),
            );
            let _ = register_side_section(
                &"sec-owner-a".into(),
                &"side.a".into(),
                &1,
                &"plugins".into(),
            );
            crate::plugins::set_current_owner(Some("ui-plug-b".to_string()));
            crate::i18n::register_entry("ui-plug-b", "menu.b", "Owner B Menu", "B 菜单", "", "");
            let _ = register_menu_item(
                &"menu.b".into(),
                &"menu.g".into(),
                &"".into(),
                &cli_core_types::ui::ui_action_kind::RUN,
                &"join".into(),
                &"".into(),
            );
            crate::plugins::set_current_owner(None);
        }

        set_lang("en");
        let rows = menu_rows();
        assert!(rows.iter().any(|r| r.starts_with("Owner A Menu|")));
        assert!(rows.iter().any(|r| r.starts_with("Owner B Menu|")));

        // 对齐 `plugins::unregister_plugin`：UI 注册表与词典表按归属一并清理。
        unregister_by_owner("ui-plug-a");
        crate::i18n::unregister_by_owner("ui-plug-a");
        let rows = menu_rows();
        assert!(!rows.iter().any(|r| r.starts_with("Owner A Menu|")));
        assert!(rows.iter().any(|r| r.starts_with("Owner B Menu|")));
        // 归属插件的词典条目一并移除：未知 key 回退安全通用文本，不回显 key。
        assert_eq!(crate::i18n::translate("menu.a"), "(message unavailable)");
        assert_eq!(crate::i18n::translate("menu.b"), "Owner B Menu");

        unregister_by_owner("ui-plug-b");
        crate::i18n::unregister_by_owner("ui-plug-b");
        assert!(!menu_rows().iter().any(|r| r.starts_with("Owner B Menu|")));
        assert_eq!(crate::i18n::translate("menu.b"), "(message unavailable)");

        clear_lang();
    }

    #[test]
    fn auto_form_metadata_round_trips_and_manual_override_wins() {
        let _guard = TEST_LOCK.lock().unwrap();
        clear_lang();
        for key in ["auto.cmd", "Name", "Target", "Manual Title", "Manual Field"] {
            let text = match key {
                "auto.cmd" => "Auto command",
                other => other,
            };
            crate::i18n::register_entry("auto-test", key, text, text, text, text);
        }
        register_auto_form(
            "auto-owner",
            "auto cmd",
            "auto.cmd",
            "auto cmd ",
            vec![
                AutoFormField {
                    label: "Name".into(),
                    required: true,
                    secret: false,
                    kind: 0,
                    flag: String::new(),
                    split: false,
                },
                AutoFormField {
                    label: "Target".into(),
                    required: false,
                    secret: false,
                    kind: 0,
                    flag: "--target".into(),
                    split: true,
                },
            ],
        );
        let rows = spec_rows("auto cmd");
        assert_eq!(rows[0], "SPEC|Auto command|auto cmd|auto cmd ");
        assert_eq!(rows[1], "FIELD|Name|1|0|0");
        assert_eq!(rows[2], "FIELD|Target|0|0|0|--target|1");

        // A hand-written spec replaces the auto default instead of being appended.
        unsafe {
            let _ =
                register_form_spec(&"Manual Title".into(), &"auto cmd".into(), &"auto cmd ".into());
            let _ = register_form_field(&"auto cmd".into(), &"Manual Field".into(), &1, &0, &0);
        }
        let rows = spec_rows("auto cmd");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], "SPEC|Manual Title|auto cmd|auto cmd ");
        assert_eq!(rows[1], "FIELD|Manual Field|1|0|0");

        // A subsequent auto registration must not overwrite the manual override.
        register_auto_form(
            "auto-other",
            "auto cmd",
            "Auto Again",
            "auto cmd ",
            vec![AutoFormField {
                label: "Wrong".into(),
                required: false,
                secret: false,
                kind: 0,
                flag: String::new(),
                split: false,
            }],
        );
        let rows = spec_rows("auto cmd");
        assert_eq!(rows[0], "SPEC|Manual Title|auto cmd|auto cmd ");
        assert_eq!(rows[1], "FIELD|Manual Field|1|0|0");

        unregister_by_owner("auto-owner");
        unregister_by_owner("auto-other");
        crate::i18n::unregister_by_owner("auto-test");
        clear_lang();
    }
}
