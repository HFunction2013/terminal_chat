// terminate.rs
// Unload a plugin and erase its saved instance (#208)
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct TerminateCommand;

impl TerminateCommand {
    /// `plugin_name` - Plugin to terminate, required, value_name: PLUGIN_NAME
    pub fn execute(&self, plugin_name: String) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(
            lib,
            print_content,
            unregister_plugin,
            saved_instance_clear
        );
        // terminate = unload + 清除该插件的 savedInstance；unload 本身只保留数据。
        let _ = unregister_plugin(&plugin_name.clone().into());
        let _ = saved_instance_clear(&plugin_name.clone().into());
        print_content(
            &crate::tr("std.prompt.plugin.terminated")
                .replace("{plugin_name}", &plugin_name)
                .into(),
        );
        Ok(())
    }
}

impl CommandExecutor for TerminateCommand {
    fn name(&self) -> &'static str {
        "terminate"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let plugin_name = matches
            .get_one::<String>("plugin_name")
            .ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::tr("std.err.misc.missing_argument").replace("{arg}", "plugin_name")
                )
            })?
            .clone();
        self.execute(plugin_name)
    }
}
