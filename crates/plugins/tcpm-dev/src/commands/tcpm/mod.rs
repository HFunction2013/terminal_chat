use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use std::sync::Arc;
pub struct TcpmCommand;

impl CommandExecutor for TcpmCommand {
    fn name(&self) -> &'static str {
        "tcpm"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        dispatch(matches)
    }
}

pub mod install;
pub mod installed;
pub mod list;
pub mod publish;
pub mod registry;
pub mod remove;

pub fn all_commands() -> Vec<Arc<dyn CommandExecutor>> {
    vec![
        Arc::new(registry::RegistryCommand),
        Arc::new(list::ListCommand),
        Arc::new(installed::InstalledCommand),
        Arc::new(install::InstallCommand),
        Arc::new(remove::RemoveCommand),
        Arc::new(publish::PublishCommand),
    ]
}

pub fn dispatch(matches: &ArgMatches) -> Result<()> {
    for cmd in all_commands() {
        if let Some(sub_matches) = matches.subcommand_matches(cmd.name()) {
            return cmd.run(sub_matches);
        }
    }
    eprintln!("No matching command found. Use --help for usage information.");
    Ok(())
}
