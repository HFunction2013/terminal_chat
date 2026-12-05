// hard.rs
// Exit and relaunch the client process with the original arguments.
use crate::LIB;
use crate::commands::CommandExecutor;
use anyhow::Result;
use clap::ArgMatches;

pub struct HardCommand;

impl HardCommand {
    pub fn execute(&self) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content, request_hard_restart);
        let _ = request_hard_restart();
        print_content(&crate::tr("std.msg.restart.hard").into());
        Ok(())
    }
}

impl CommandExecutor for HardCommand {
    fn name(&self) -> &'static str {
        "hard"
    }

    fn run(&self, _matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
