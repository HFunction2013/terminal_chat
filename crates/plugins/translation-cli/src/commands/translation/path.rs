// path.rs
// Print the dictionary directory
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct PathCommand;

impl PathCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        println!("{}", crate::dict::dict_dir().display());
        Ok(())
    }
}

impl CommandExecutor for PathCommand {
    fn name(&self) -> &'static str {
        "path"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
