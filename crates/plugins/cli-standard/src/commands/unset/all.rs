// all.rs
// Clear all session options.
use crate::LIB;
use crate::commands::CommandExecutor;
use anyhow::Result;
use clap::ArgMatches;

pub struct AllCommand;

impl AllCommand {
    pub fn execute(&self) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content, clear_all_session_options);
        let _res = clear_all_session_options();
        print_content(&crate::tr("std.prompt.setting.cleared_session").into());
        Ok(())
    }
}

impl CommandExecutor for AllCommand {
    fn name(&self) -> &'static str {
        "all"
    }

    fn run(&self, _matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
