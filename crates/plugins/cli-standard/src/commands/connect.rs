// connect.rs
// Connect the server
use crate::LIB;
use crate::commands::CommandExecutor;
use anyhow::Result;
use clap::ArgMatches;
use cli_core_types::GlobalOption;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;

pub struct ConnectCommand;

/// 写一条全局选项（参照 `setg` 命令通路）。
fn set_global(key: &str, value: &str) -> Result<()> {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, set_global_option);
    let option = GlobalOption::new(key, value);
    let mut echo: ManuallyDrop<GlobalOption> = ManuallyDrop::new(GlobalOption::default());
    let _res = set_global_option(&option, Out::from(&mut echo));
    Ok(())
}

/// 读一条全局选项；未设置返回 `None`。
fn read_global(key: &str) -> Option<String> {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, get_global_option);
    let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
        ManuallyDrop::new(TaggedOption::None);
    let _ = get_global_option(&key.into(), Out::from(&mut buf));
    match ManuallyDrop::into_inner(buf) {
        TaggedOption::Some(v) => Some(v.to_string()),
        TaggedOption::None => None,
    }
}

/// 把一条全局选项恢复成 `old`；原本未设置时删除。
fn restore_global(key: &str, old: Option<String>) -> Result<()> {
    match old {
        Some(v) => set_global(key, &v),
        None => {
            let lib = LIB.get().expect("`cli-core` not initialized");
            cli_core_macros::load_core_symbols!(lib, remove_global_option);
            let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
                ManuallyDrop::new(TaggedOption::None);
            let _ = remove_global_option(&key.into(), Out::from(&mut buf));
            Ok(())
        }
    }
}

impl ConnectCommand {
    /// `server` 可选：`HOST[:PORT]`；传入时用这组地址去连接，**连接成功才**回写
    /// SERVER / PORT，失败时恢复原值，状态栏因此不会显示一个没连上的地址（#210）。
    pub fn execute(&self, server: Option<String>) -> Result<()> {
        let mut restore: Vec<(&str, Option<String>)> = Vec::new();
        if let Some(addr) = server {
            let addr = addr.trim().to_string();
            if !addr.is_empty() {
                let (host, port) = crate::connection::split_host_port(&addr);
                if !host.is_empty() {
                    restore.push(("SERVER", read_global("SERVER")));
                    set_global("SERVER", &host)?;
                }
                if let Some(p) = port {
                    restore.push(("PORT", read_global("PORT")));
                    set_global("PORT", &p)?;
                }
            }
        }
        match crate::connection::connect_now() {
            Ok(()) => Ok(()),
            Err(e) => {
                for (key, old) in restore.into_iter().rev() {
                    let _ = restore_global(key, old);
                }
                Err(e)
            }
        }
    }
}

impl CommandExecutor for ConnectCommand {
    fn name(&self) -> &'static str {
        "connect"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let server = matches.get_one::<String>("server").cloned();
        self.execute(server)
    }
}
