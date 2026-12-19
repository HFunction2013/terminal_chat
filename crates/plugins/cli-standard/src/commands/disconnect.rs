// disconnect.rs
// Disconnect from server
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct DisconnectCommand;

impl DisconnectCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        // 断连前先释放本会话持有的远程编辑锁（#177 断连回收的客户端侧）。
        let _ = crate::commands::remote_edit::unlock_all();
        crate::connection::disconnect_now()
    }
}

impl CommandExecutor for DisconnectCommand {
    fn name(&self) -> &'static str {
        "disconnect"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
