// registry.rs
// Show the configured registry and where plugins are installed
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct RegistryCommand;

impl RegistryCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        let source = crate::source::resolve();
        match &source {
            crate::source::Source::Unset => {
                println!("no registry configured; set one with `setg REGISTRY <dir|github-repo>`");
            }
            crate::source::Source::Local(dir) => {
                println!("registry: {}", dir.display());
            }
            crate::source::Source::GitHub(repo) => {
                println!(
                    "registry: https://github.com/{repo} (asset {})",
                    crate::source::bundle_name()
                );
            }
        }
        println!("plugin dir: {}", crate::registry::install_dir().display());
        Ok(())
    }
}

impl CommandExecutor for RegistryCommand {
    fn name(&self) -> &'static str {
        "registry"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
