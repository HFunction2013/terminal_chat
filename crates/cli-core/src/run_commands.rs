use crate::aliases::alias_target;
use crate::cmd_state::{set_in_cmd, set_interrupted};
use crate::plugins::{
    command_name_registered, get_plugin_library, global_plugin_by_command, plugin_by_command_name,
};
use ::safer_ffi::prelude::*;
use cli_core_types::Result;
use cli_core_types::RunCommandFn;
use hook_macro::register_hook;
use libloading::Library;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use which_dylib::{FindError, FindLibBuilder};

/// 别名展开的最大深度，防止 alias 互相指向形成死循环。
const MAX_ALIAS_EXPANSION_DEPTH: usize = 10;

struct CommandGuard;
impl Drop for CommandGuard {
    fn drop(&mut self) {
        let _ = set_in_cmd(false);
        let _ = set_interrupted(false);
    }
}

/// 展开命令行开头的别名（可含参数、可链式指向别名）。
///
/// 例如别名 `ll -> ls -la`：输入 `ll /tmp` 展开为 `ls -la /tmp`。
/// 深度超过 [`MAX_ALIAS_EXPANSION_DEPTH`] 时停止，避免环。
fn expand_aliases(args: &mut Vec<safer_ffi::String>) {
    for _ in 0..MAX_ALIAS_EXPANSION_DEPTH {
        let Some(first) = args.first().cloned() else { return };
        // 内部直读别名表，不经 FFI 出参包装。
        let Some(target) = alias_target(&first.to_string()) else { return };
        // target 可能是 `cmd` 或 `cmd arg1 arg2`，按 shell 词法拆分。
        let mut expanded: Vec<safer_ffi::String> = shell_words::split(&target)
            .unwrap_or_else(|_| vec![target])
            .into_iter()
            .map(|s| s.into())
            .collect();
        expanded.extend(args.iter().skip(1).cloned());
        *args = expanded;
    }
}

#[register_hook]
fn run_command(args: &safer_ffi::Vec<safer_ffi::String>) -> Result {
    let mut args = args.clone();
    // 先做别名展开，再判断命令名是否已注册（否则 `ll` 这类别名会被加 std 前缀）。
    let mut args_vec: Vec<safer_ffi::String> = args.iter().cloned().collect();
    expand_aliases(&mut args_vec);
    args = safer_ffi::Vec::from(args_vec);

    // yaml 别名（如 `away` → `status`）在路由前归一到本名，插件 clap 只需认识本名。
    let mut first_name = args.first().unwrap().to_string();
    let canonical = crate::registered_commands::canonical_name(&first_name);
    if canonical != first_name {
        let mut rewritten: Vec<safer_ffi::String> = args.iter().cloned().collect();
        rewritten[0] = canonical.clone().into();
        args = safer_ffi::Vec::from(rewritten);
        first_name = canonical;
    }

    // 冲突策略 4：多个插件提供同一顶层命令名时，短名歧义，要求用命名空间前缀。
    if !command_name_registered(&first_name)
        && crate::registered_commands::ambiguous_top_level(&first_name)
    {
        return Result {
            code: 104,
            message: format!("command `{first_name}` is ambiguous; use `<namespace> {first_name}`")
                .into(),
        };
    }

    // 路由：先匹配显式 namespace（command_name）；未命中再查全局命令表，按归属插件
    // 解析。全局命中时由 core 内部补 namespace 首词以适配插件 clap，不在用户指令
    // 上写默认 namespace 前缀。
    let metadata = if command_name_registered(&first_name) {
        plugin_by_command_name(&first_name)
    } else if let Some(meta) = global_plugin_by_command(&first_name) {
        let ns = meta.command_name.to_string();
        let full_args: Vec<safer_ffi::String> =
            std::iter::once(ns.into()).chain(args.iter().cloned()).collect();
        args = safer_ffi::Vec::from(full_args);
        Some(meta)
    } else {
        None
    };

    let metadata = match metadata {
        Some(m) => m,
        None => {
            return Result {
                code: 103,
                message: format!("command `{first_name}` not found").to_string().into(),
            };
        }
    };

    // Runtime front-end gate: a command's `type` list applies in the shared
    // binary too (e.g. `type: [repl]` is REPL-only even though the same build
    // also hosts the TUI/GUI). Strip the namespace prefix before lookup so
    // `ui ...` and `std ui ...` resolve to the same command entry.
    let namespace = metadata.command_name.to_string();
    let mut command_words: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    if command_words.first().map(String::as_str) == Some(namespace.as_str()) {
        command_words.remove(0);
    }
    if !crate::registered_commands::path_available(&command_words) {
        let label = command_words.first().cloned().unwrap_or_else(|| first_name.clone());
        return Result {
            code: 103,
            message: format!("command `{label}` is not available in this front end").into(),
        };
    }

    let plugin_name = metadata.name;
    let plugin_dylib_name = metadata.dylib_name;

    // 优先复用 `load_plugin` 保留的句柄：Windows 上重复 `Library::new`
    // 每次 LoadLibrary 都是新句柄，插件内 static（cli-standard 的 LIB）
    // 会重新初始化，导致 "cli-core not initialized"。复用同一句柄跨平台一致。
    let lib_run_command: RunCommandFn =
        if let Some(plugin_lib) = get_plugin_library(&plugin_name.to_string()) {
            match unsafe { plugin_lib.get::<RunCommandFn>(b"run_command") } {
                Ok(f) => *f,
                Err(_) => {
                    return Result {
                        code: 101,
                        message: "Failed to load symbol run_command".to_string().into(),
                    };
                }
            }
        } else {
            // 回退：未通过 load_plugin 注册的插件，按路径临时加载。
            match FindLibBuilder::new().find_result(&plugin_dylib_name) {
                Ok(plugin_lib) => {
                    let plugin_lib_path =
                        plugin_lib.to_str().expect("Failed to convert `PathBuf` to `&str`");
                    let lib = match unsafe { Library::new(plugin_lib_path) } {
                        Ok(lib) => lib,
                        Err(_) => {
                            return Result {
                                code: 101,
                                message: format!(
                                    "Failed to load plugin {plugin_name} ({plugin_dylib_name})"
                                )
                                .into(),
                            };
                        }
                    };
                    match unsafe { lib.get::<RunCommandFn>(b"run_command") } {
                        Ok(f) => *f,
                        Err(_) => {
                            return Result {
                                code: 101,
                                message: "Failed to load symbol run_command".to_string().into(),
                            };
                        }
                    }
                }
                Err(e) => {
                    return match e {
                        FindError::NotFound(s) => {
                            Result { code: 100, message: format!("NotFoundError: {}", s).into() }
                        }
                        FindError::Ambiguous(v) => {
                            Result { code: 99, message: format!("AmbiguousError: {:?}", v).into() }
                        }
                    };
                }
            }
        };

    let _ = set_in_cmd(true);
    let _guard = CommandGuard;
    lib_run_command(&args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static BEFORE: AtomicUsize = AtomicUsize::new(0);
    static ON: AtomicUsize = AtomicUsize::new(0);
    static AFTER: AtomicUsize = AtomicUsize::new(0);
    static LAST_LEN: AtomicUsize = AtomicUsize::new(0);

    // The hooks the `register_hook` macro builds around `run_command` — the same
    // chain the cli-first (REPL) dispatch goes through, since the REPL submits
    // every line to this export.
    unsafe extern "C" fn before(args: *mut safer_ffi::Vec<safer_ffi::String>) -> bool {
        BEFORE.fetch_add(1, Ordering::SeqCst);
        // A before hook may rewrite the cloned arguments in place.
        LAST_LEN.store(unsafe { (&(*args)).len() }, Ordering::SeqCst);
        false
    }

    unsafe extern "C" fn on(_args: *const safer_ffi::Vec<safer_ffi::String>) -> bool {
        ON.fetch_add(1, Ordering::SeqCst);
        false
    }

    unsafe extern "C" fn after(_args: *const safer_ffi::Vec<safer_ffi::String>) -> bool {
        AFTER.fetch_add(1, Ordering::SeqCst);
        false
    }

    #[test]
    fn cli_first_dispatch_runs_hook_chain() {
        BEFORE.store(0, Ordering::SeqCst);
        ON.store(0, Ordering::SeqCst);
        AFTER.store(0, Ordering::SeqCst);
        register_before_run_command(before);
        register_on_run_command(on);
        register_after_run_command(after);

        let args: safer_ffi::Vec<safer_ffi::String> = vec!["no_such_command_213".into()].into();
        let result = unsafe { run_command(&args) };
        clear_run_command_hooks();

        // An unknown command still walks the chain: Before → On → impl → After.
        assert_eq!(result.code, 103);
        assert_eq!(BEFORE.load(Ordering::SeqCst), 1);
        assert_eq!(ON.load(Ordering::SeqCst), 1);
        assert_eq!(AFTER.load(Ordering::SeqCst), 1);
        assert_eq!(LAST_LEN.load(Ordering::SeqCst), 1);
    }
}
