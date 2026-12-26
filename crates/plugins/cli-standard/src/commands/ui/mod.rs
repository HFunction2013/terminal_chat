//! UI layout component commands (#174); available in the TUI and the GUI (`type: [tui, gui]`).

use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use std::sync::Arc;

pub mod component;
pub mod view;

pub struct UiCommand;

impl CommandExecutor for UiCommand {
    fn name(&self) -> &'static str {
        "ui"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        if let Some(sub) = matches.subcommand_matches("view") {
            return view::ViewCommand.run(sub);
        }
        if let Some(sub) = matches.subcommand_matches("component") {
            return component::ComponentCommand.run(sub);
        }
        Ok(())
    }
}

#[allow(dead_code)] // only the generated aggregator uses it
pub fn all_commands() -> Vec<Arc<dyn CommandExecutor>> {
    vec![Arc::new(UiCommand)]
}

/// Update SHOW_SIDEBAR / SHOW_STATUSBAR; `visible=false` removes, true adds.
pub(crate) fn set_component(component: &str, visible: bool) -> Result<()> {
    let key = match component {
        "sidebar" => "SHOW_SIDEBAR",
        "statusbar" => "SHOW_STATUSBAR",
        "notification" => "SHOW_NOTIFICATION",
        other => {
            return Err(anyhow!(
                "unknown UI component `{other}` (expected sidebar|statusbar|notification)"
            ));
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
        "UI component `{component}` {}.",
        if visible { "added" } else { "removed" }
    )));
    Ok(())
}
