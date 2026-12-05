// unset/mod.rs
// Unset session variable.
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;

pub struct UnsetCommand;

impl UnsetCommand {
    /// Remove a single session option by key.
    pub fn remove_key(&self, key: &str) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content, remove_session_option);

        let key_for_display = key.to_string();
        let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
            ManuallyDrop::new(TaggedOption::None);
        let _res = remove_session_option(&key.into(), Out::from(&mut buf));
        let val = ManuallyDrop::into_inner(buf);
        if let TaggedOption::Some(_) = val {
            print_content(
                &crate::tr("std.prompt.setting.removed_session")
                    .replace("{key}", &key_for_display)
                    .into(),
            );
        } else {
            print_content(
                &crate::tr("std.err.setting.key_not_found")
                    .replace("{key}", &key_for_display)
                    .into(),
            );
        }
        Ok(())
    }
}

impl CommandExecutor for UnsetCommand {
    fn name(&self) -> &'static str {
        "unset"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        if matches.subcommand_matches("all").is_some() {
            return all::AllCommand.run(matches);
        }
        let key = matches.get_one::<String>("key").cloned().ok_or_else(|| {
            anyhow!("{}", crate::tr("std.err.misc.missing_argument").replace("{arg}", "key"))
        })?;
        self.remove_key(&key)
    }
}

pub mod all;
