// installed.rs
// List plugins installed on this client
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use prost::Message;

pub struct InstalledCommand;

impl InstalledCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        let mut shown = false;
        let local = crate::registry::installed();
        if local.is_empty() {
            println!("no plugin installed in {}", crate::registry::install_dir().display());
        } else {
            println!("client plugins ({}):", crate::registry::install_dir().display());
            for row in local {
                println!("  {} {}", row.name, row.version);
                shown = true;
            }
        }
        if crate::server_connected() {
            let resp: tcpm_protos::InstalledResponse = crate::decode(&crate::send_request(
                "tcpm_installed",
                &tcpm_protos::InstalledRequest {}.encode_to_vec(),
            )?)?;
            println!("server plugins ({}):", resp.plugin_dir);
            for row in resp.entries {
                println!("  {} {}", row.name, row.version);
                shown = true;
            }
        } else {
            println!("server: not connected");
        }
        let _ = shown;
        Ok(())
    }
}

impl CommandExecutor for InstalledCommand {
    fn name(&self) -> &'static str {
        "installed"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
