// sessions/mod.rs
// Multi-session manager: list current + backgrounded freq sessions.
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use std::sync::Arc;

pub struct SessionsCommand;

impl CommandExecutor for SessionsCommand {
    fn name(&self) -> &'static str {
        "sessions"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        dispatch(matches)
    }
}

pub mod interact;
pub mod kill;
pub mod list;

pub fn all_commands() -> Vec<Arc<dyn CommandExecutor>> {
    vec![
        Arc::new(list::ListCommand),
        Arc::new(interact::InteractCommand),
        Arc::new(kill::KillCommand),
    ]
}

pub fn dispatch(matches: &ArgMatches) -> Result<()> {
    for cmd in all_commands() {
        if let Some(sub_matches) = matches.subcommand_matches(cmd.name()) {
            return cmd.run(sub_matches);
        }
    }
    eprintln!("No matching command found. Use --help for usage information.");
    Ok(())
}

fn print_current(f: &str) {
    let lib = crate::LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, print_content);
    print_content(&crate::tr("std.prompt.session.list_current").replace("{f}", f).into());
}

fn print_main_console() {
    let lib = crate::LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, print_content);
    print_content(&crate::tr("std.prompt.session.main_console").into());
}

fn print_bg(index: usize, f: &str) {
    let lib = crate::LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, print_content);
    print_content(
        &crate::tr("std.prompt.session.list_bg")
            .replace("{i}", &index.to_string())
            .replace("{f}", f)
            .into(),
    );
}
