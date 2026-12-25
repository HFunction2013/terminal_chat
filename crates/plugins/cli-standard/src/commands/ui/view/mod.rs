//! View 管理命令（#207）：switch / list / remove / add。
//!
//! View 注册表由 cli-core 维护；本模块经 core 导出的 hook 读写，TUI 与 GUI
//! 共享同一份注册表与同一套命令。

use crate::LIB;
use crate::commands::CommandExecutor;
use anyhow::Result;
use clap::ArgMatches;
use libloading::Library;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;

pub mod add;
pub mod list;
pub mod remove;
pub mod switch;

pub struct ViewCommand;

impl CommandExecutor for ViewCommand {
    fn name(&self) -> &'static str {
        "view"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        if let Some(sub) = matches.subcommand_matches("switch") {
            return switch::SwitchCommand.run(sub);
        }
        if let Some(sub) = matches.subcommand_matches("list") {
            return list::ListCommand.run(sub);
        }
        if let Some(sub) = matches.subcommand_matches("remove") {
            return remove::RemoveCommand.run(sub);
        }
        if let Some(sub) = matches.subcommand_matches("add") {
            return add::AddCommand.run(sub);
        }
        Ok(())
    }
}

/// 一行 View 快照（来自 core `list_views`）：`name|title|removed|current|added|owner`。
pub(crate) struct ViewRow {
    pub(crate) name: String,
    pub(crate) removed: bool,
    pub(crate) current: bool,
    pub(crate) added: bool,
}

fn parse_rows(rows: &[String]) -> Vec<ViewRow> {
    rows.iter()
        .filter_map(|row| {
            let mut p = row.split('|');
            let name = p.next()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let _title = p.next().unwrap_or("");
            let removed = p.next().unwrap_or("0").trim() != "0";
            let current = p.next().unwrap_or("0").trim() != "0";
            let added = p.next().unwrap_or("0").trim() != "0";
            Some(ViewRow { name, removed, current, added })
        })
        .collect()
}

/// 从 core 拉取全部 View 快照。
pub(crate) fn view_rows(lib: &Library) -> Vec<ViewRow> {
    cli_core_macros::load_core_symbols!(lib, list_views);
    let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
        ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
    let _ = list_views(Out::from(&mut buf));
    let rows: Vec<String> = ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect();
    parse_rows(&rows)
}

/// `lib` 是 cli-standard 初始化时缓存的核心库句柄。
pub(crate) fn core_lib() -> &'static Library {
    LIB.get().expect("`cli-core` not initialized")
}
