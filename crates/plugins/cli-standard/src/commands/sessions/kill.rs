// kill.rs
// Close and destroy the target background session.
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct KillCommand;

impl KillCommand {
    pub fn execute(&self, session: &str) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);

        if crate::session::current().as_deref() == Some(session) {
            print_content(
                &crate::tr("std.err.session.cannot_kill_current").replace("{s}", session).into(),
            );
            return Ok(());
        }
        if crate::session::take_background(session) {
            print_content(&crate::tr("std.prompt.session.dropped").replace("{s}", session).into());
        } else {
            print_content(
                &crate::tr("std.err.session.bg_not_found").replace("{s}", session).into(),
            );
        }
        Ok(())
    }
}

impl CommandExecutor for KillCommand {
    fn name(&self) -> &'static str {
        "kill"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let session = matches.get_one::<String>("session").cloned().ok_or_else(|| {
            anyhow!("{}", crate::tr("std.err.misc.missing_argument").replace("{arg}", "session"))
        })?;
        self.execute(&session)
    }
}
