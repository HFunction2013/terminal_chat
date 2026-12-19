// update.rs
// Update
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use safer_ffi::prelude::*;

pub struct UpdateCommand;

impl UpdateCommand {
    #[allow(unused_variables)]
    pub fn execute(
        &self,
        plugin: String,
        registry: Option<String>,
        reload: bool,
        force: bool,
        channel: String,
    ) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        let channel = channel.to_ascii_lowercase();
        if !matches!(channel.as_str(), "stable" | "beta" | "nightly") {
            return Err(anyhow!(
                "unknown update channel `{channel}` (available: stable, beta, nightly)"
            ));
        }
        // `core` / `cli-core` / `srv-core` target the host program itself (#182).
        if matches!(plugin.as_str(), "core" | "cli-core" | "srv-core" | "standard") {
            print_content(&safer_ffi::String::from(format!(
                "host target `{plugin}`: current version {}, channel {} (available channels: stable, beta, nightly)",
                env!("CARGO_PKG_VERSION"),
                channel
            )));
            return Ok(());
        }
        let reg =
            registry.or_else(|| crate::connection::read_global("REGISTRY").map(|v| v.to_string()));
        let Some(reg) = reg.filter(|r| !r.trim().is_empty()) else {
            print_content(&crate::tr("std.err.plugin.registry_disabled").into());
            return Ok(());
        };
        let _ = (reload, force);
        let path = std::path::Path::new(&reg).join(&plugin);
        print_content(&safer_ffi::String::from(if path.exists() {
            format!("update available for `{plugin}` in channel `{channel}` at {}", path.display())
        } else {
            format!("no update found for `{plugin}` in channel `{channel}` (registry: {reg})")
        }));
        Ok(())
    }
}

impl CommandExecutor for UpdateCommand {
    fn name(&self) -> &'static str {
        "update"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let plugin = matches
            .get_one::<String>("plugin")
            .ok_or_else(|| {
                anyhow!("{}", crate::tr("std.err.misc.missing_argument").replace("{arg}", "plugin"))
            })?
            .clone();
        let registry = matches.get_one::<String>("registry").cloned();
        let reload = matches.get_flag("reload");
        let force = matches.get_flag("force");
        let channel =
            matches.get_one::<String>("channel").cloned().unwrap_or_else(|| "stable".to_string());
        self.execute(plugin, registry, reload, force, channel)
    }
}
