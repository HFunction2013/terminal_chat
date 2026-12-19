// publish.rs
// Upload a plugin library into the server registry
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use prost::Message;

pub struct PublishCommand;

impl PublishCommand {
    /// `file` - Local plugin library (.so/.dylib/.dll), required, value_name: FILE
    /// `name` - Plugin name, required, value_name: NAME
    /// `version` - Plugin version, required, value_name: VERSION
    /// `dylib` - Library file name inside the registry (defaults to the file name), value_name: DYLIB
    /// `description` - Free-form description, value_name: TEXT
    /// `tag` - Tags, repeatable, value_name: TAG
    #[allow(unused_variables)]
    pub fn execute(
        &self,
        file: String,
        name: String,
        version: String,
        dylib: Option<String>,
        description: Option<String>,
        tag: Vec<String>,
    ) -> Result<()> {
        let path = std::path::PathBuf::from(&file);
        let (manifest, bytes, sha256) = crate::registry::manifest_for(
            &path,
            &name,
            &version,
            &dylib.unwrap_or_default(),
            &description.unwrap_or_default(),
            &tag,
        )?;
        if !crate::server_connected() {
            anyhow::bail!("publishing needs an active connection to a server running tcpm-srv");
        }

        const CHUNK: usize = 256 * 1024;
        let total = bytes.len();
        let mut offset = 0;
        let mut last: Option<tcpm_dev_protos::PublishResponse> = None;
        while offset < total || (total == 0 && offset == 0) {
            let end = (offset + CHUNK).min(total);
            let last_chunk = end >= total;
            let req = tcpm_dev_protos::PublishRequest {
                entry: Some(tcpm_protos::RegistryEntry {
                    name: manifest.name.clone(),
                    version: manifest.version.clone(),
                    description: manifest.description.clone(),
                    author: manifest.author.clone(),
                    license: manifest.license.clone(),
                    homepage: manifest.homepage.clone(),
                    dylib: manifest.dylib.clone(),
                    sha256: sha256.clone(),
                    size: total as u64,
                    tags: manifest.tags.clone(),
                    installed: false,
                }),
                chunk: bytes[offset..end].to_vec(),
                last: last_chunk,
            };
            let resp: tcpm_dev_protos::PublishResponse =
                crate::decode(&crate::send_request("tcpm_publish", &req.encode_to_vec())?)?;
            if !resp.success {
                anyhow::bail!("{}", resp.message);
            }
            last = Some(resp);
            if last_chunk {
                break;
            }
            offset = end;
        }
        match last {
            Some(resp) => println!("{}", resp.message),
            None => println!("nothing to publish"),
        }
        Ok(())
    }
}

impl CommandExecutor for PublishCommand {
    fn name(&self) -> &'static str {
        "publish"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let file = matches
            .get_one::<String>("file")
            .ok_or_else(|| anyhow!("Missing required argument: file"))?
            .clone();
        let name = matches
            .get_one::<String>("name")
            .ok_or_else(|| anyhow!("Missing required argument: name"))?
            .clone();
        let version = matches
            .get_one::<String>("version")
            .ok_or_else(|| anyhow!("Missing required argument: version"))?
            .clone();
        let dylib = matches.get_one::<String>("dylib").cloned();
        let description = matches.get_one::<String>("description").cloned();
        let tag = matches
            .get_many::<String>("tag")
            .unwrap_or_default()
            .map(|s| s.clone())
            .collect::<Vec<_>>();
        self.execute(file, name, version, dylib, description, tag)
    }
}
