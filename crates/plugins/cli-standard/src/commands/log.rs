// log.rs
// Toggle client-side logging and pick how much it records.
use crate::LIB;
use crate::commands::CommandExecutor;
use crate::local::{LogLevel, append_log_at, now_secs, set_logging_level};
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use safer_ffi::prelude::*;

pub struct LogCommand;

impl LogCommand {
    /// `on` / `off` toggle the switch; `error|info|verbose|silly` set the
    /// level *and* turn logging on, so a single word is enough to start.
    #[allow(unused_variables)]
    pub fn execute(&self, operation: Option<String>) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        let op = operation.unwrap_or_else(|| "on".to_string());
        match op.as_str() {
            "on" => {
                std::fs::write(crate::local::state_dir().join(crate::local::LOGGING_FILE), "on")
                    .ok();
                print_content(&crate::tr("std.prompt.misc.logs_opened").into());
            }
            "off" => {
                std::fs::write(crate::local::state_dir().join(crate::local::LOGGING_FILE), "off")
                    .ok();
                print_content(&crate::tr("std.prompt.misc.logs_closed").into());
            }
            other => {
                let Some(level) = LogLevel::parse(other) else {
                    return Err(anyhow!(
                        "{}",
                        crate::tr("std.err.misc.invalid_log_level").replace("{op}", other)
                    ));
                };
                set_logging_level(level);
                std::fs::write(crate::local::state_dir().join(crate::local::LOGGING_FILE), "on")
                    .ok();
                append_log_at(
                    LogLevel::Error,
                    &format!("[{}] log level set to {}", now_secs(), level.as_str()),
                );
                print_content(
                    &crate::tr("std.prompt.misc.log_level_set")
                        .replace("{level}", level.as_str())
                        .into(),
                );
            }
        }
        Ok(())
    }
}

impl CommandExecutor for LogCommand {
    fn name(&self) -> &'static str {
        "log"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let operation = matches.get_one::<String>("operation").cloned();
        self.execute(operation)
    }
}
