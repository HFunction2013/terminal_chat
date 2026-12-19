// install.rs
// Install a plugin from the registry
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use prost::Message;

pub struct InstallCommand;

impl InstallCommand {
    /// `name` - Plugin name, required, value_name: NAME
    /// `version` - Version to install (defaults to the newest), value_name: VERSION
    /// `server` - Install into the connected server instead of this client
    #[allow(unused_variables)]
    pub fn execute(&self, name: String, version: Option<String>, server: bool) -> Result<()> {
        let version = version.unwrap_or_default();
        if server {
            if !crate::server_connected() {
                anyhow::bail!("`--server` needs an active connection");
            }
            let req = tcpm_protos::InstallRequest { name: name.clone(), version: version.clone() };
            let resp: tcpm_protos::InstallResponse =
                crate::decode(&crate::send_request("tcpm_install", &req.encode_to_vec())?)?;
            if !resp.success {
                anyhow::bail!("{}", resp.message);
            }
            println!("{}", resp.message);
            return Ok(());
        }

        let root = match crate::source::resolve() {
            crate::source::Source::Unset => {
                if crate::server_connected() {
                    let req = tcpm_protos::InstallRequest {
                        name: name.clone(),
                        version: version.clone(),
                    };
                    let resp: tcpm_protos::InstallResponse =
                        crate::decode(&crate::send_request("tcpm_install", &req.encode_to_vec())?)?;
                    if !resp.success {
                        anyhow::bail!("{}", resp.message);
                    }
                    println!("{}", resp.message);
                    return Ok(());
                }
                anyhow::bail!(
                    "no registry configured; set one with `setg REGISTRY <dir|github-repo>`"
                )
            }
            crate::source::Source::Local(dir) => dir,
            crate::source::Source::GitHub(repo) => crate::source::ensure_bundle(&repo)?,
        };
        let row = crate::registry::install(&root, &name, &version)?;
        println!(
            "installed {} {} into {}",
            row.name,
            row.version,
            crate::registry::install_dir().join(&name).display()
        );
        println!("restart the client (or run `load`) to activate it");
        Ok(())
    }
}

impl CommandExecutor for InstallCommand {
    fn name(&self) -> &'static str {
        "install"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let name = matches
            .get_one::<String>("name")
            .ok_or_else(|| anyhow!("Missing required argument: name"))?
            .clone();
        let version = matches.get_one::<String>("version").cloned();
        let server = matches.get_flag("server");
        self.execute(name, version, server)
    }
}
