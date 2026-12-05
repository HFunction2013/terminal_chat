// interact.rs
// Switch to the target background session.
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct InteractCommand;

impl InteractCommand {
    pub fn execute(&self, session: &str) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);

        if crate::session::current().as_deref() == Some(session) {
            print_content(
                &crate::tr("std.err.session.already_current").replace("{s}", session).into(),
            );
            return Ok(());
        }
        if !crate::session::take_background(session) {
            print_content(&crate::tr("std.err.session.not_found").replace("{s}", session).into());
            return Ok(());
        }
        let resp: protos::frequency::basic::JoinFreqResponse = crate::connection::rpc(
            "join_freq",
            &protos::frequency::basic::JoinFreqRequest {
                freq: session.to_string(),
                password: None,
            },
        )?;
        if resp.status == protos::frequency::basic::FreqStatus::FreqIdle as i32 {
            crate::session::set_current(session);
            print_content(&crate::tr("std.prompt.session.switched").replace("{s}", session).into());
        } else {
            // 恢复失败则放回后台列表，避免会话丢失。
            crate::session::background_current();
            print_content(&resp.message.clone().into());
        }
        Ok(())
    }
}

impl CommandExecutor for InteractCommand {
    fn name(&self) -> &'static str {
        "interact"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let session = matches.get_one::<String>("session").cloned().ok_or_else(|| {
            anyhow!("{}", crate::tr("std.err.misc.missing_argument").replace("{arg}", "session"))
        })?;
        self.execute(&session)
    }
}
