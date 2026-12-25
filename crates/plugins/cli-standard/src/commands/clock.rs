// clock.rs
// Toggle the status-bar timestamp format (`setg TIMESTAMP human|raw`).
use crate::LIB;
use crate::commands::CommandExecutor;
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use cli_core_types::GlobalOption;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;

/// The status bar renders the timestamp in the format this option selects (#210).
pub const TIMESTAMP_KEY: &str = "TIMESTAMP";
pub const HUMAN: &str = "human";
pub const RAW: &str = "raw";

pub struct ClockCommand;

impl ClockCommand {
    /// Current `TIMESTAMP` value; `human` unless the option says otherwise.
    fn current(&self) -> String {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, get_global_option);
        let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
            ManuallyDrop::new(TaggedOption::None);
        let _ = get_global_option(&TIMESTAMP_KEY.into(), Out::from(&mut buf));
        match ManuallyDrop::into_inner(buf) {
            TaggedOption::Some(v) => v.to_string(),
            TaggedOption::None => HUMAN.to_string(),
        }
    }

    fn write(&self, value: &str) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, set_global_option, print_content);
        let option = GlobalOption::new(TIMESTAMP_KEY, value);
        let mut echo: ManuallyDrop<GlobalOption> = ManuallyDrop::new(GlobalOption::default());
        let _ = set_global_option(&option, Out::from(&mut echo));
        print_content(&format!("{TIMESTAMP_KEY} => {value}").into());
        Ok(())
    }

    /// `mode` absent means toggle; `human`/`raw` set the format explicitly.
    pub fn execute(&self, mode: Option<String>) -> Result<()> {
        let target = match mode.as_deref().map(str::trim) {
            None | Some("") | Some("toggle") => {
                if self.current().eq_ignore_ascii_case(RAW) {
                    HUMAN.to_string()
                } else {
                    RAW.to_string()
                }
            }
            Some(m) if m.eq_ignore_ascii_case(HUMAN) => HUMAN.to_string(),
            Some(m) if m.eq_ignore_ascii_case(RAW) => RAW.to_string(),
            Some(other) => {
                return Err(anyhow!(
                    "{}",
                    crate::tr("std.err.clock.invalid").replace("{value}", other)
                ));
            }
        };
        self.write(&target)
    }
}

impl CommandExecutor for ClockCommand {
    fn name(&self) -> &'static str {
        "clock"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute(matches.get_one::<String>("mode").cloned())
    }
}
