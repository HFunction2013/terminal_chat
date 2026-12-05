// restart/mod.rs
// Reload runtime state; `hard` restarts the client process.
use crate::commands::CommandExecutor;
use anyhow::Result;
use clap::ArgMatches;

pub struct RestartCommand;

impl RestartCommand {
    /// Soft restart: reload persisted aliases / macros in-process; the plugin
    /// mount state and server connection stay unchanged.
    pub fn soft(&self) -> Result<()> {
        let lib = crate::LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content, reload_aliases, reload_macros);
        let _ = reload_aliases();
        let _ = reload_macros();
        print_content(&crate::tr("std.msg.restart.soft").into());
        Ok(())
    }
}

impl CommandExecutor for RestartCommand {
    fn name(&self) -> &'static str {
        "restart"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        if matches.subcommand_matches("hard").is_some() {
            return hard::HardCommand.run(matches);
        }
        self.soft()
    }
}

pub mod hard;
