// notifications.rs
// Poll and show pending notifications (message/call/mute/kick/ban ...)
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;

pub struct NotificationsCommand;

impl NotificationsCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        // 轮询场景：未连接 / 未设 USERNAME 时静默，不打扰 REPL。
        let resp: protos::frequency::notification::NotificationsResponse =
            match crate::connection::rpc(
                "notifications",
                &protos::frequency::notification::NotificationsRequest {},
            ) {
                Ok(r) => r,
                Err(_) => return Ok(()),
            };
        if resp.items.is_empty() {
            return Ok(());
        }
        // `setg QUIET on` 时静音全部通知。
        let lib = crate::LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, notify_static, get_global_option);
        let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
            ManuallyDrop::new(TaggedOption::None);
        let _res = get_global_option(&"QUIET".into(), Out::from(&mut buf));
        let val = ManuallyDrop::into_inner(buf);
        if let TaggedOption::Some(v) = val {
            let q = v.to_string().to_lowercase();
            if matches!(q.as_str(), "on" | "true" | "1" | "yes") {
                return Ok(());
            }
        }
        for it in &resp.items {
            let _ = notify_static(&format!("[{}] {}", it.kind, it.text).into());
        }
        Ok(())
    }
}

impl CommandExecutor for NotificationsCommand {
    fn name(&self) -> &'static str {
        "notifications"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
