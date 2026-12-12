// status.rs
// Set your presence (away / busy / online)
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct StatusCommand;

impl StatusCommand {
    #[allow(unused_variables)]
    pub fn execute(&self, status: Option<String>) -> Result<()> {
        let status = status.unwrap_or_else(|| "away".to_string());
        let p = match status.as_str() {
            "away" => protos::connection::session::PresenceStatus::PresenceAway as i32,
            "busy" => protos::connection::session::PresenceStatus::PresenceBusy as i32,
            // 关闭 away：off / online / available 均恢复在线。
            "off" | "online" | "available" => {
                protos::connection::session::PresenceStatus::PresenceOnline as i32
            }
            _ => {
                return Err(anyhow!(
                    "{}",
                    crate::tr("std.err.misc.invalid_status").replace("{status}", &status)
                ));
            }
        };
        let resp: protos::connection::session::SetPresenceResponse = crate::connection::rpc(
            "set_presence",
            &protos::connection::session::SetPresenceRequest { status: p },
        )?;
        let lib = crate::LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        print_content(&resp.message.clone().into());
        Ok(())
    }
}

impl CommandExecutor for StatusCommand {
    fn name(&self) -> &'static str {
        "status"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let status = matches.get_one::<String>("status").cloned();
        self.execute(status)
    }
}
