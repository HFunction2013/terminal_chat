use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct TuiComponentCommand;

impl CommandExecutor for TuiComponentCommand {
    fn name(&self) -> &'static str {
        "component"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        if let Some(sub) = matches.subcommand_matches("remove") {
            return crate::commands::tui::remove::RemoveCommand.run(sub);
        }
        if let Some(sub) = matches.subcommand_matches("add") {
            return crate::commands::tui::add::AddCommand.run(sub);
        }
        Ok(())
    }
}

/// Update SHOW_SIDEBAR / SHOW_STATUSBAR; `visible=false` removes, true adds.
pub(crate) fn set_component(component: &str, visible: bool) -> Result<()> {
    let key = match component {
        "sidebar" => "SHOW_SIDEBAR",
        "statusbar" => "SHOW_STATUSBAR",
        other => {
            return Err(anyhow!("unknown TUI component `{other}` (expected sidebar|statusbar)"));
        }
    };
    let lib = crate::LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, set_global_option, print_content);
    use cli_core_types::global_settings::GlobalOption;
    use safer_ffi::prelude::Out;
    use std::mem::ManuallyDrop;
    let option = GlobalOption::new(key, if visible { "yes" } else { "no" });
    let mut echo: ManuallyDrop<GlobalOption> = ManuallyDrop::new(GlobalOption::default());
    let _ = set_global_option(&option, Out::from(&mut echo));
    print_content(&safer_ffi::String::from(format!(
        "TUI component `{component}` {}.",
        if visible { "added" } else { "removed" }
    )));
    Ok(())
}
