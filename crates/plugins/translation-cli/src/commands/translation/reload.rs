// reload.rs
// Reload dictionaries from disk and override built-in text
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct ReloadCommand;

impl ReloadCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        let snap = crate::dict::reload();
        println!("total: {} row(s) in {} file(s)", snap.total, snap.files.len());
        if let Some(err) = &snap.error {
            eprintln!("warning: {err}");
        }
        Ok(())
    }
}

impl CommandExecutor for ReloadCommand {
    fn name(&self) -> &'static str {
        "reload"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
