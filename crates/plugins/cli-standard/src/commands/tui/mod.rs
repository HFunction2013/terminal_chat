//! TUI layout component commands (#174).

use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use std::sync::Arc;

pub mod add;
pub mod component;
pub mod remove;

pub struct TuiCommand;

impl CommandExecutor for TuiCommand {
    fn name(&self) -> &'static str {
        "tui"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        if let Some(sub) = matches.subcommand_matches("component") {
            return component::TuiComponentCommand.run(sub);
        }
        Ok(())
    }
}

pub fn all_commands() -> Vec<Arc<dyn CommandExecutor>> {
    vec![
        Arc::new(TuiCommand),
        Arc::new(component::TuiComponentCommand),
        Arc::new(remove::RemoveCommand),
        Arc::new(add::AddCommand),
    ]
}
