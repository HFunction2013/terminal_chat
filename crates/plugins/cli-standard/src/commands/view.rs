// view.rs
// View a remote file (read-only, no lock)
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct ViewCommand;

impl ViewCommand {
    /// `path` - remote file to view, required, value_name: PATH
    pub fn execute(&self, path: String) -> Result<()> {
        let content = super::remote_edit::download(&path)?;
        let lib = crate::LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        if crate::views::is_files_view_active() {
            crate::views::set_remote_preview(&path, &content);
            print_content(&crate::tr("std.view.files.preview").replace("{path}", &path).into());
        } else {
            // Read-only viewing without taking a lock (#177).
            print_content(&safer_ffi::String::from(String::from_utf8_lossy(&content).to_string()));
        }
        Ok(())
    }
}

impl CommandExecutor for ViewCommand {
    fn name(&self) -> &'static str {
        "view"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let path = matches
            .get_one::<String>("path")
            .ok_or_else(|| anyhow!("Missing required argument: path"))?
            .clone();
        self.execute(path)
    }
}
