// ping.rs
// Measure round-trip latency to the server
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct PingCommand;

impl PingCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        let nonce = format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        let resp: protos::connection::session::StatusResponse = crate::connection::rpc(
            "status",
            &protos::connection::session::StatusRequest { nonce },
        )?;
        let lib = crate::LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        print_content(
            &format!("rtt={}ms {} (server v{})", resp.rtt_ms, resp.message, resp.server_version)
                .into(),
        );
        Ok(())
    }
}

impl CommandExecutor for PingCommand {
    fn name(&self) -> &'static str {
        "ping"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
