// options.rs
// Show registered set/setg options with current value, owner and description.
use crate::LIB;
use crate::commands::CommandExecutor;
use anyhow::Result;
use clap::ArgMatches;
use cli_core_types::GlobalOption;
use safer_ffi::prelude::*;
use std::collections::HashMap;
use std::mem::ManuallyDrop;

pub struct OptionsCommand;

impl OptionsCommand {
    #[allow(unused_variables)]
    pub fn execute(&self) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(
            lib,
            print_content,
            get_registered_options_detailed,
            get_all_options,
            get_all_session_options
        );

        // Registered options: `key|owner|description` rows.
        let mut det_buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = get_registered_options_detailed(Out::from(&mut det_buf));
        let detailed = ManuallyDrop::into_inner(det_buf);

        // Current values: session options override global ones.
        let mut global: HashMap<String, String> = HashMap::new();
        let mut gbuf: ManuallyDrop<safer_ffi::vec::Vec<GlobalOption>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = get_all_options(Out::from(&mut gbuf));
        for o in ManuallyDrop::into_inner(gbuf).iter() {
            global.insert(o.key.to_string(), o.value.to_string());
        }

        let mut session: HashMap<String, String> = HashMap::new();
        let mut sbuf: ManuallyDrop<safer_ffi::vec::Vec<GlobalOption>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = get_all_session_options(Out::from(&mut sbuf));
        for o in ManuallyDrop::into_inner(sbuf).iter() {
            session.insert(o.key.to_string(), o.value.to_string());
        }

        print_content(&crate::tr("std.prompt.setting.registered_options").into());
        for row in detailed.iter() {
            let mut parts = row.split('|');
            let key = parts.next().unwrap_or_default();
            let owner = parts.next().unwrap_or_default();
            let description = parts.next().unwrap_or_default();
            let effective = session.get(key).or(global.get(key)).map(String::as_str).unwrap_or("-");
            let owner_label = if owner.is_empty() { "builtin" } else { owner };
            let desc_label = if description.is_empty() { "-" } else { description };
            print_content(&format!("  {key} = {effective}  [{owner_label}] {desc_label}").into());
        }
        Ok(())
    }
}

impl CommandExecutor for OptionsCommand {
    fn name(&self) -> &'static str {
        "options"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        self.execute()
    }
}
