use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct RemoveCommand;

impl CommandExecutor for RemoveCommand {
    fn name(&self) -> &'static str {
        "remove"
    }
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let c = matches.get_one::<String>("component").cloned().unwrap_or_default();
        crate::commands::tui::component::set_component(&c, false)
    }
}
