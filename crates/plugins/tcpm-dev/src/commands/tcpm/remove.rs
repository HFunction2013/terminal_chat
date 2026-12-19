// remove.rs
// Remove an installed plugin
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use prost::Message;

pub struct RemoveCommand;

impl RemoveCommand {
    /// `name` - Plugin name, required, value_name: NAME
    /// `server` - Remove from the connected server instead of this client
    #[allow(unused_variables)]
    pub fn execute(&self, name: String, server: bool) -> Result<()> {
        if server {
            if !crate::server_connected() {
                anyhow::bail!("`--server` needs an active connection");
            }
            let req = tcpm_protos::RemoveRequest { name: name.clone() };
            let resp: tcpm_protos::RemoveResponse =
                crate::decode(&crate::send_request("tcpm_remove", &req.encode_to_vec())?)?;
            if !resp.success {
                anyhow::bail!("{}", resp.message);
            }
            println!("{}", resp.message);
            return Ok(());
        }
        if crate::registry::remove(&name)? {
            println!("removed {name}; restart the client to unload it");
        } else {
            println!("{name} is not installed in {}", crate::registry::install_dir().display());
        }
        Ok(())
    }
}

impl CommandExecutor for RemoveCommand {
    fn name(&self) -> &'static str {
        "remove"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let name = matches
            .get_one::<String>("name")
            .ok_or_else(|| anyhow!("Missing required argument: name"))?
            .clone();
        let server = matches.get_flag("server");
        self.execute(name, server)
    }
}
