// background.rs
// Background current session (the current freq) and return to main console
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use safer_ffi::prelude::*;

pub struct BackgroundCommand;

impl BackgroundCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        // 一个 freq 是一个会话：background 只挂起当前 freq（本地放入后台列表），
        // 不向服务端发 leave_freq——切换会话不算离开频点，服务端保留成员关系与
        // 未读 backlog（#208）。之后可随时 `foreground` 恢复。
        if let Some(freq) = crate::session::background_current() {
            print_content(
                &crate::tr("std.prompt.session.backgrounded").replace("{freq}", &freq).into(),
            );
        } else {
            print_content(&crate::tr("std.prompt.session.no_active").into());
        }
        Ok(())
    }
}

impl CommandExecutor for BackgroundCommand {
    fn name(&self) -> &'static str {
        "background"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
