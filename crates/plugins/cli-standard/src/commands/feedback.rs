// feedback.rs
// Send feedback
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use safer_ffi::prelude::*;

pub struct FeedbackCommand;

impl FeedbackCommand {
    #[allow(unused_variables)]
    pub fn execute(&self, content: Option<String>) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        let content = match content {
            Some(c) if !c.trim().is_empty() => c,
            _ => return Err(anyhow!("{}", crate::tr("std.err.misc.empty_feedback"))),
        };
        let target = crate::connection::read_global("FEEDBACK").map(|v| v.to_string());
        let log_hint = std::env::var("HOME")
            .map(|h| format!("{h}/.terminal_chat/logs/"))
            .unwrap_or_else(|_| "logs/".to_string());
        let report = format!(
            "pid={} os={} arch={} client_version={} server_version=unknown build_info={} plugins=loaded log_dir={} endpoint={} content={}",
            std::process::id(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            env!("CARGO_PKG_VERSION"),
            option_env!("GIT_BRANCH").unwrap_or("unknown"),
            log_hint,
            target.as_deref().unwrap_or("server-only"),
            content
        );
        let path = crate::local::state_dir().join(crate::local::FEEDBACK_FILE);
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        writeln!(f, "{report}")?;
        print_content(&crate::tr("std.prompt.misc.feedback_thanks").into());
        Ok(())
    }
}

impl CommandExecutor for FeedbackCommand {
    fn name(&self) -> &'static str {
        "feedback"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let content = matches.get_one::<String>("content").cloned();
        self.execute(content)
    }
}
