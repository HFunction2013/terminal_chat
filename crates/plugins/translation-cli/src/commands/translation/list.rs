// list.rs
// List loaded dictionary files and their entry counts
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct ListCommand;

impl ListCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        let snap = crate::dict::snapshot();
        println!("{}", crate::dict::dict_dir().display());
        for (name, count) in &snap.files {
            println!("  {name}: {count} row(s)");
        }
        println!("total: {} row(s) in {} file(s)", snap.total, snap.files.len());
        if let Some(err) = &snap.error {
            eprintln!("warning: {err}");
        }
        Ok(())
    }
}

impl CommandExecutor for ListCommand {
    fn name(&self) -> &'static str {
        "list"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
