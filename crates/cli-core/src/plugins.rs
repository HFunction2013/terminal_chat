use cli_core_types::{
    HostMetadata, PluginMetadata, PluginResult, Result, plugin_fn_types::GetPluginMetadataFn,
    plugin_fn_types::ListRemoteDirFn, plugin_fn_types::OnInitPluginFn,
    plugin_fn_types::OnShutdownPlugin, plugin_fn_types::PluginIsConnectedFn,
};
use hook_macro::register_hook;
use libloading::Library;
use safer_ffi::ffi_export;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::collections::{HashMap, HashSet};
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use which_dylib::{FindError, FindLibBuilder};

/// Build a library finder with the standard plugin search order:
/// `<exe>/plugins` -> `<exe>` -> `<$TC_DATA_DIR>/plugins`, then the
/// default `which_dylib` locations as a final fallback.
fn plugin_find_builder() -> FindLibBuilder {
    let mut builder = FindLibBuilder::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        builder = builder.add_path(dir.join("plugins")).add_path(dir);
    }
    if let Ok(data_dir) = std::env::var("TC_DATA_DIR")
        && !data_dir.is_empty()
    {
        builder = builder.add_path(std::path::PathBuf::from(data_dir).join("plugins"));
    }
    builder
}

static PLUGIN_MAP: LazyLock<Mutex<HashMap<String, PluginMetadata>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static COMMAND_PLUGIN_MAP: LazyLock<Mutex<HashMap<String, PluginMetadata>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 已加载插件库的句柄表：插件名 → Library。
///
/// 必须持有句柄：若 `load_plugin` 返回后句柄被 `dlclose` /
/// `FreeLibrary`，后续执行命令重新加载插件会得到新句柄，插件
/// 内部的 static（如 cli-standard 的 `LIB`）会重新初始化，
/// 导致 "cli-core not initialized"。`run_command` 必须复用这里
/// 保留的同一个句柄——Linux 下同路径 dlopen 复用句柄，但
/// Windows 下每次 LoadLibrary 都是新句柄，因此统一从这里取。
static PLUGIN_LIBS: LazyLock<Mutex<HashMap<String, Arc<Library>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 全局命令名 → 插件元数据。
///
/// 插件 load 时把其 `command_yaml` 顶层命令名登记进此表；未带 namespace 前缀的
/// 命令先在此表解析归属插件，而不是在指令前补默认 namespace 前缀。
static GLOBAL_COMMAND_MAP: LazyLock<Mutex<HashMap<String, PluginMetadata>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 已挂载 namespace 的插件名（`PluginMetadata.name`）集合。
///
/// 双态口径：插件代码已加载（在 [`PLUGIN_MAP`]）不等于 namespace 已挂载。只有进入
/// 本集合的插件，其命令才写入 [`COMMAND_PLUGIN_MAP`] / [`GLOBAL_COMMAND_MAP`] 与统一
/// 命令表，可被路由与补全命中。仅加载代码、未挂载的插件保留库句柄与归属项，但命令不可达。
static ACTIVE_NAMES: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

/// 当前正在初始化（on_init_plugin）的插件归属，core 内部上下文。
///
/// 各注册原语在写入条目时据此记录 owner，卸载时按 owner 清理；不经 FFI 传递，
/// 因此不改动插件注册原语签名。
static CURRENT_OWNER: LazyLock<Mutex<Option<String>>> = LazyLock::new(|| Mutex::new(None));

/// 记录当前初始化插件归属（`None` 清除）。仅 core 内部调用。
pub(crate) fn set_current_owner(name: Option<String>) {
    *CURRENT_OWNER.lock().unwrap() = name;
}

/// 读取当前归属插件名（core 内部）。
pub(crate) fn current_owner() -> Option<String> {
    CURRENT_OWNER.lock().unwrap().clone()
}

/// 解析插件 `command_yaml` 的顶层命令名（容错：解析失败返回空列表，不阻断加载）。
fn top_level_command_names(yaml: &str) -> Vec<String> {
    #[derive(serde::Deserialize)]
    struct YamlDoc {
        commands: Vec<YamlCmd>,
    }
    #[derive(serde::Deserialize)]
    struct YamlCmd {
        name: String,
    }
    serde_yaml::from_str::<YamlDoc>(yaml)
        .map(|doc| doc.commands.into_iter().map(|cmd| cmd.name).collect())
        .unwrap_or_default()
}

/// 简单语义化版本比较：a < b → -1，a == b → 0，a > b → 1。
fn cmp_version(a: &str, b: &str) -> i32 {
    let pa: Vec<u64> = a.split('.').filter_map(|s| s.parse().ok()).collect();
    let pb: Vec<u64> = b.split('.').filter_map(|s| s.parse().ok()).collect();
    for i in 0..pa.len().max(pb.len()) {
        let x = pa.get(i).copied().unwrap_or(0);
        let y = pb.get(i).copied().unwrap_or(0);
        if x < y {
            return -1;
        }
        if x > y {
            return 1;
        }
    }
    0
}

/// 校验插件声明的 host 版本范围（min_host_version / max_host_version）。
fn check_host_version(meta: &PluginMetadata) -> Option<PluginResult> {
    let host_ver = env!("CARGO_PKG_VERSION");
    let mut bound = None;
    if let TaggedOption::Some(v) = &meta.min_host_version {
        if cmp_version(host_ver, &v.to_string()) < 0 {
            bound = Some(format!(
                "plugin `{}` requires host >= {} but host is {}",
                meta.name,
                v.to_string(),
                host_ver
            ));
        }
    }
    if bound.is_none()
        && let TaggedOption::Some(v) = &meta.max_host_version
        && cmp_version(host_ver, &v.to_string()) > 0
    {
        bound = Some(format!(
            "plugin `{}` requires host <= {} but host is {}",
            meta.name,
            v.to_string(),
            host_ver
        ));
    }
    bound.map(|m| PluginResult { success: 0, exit_code: 103, msg: TaggedOption::Some(m.into()) })
}

/// （内部）取已加载插件的库句柄（Arc 克隆，生命周期不依赖锁）。
pub(crate) fn get_plugin_library(name: &str) -> Option<Arc<Library>> {
    PLUGIN_LIBS.lock().unwrap().get(name).cloned()
}

/// （内部）命令名是否已注册（供宿主命令分发直读，不经 FFI 出参包装）。
pub(crate) fn command_name_registered(cmd: &str) -> bool {
    COMMAND_PLUGIN_MAP.lock().unwrap().contains_key(cmd)
}

/// （内部）按 command_name 取插件元数据克隆（供宿主命令分发直读）。
pub(crate) fn plugin_by_command_name(cmd: &str) -> Option<PluginMetadata> {
    COMMAND_PLUGIN_MAP.lock().unwrap().get(cmd).cloned()
}

/// （内部）按全局命令名取归属插件元数据克隆（供命令分发直读）。
pub(crate) fn global_plugin_by_command(cmd: &str) -> Option<PluginMetadata> {
    GLOBAL_COMMAND_MAP.lock().unwrap().get(cmd).cloned()
}

/// （内部）已挂载插件的命令命名空间（`command_name`），排序去重；
/// 归属插件是否处于活跃（已挂载）状态；内置归属（空串）恒为活跃。
pub(crate) fn owner_is_active(owner: &str) -> bool {
    if owner.is_empty() {
        return true;
    }
    ACTIVE_NAMES.lock().unwrap().contains(owner)
}

/// 供顶层命令补全把可作为首词路由的 namespace 前缀一并列出。
/// 已加载（含摘除 namespace 后仅保留前缀路由）的插件命名空间都列出；
/// 是否带 `*` 活跃标记由 [`is_namespace_active`] 另行判断。
pub(crate) fn all_command_namespaces() -> Vec<String> {
    let map = PLUGIN_MAP.lock().unwrap();
    let mut namespaces: Vec<String> = map.values().map(|m| m.command_name.to_string()).collect();
    namespaces.sort();
    namespaces.dedup();
    namespaces
}

#[register_hook]
pub fn is_plugin_name_registered(identifier: &safer_ffi::String) -> Result {
    let map = PLUGIN_MAP.lock().unwrap();
    if map.contains_key(&identifier.to_string()) {
        Result::success()
    } else {
        Result::error("not found")
    }
}

#[register_hook]
pub fn is_plugin_command_name_registered(identifier: &safer_ffi::String) -> Result {
    let cmd_map = COMMAND_PLUGIN_MAP.lock().unwrap();
    if cmd_map.contains_key(&identifier.to_string()) {
        Result::success()
    } else {
        Result::error("not found")
    }
}

#[register_hook]
pub fn load_plugin(plugin_name: &safer_ffi::String) -> PluginResult {
    unsafe {
        match plugin_find_builder().find_result(plugin_name) {
            Ok(plugin_lib) => {
                let plugin_path =
                    plugin_lib.to_str().expect("Failed to convert `PathBuf` to `&str`");
                let lib = match Library::new(plugin_path.to_string()) {
                    Ok(lib) => lib,
                    Err(_) => {
                        // Err loading.
                        return PluginResult {
                            success: 0,
                            exit_code: 101,
                            msg: TaggedOption::Some("Failed to load plugin".into()),
                        };
                    }
                };

                let get_plugin_metadata = match lib
                    .get::<GetPluginMetadataFn>(b"get_plugin_metadata")
                {
                    Ok(f) => f,
                    Err(_) => {
                        // Err loading.
                        return PluginResult {
                            success: 0,
                            exit_code: 102,
                            msg: TaggedOption::Some("Failed to get `get_plugin_metadata`".into()),
                        };
                    }
                };
                let mut meta_buf: ManuallyDrop<PluginMetadata> =
                    ManuallyDrop::new(PluginMetadata::default());
                let _meta_res = get_plugin_metadata(Out::from(&mut meta_buf));
                let meta: PluginMetadata = ManuallyDrop::into_inner(meta_buf);
                // 检查插件声明的 host 版本范围。
                if let Some(err) = check_host_version(&meta) {
                    return err;
                }
                let on_init_plugin = match lib.get::<OnInitPluginFn>(b"on_init_plugin") {
                    Ok(f) => f,
                    Err(_) => {
                        // Err loading.
                        return PluginResult {
                            success: 0,
                            exit_code: 102,
                            msg: TaggedOption::Some("Failed to get `on_init_plugin`".into()),
                        };
                    }
                };
                let core_path = match FindLibBuilder::new().find_result("cli_core") {
                    Ok(p) => p,
                    Err(_) => {
                        return PluginResult {
                            success: 0,
                            exit_code: 99,
                            msg: TaggedOption::Some("Failed to get `cli_core`'s path.".into()),
                        };
                    }
                };
                let core_path_str =
                    core_path.to_str().expect("Failed to convert `PathBuf` to `&str`");
                set_current_owner(Some(meta.name.to_string()));
                let res = on_init_plugin(HostMetadata {
                    version: env!("CARGO_PKG_VERSION").into(),
                    cli_core_path: core_path_str.into(),
                });
                set_current_owner(None);
                if res.success != 1 {
                    return res;
                }

                // 仅加载代码：写入已加载集合，不挂载 namespace、不写路由表；
                // 挂载由 `mount_namespace` 显式触发。
                register_loaded(&meta);
                // 持有插件库句柄，run_command 复用同一句柄（跨平台）。
                PLUGIN_LIBS.lock().unwrap().insert(meta.name.to_string(), Arc::new(lib));
                PluginResult {
                    success: 1,
                    exit_code: 0,
                    msg: TaggedOption::Some("Plugin loaded successfully.".into()),
                }
            }
            Err(err) => match err {
                FindError::NotFound(s) => PluginResult {
                    success: 0,
                    exit_code: 100,
                    msg: TaggedOption::Some(format!("NotFoundError: {}", s).into()),
                },
                FindError::Ambiguous(v) => PluginResult {
                    success: 0,
                    exit_code: 99,
                    msg: TaggedOption::Some(format!("AmbiguousError: {:?}", v).into()),
                },
            },
        }
    }
}

/// 记录插件代码已加载（写入 [`PLUGIN_MAP`]），不挂载 namespace、不写路由表。
fn register_loaded(metadata: &PluginMetadata) {
    PLUGIN_MAP.lock().unwrap().insert(metadata.name.to_string(), metadata.clone());
}

/// 挂载插件 namespace：把命令写入命令命名空间表、全局命令表与统一命令表，并记入活跃集合。
/// 调用前提：插件代码已加载（[`register_loaded`] 已执行）。
fn mount_register(metadata: &PluginMetadata) -> std::result::Result<(), String> {
    let key = metadata.name.to_string();
    let cmd_key = metadata.command_name.to_string();

    // 先写统一命令表：命令名冲突按策略处理，策略 3 时整个挂载失败、
    // 不留下半套路由（global 表与活跃标记都不写）。
    crate::registered_commands::register_yaml(&metadata.command_yaml.to_string(), &key)?;

    COMMAND_PLUGIN_MAP.lock().unwrap().insert(cmd_key, metadata.clone());

    // 把顶层命令名登记进全局命令表；策略 2 覆盖旧归属，其余先注册者优先。
    let overwrite = crate::registered_commands::conflict_policy() == 2;
    let mut global = GLOBAL_COMMAND_MAP.lock().unwrap();
    for name in top_level_command_names(&metadata.command_yaml.to_string()) {
        if overwrite {
            global.insert(name, metadata.clone());
        } else {
            global.entry(name).or_insert_with(|| metadata.clone());
        }
    }
    ACTIVE_NAMES.lock().unwrap().insert(key);
    Ok(())
}

/// 摘除插件 namespace：移除裸命令的全局命令表条目与活跃标记；
/// **保留**命名空间别名路由与统一命令表行，使摘除后仍可经 `<ns> <命令>` 前缀
/// 执行、`<ns>` 顶层与子命令补全保留。插件代码、库句柄与已注册归属项保留。
/// 命名空间别名与命令表行在全量卸载时由 [`unregister_plugin`] 显式清理。
fn detach_register(metadata: &PluginMetadata) {
    let key = metadata.name.to_string();
    GLOBAL_COMMAND_MAP.lock().unwrap().retain(|_, m| m.name.to_string() != key);
    ACTIVE_NAMES.lock().unwrap().remove(&key);
}

/// 注册插件（兼容入口：代码加载并立即挂载 namespace）。
#[register_hook]
pub fn register_plugin(metadata: &PluginMetadata) -> Result {
    if PLUGIN_MAP.lock().unwrap().contains_key(&metadata.name.to_string()) {
        return Result::error("already registered");
    }
    register_loaded(metadata);
    if let Err(msg) = mount_register(metadata) {
        PLUGIN_MAP.lock().unwrap().remove(&metadata.name.to_string());
        return Result::error(&msg);
    }
    Result::success()
}

/// 按插件名或命令命名空间名在已加载集合中查找元数据克隆。
fn find_loaded(identifier: &str) -> Option<PluginMetadata> {
    let map = PLUGIN_MAP.lock().unwrap();
    map.get(identifier)
        .cloned()
        .or_else(|| map.values().find(|m| m.command_name.to_string() == identifier).cloned())
}

/// 挂载 namespace：插件代码未加载时先加载，再把命令载入路由 / 命令表。
#[register_hook]
pub fn mount_namespace(identifier: &safer_ffi::String) -> Result {
    let id = identifier.to_string();
    let meta = match find_loaded(&id) {
        Some(meta) => meta,
        None => {
            // 代码未加载：先走既有加载路径（仅加载代码），再按名 / 命名空间找回。
            unsafe {
                let _ = load_plugin(identifier);
            }
            match find_loaded(&id) {
                Some(meta) => meta,
                None => return Result::error("plugin not found"),
            }
        }
    };
    if let Err(msg) = mount_register(&meta) {
        return Result::error(&msg);
    }
    Result::success()
}

/// 摘除 namespace：仅摘路由与活跃标记，保留插件代码与归属项。
#[register_hook]
pub fn detach_namespace(identifier: &safer_ffi::String) -> Result {
    let Some(meta) = find_loaded(&identifier.to_string()) else {
        return Result::error("not found");
    };
    detach_register(&meta);
    Result::success()
}

/// 查询插件 namespace 是否已挂载（1=已挂载，0=未挂载）。
#[register_hook]
pub fn is_namespace_active(identifier: &safer_ffi::String, out: Out<'_, i32>) -> Result {
    let id = identifier.to_string();
    let active = ACTIVE_NAMES.lock().unwrap();
    let loaded = PLUGIN_MAP.lock().unwrap();
    let is_active = active.contains(&id)
        || loaded
            .values()
            .find(|m| m.command_name.to_string() == id)
            .map(|m| active.contains(&m.name.to_string()))
            .unwrap_or(false);
    out.write(if is_active { 1 } else { 0 });
    Result::success()
}

/// 通过名称获取插件
#[register_hook]
pub fn get_plugin(
    name: &safer_ffi::String,
    out: Out<'_, TaggedOption<safer_ffi::boxed::ThinBox<PluginMetadata>>>,
) -> Result {
    let map = PLUGIN_MAP.lock().unwrap();
    let value = match map.get(&name.to_string()) {
        Some(p) => TaggedOption::Some(safer_ffi::boxed::ThinBox::new(p.clone())),
        None => TaggedOption::None,
    };
    out.write(value);
    Result::success()
}

/// 通过 command_name 获取插件
#[register_hook]
pub fn get_plugin_by_command_name(
    command_name: &safer_ffi::String,
    out: Out<'_, TaggedOption<safer_ffi::boxed::ThinBox<PluginMetadata>>>,
) -> Result {
    let cmd_map = COMMAND_PLUGIN_MAP.lock().unwrap();
    let value = match cmd_map.get(&command_name.to_string()) {
        Some(p) => TaggedOption::Some(safer_ffi::boxed::ThinBox::new(p.clone())),
        None => TaggedOption::None,
    };
    out.write(value);
    Result::success()
}

/// 彻底删除插件：调用其 `on_shutdown_plugin`，移除元数据 / 路由 / 命令表条目，
/// 并按归属清理该插件在各注册表登记的选项与 UI 条目。
#[register_hook]
pub fn unregister_plugin(name: &safer_ffi::String) -> Result {
    let meta = { PLUGIN_MAP.lock().unwrap().remove(&name.to_string()) };
    let Some(meta) = meta else { return Result::error("not found") };

    // 通知插件 shutdown。句柄仍保留在 PLUGIN_LIBS：dlclose 正在执行的插件会使
    // 后续指令落在已卸载代码页上导致段错误；注册表移除后命令即失效，句柄随进程退出释放。
    if let Some(lib) = get_plugin_library(&meta.name.to_string()) {
        if let Ok(shutdown) = unsafe { lib.get::<OnShutdownPlugin>(b"on_shutdown_plugin") } {
            let _ = shutdown();
        }
    }

    // 摘除路由 / 活跃标记。
    detach_register(&meta);
    // detach 保留命名空间别名路由；全量卸载需显式移除。
    COMMAND_PLUGIN_MAP.lock().unwrap().remove(&meta.command_name.to_string());

    // 按归属清理选项与 UI 注册项。
    crate::registered_options::unregister_by_owner(&meta.name.to_string());
    crate::registered_ui::unregister_by_owner(&meta.name.to_string());
    crate::registered_commands::unregister_by_owner(&meta.name.to_string());
    crate::registered_commands::unregister_categories_by_owner(&meta.name.to_string());
    crate::i18n::unregister_by_owner(&meta.name.to_string());

    Result::success()
}

/// 检查插件是否存在
#[register_hook]
pub fn has_plugin(name: &safer_ffi::String) -> Result {
    let map = PLUGIN_MAP.lock().unwrap();
    if map.contains_key(&name.to_string()) { Result::success() } else { Result::error("not found") }
}

/// 获取插件数量（经出参回填；状态经 Result.code 表达）。
#[register_hook]
pub fn plugin_count(out: Out<'_, i32>) -> Result {
    let map = PLUGIN_MAP.lock().unwrap();
    out.write(map.len() as i32);
    Result::success()
}

/// 清空所有插件
#[register_hook]
pub fn clear_plugins() -> Result {
    PLUGIN_MAP.lock().unwrap().clear();
    COMMAND_PLUGIN_MAP.lock().unwrap().clear();
    GLOBAL_COMMAND_MAP.lock().unwrap().clear();
    ACTIVE_NAMES.lock().unwrap().clear();
    PLUGIN_LIBS.lock().unwrap().clear();
    crate::registered_options::clear_all();
    crate::registered_ui::clear_all();
    crate::registered_commands::clear_all();
    crate::i18n::clear_all();
    Result::success()
}

#[register_hook]
pub fn get_all_plugins(out: Out<'_, safer_ffi::Vec<PluginMetadata>>) -> Result {
    let map = PLUGIN_MAP.lock().unwrap();
    let plugins: Vec<PluginMetadata> = map.values().cloned().collect();
    out.write(plugins.into());
    Result::success()
}

/// 列举远端目录条目名：转发到已加载 cli-standard 插件的 RPC 通路，供 TUI 路径补全。
/// 插件未加载或符号缺失时回填空列表，不阻断补全。
#[register_hook]
pub fn remote_list_dir(
    dir: &safer_ffi::String,
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> Result {
    let Some(lib) = get_plugin_library("cli-standard") else {
        out.write(Vec::new().into());
        return Result::success();
    };
    let list_dir: ListRemoteDirFn = unsafe {
        match lib.get(b"list_remote_dir") {
            Ok(f) => *f,
            Err(_) => {
                out.write(Vec::new().into());
                return Result::success();
            }
        }
    };
    list_dir(dir, out);
    Result::success()
}

/// 查询插件当前 TCP 连接态（1=已连接，0=未连接）：转发到 cli-standard 插件；
/// 插件未加载或符号缺失时回写 0。
#[register_hook]
pub fn is_connected(out: Out<'_, i32>) -> Result {
    let Some(lib) = get_plugin_library("cli-standard") else {
        out.write(0);
        return Result::success();
    };
    let f: PluginIsConnectedFn = unsafe {
        match lib.get(b"is_connected") {
            Ok(s) => *s,
            Err(_) => {
                out.write(0);
                return Result::success();
            }
        }
    };
    out.write(f());
    Result::success()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_command_table_registers_and_unregisters() {
        let mut meta = PluginMetadata::default();
        meta.name = "t-plug-global".into();
        meta.dylib_name = "t_plug_global".into();
        meta.command_name = "tns".into();
        meta.command_yaml = "commands:\n  - name: foo\n  - name: bar\n".into();

        unsafe {
            assert_eq!(register_plugin(&meta).code, 0);
            assert!(command_name_registered("tns"));
            assert!(global_plugin_by_command("foo").is_some());
            assert!(global_plugin_by_command("bar").is_some());

            assert_eq!(unregister_plugin(&"t-plug-global".into()).code, 0);
            assert!(!command_name_registered("tns"));
            assert!(global_plugin_by_command("foo").is_none());
            assert!(global_plugin_by_command("bar").is_none());
        }
    }

    #[test]
    fn loaded_but_unmounted_is_not_routable_until_mounted() {
        let mut meta = PluginMetadata::default();
        meta.name = "t-plug-mount".into();
        meta.dylib_name = "t_plug_mount".into();
        meta.command_name = "mns".into();
        meta.command_yaml = "commands:\n  - name: baz\n".into();

        register_loaded(&meta);
        // 未挂载：路由表 / 全局表 / 活跃集合均不可见。
        assert!(!command_name_registered("mns"));
        assert!(global_plugin_by_command("baz").is_none());
        assert!(!ACTIVE_NAMES.lock().unwrap().contains(&meta.name.to_string()));

        assert!(mount_register(&meta).is_ok());
        assert!(command_name_registered("mns"));
        assert!(global_plugin_by_command("baz").is_some());
        assert!(ACTIVE_NAMES.lock().unwrap().contains(&meta.name.to_string()));

        detach_register(&meta);
        // 方案 A：摘除后保留命名空间别名前缀路由（`mns <命令>` 可执行、前缀可补全），
        // 但裸命令全局别名与活跃（已挂载）标记移除。
        assert!(command_name_registered("mns"));
        assert!(global_plugin_by_command("baz").is_none());
        assert!(!ACTIVE_NAMES.lock().unwrap().contains(&meta.name.to_string()));

        // 彻底卸载，清理 PLUGIN_MAP、别名路由与归属项。
        unsafe {
            assert_eq!(unregister_plugin(&meta.name).code, 0);
        }
        assert!(!command_name_registered("mns"));
    }
}
