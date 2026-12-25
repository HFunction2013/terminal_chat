// ui view list [--removed|--active|--added] (#207).
use crate::commands::CommandExecutor;
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct ListCommand;

impl ListCommand {
    pub fn execute(&self, removed: bool, active: bool, added: bool) -> Result<()> {
        let filters = usize::from(removed) + usize::from(active) + usize::from(added);
        if filters > 1 {
            return Err(anyhow!("{}", crate::tr("std.err.view.filter_conflict")));
        }
        let lib = super::core_lib();
        cli_core_macros::load_core_symbols!(lib, print_content);
        for v in super::view_rows(lib) {
            if removed && !v.removed {
                continue;
            }
            if active && v.removed {
                continue;
            }
            if added && !v.added {
                continue;
            }
            // current marker: centered dot; non-removed marker: `*`; removed: `-`.
            let dot = if v.current { "·" } else { " " };
            let mark = if v.removed { "-" } else { "*" };
            print_content(&safer_ffi::String::from(format!("{dot} {mark} {}", v.name)));
        }
        Ok(())
    }
}

impl CommandExecutor for ListCommand {
    fn name(&self) -> &'static str {
        "list"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let removed = matches.get_flag("removed");
        let active = matches.get_flag("active");
        let added = matches.get_flag("added");
        self.execute(removed, active, added)
    }
}
