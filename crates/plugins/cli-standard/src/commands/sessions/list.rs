// list.rs
// List all running sessions.
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::Result;
use clap::ArgMatches;

pub struct ListCommand;

impl ListCommand {
    pub fn execute(&self) -> Result<()> {
        let (cur, bg) = crate::session::all();
        match &cur {
            Some(f) => {
                crate::commands::sessions::print_current(f);
            }
            None => {
                crate::commands::sessions::print_main_console();
            }
        }
        for (i, f) in bg.iter().enumerate() {
            crate::commands::sessions::print_bg(i + 1, f);
        }
        Ok(())
    }
}

impl CommandExecutor for ListCommand {
    fn name(&self) -> &'static str {
        "list"
    }

    fn run(&self, _matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
