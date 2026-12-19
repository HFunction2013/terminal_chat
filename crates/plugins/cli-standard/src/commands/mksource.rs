// mksource.rs
// Write startup commands and the current command list to an rc file.
use crate::commands::CommandExecutor;
use crate::local::read_cmd_history;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct MksourceCommand;

impl MksourceCommand {
    pub fn execute(&self, file: String) -> Result<()> {
        let mut out = String::from("# Initial plugin = cli-standard\n");
        if let Ok(home) = std::env::var("HOME") {
            if let Ok(rc) = std::fs::read_to_string(std::path::Path::new(&home).join(".tcclirc")) {
                for line in rc.lines() {
                    let t = line.trim();
                    if !t.is_empty() && t != "# Initial plugin = cli-standard" {
                        out.push_str(t);
                        out.push('\n');
                    }
                }
            }
        }
        if let Ok(rc) = std::fs::read_to_string(".tcclirc") {
            for line in rc.lines() {
                let t = line.trim();
                if !t.is_empty() && t != "# Initial plugin = cli-standard" {
                    out.push_str(t);
                    out.push('\n');
                }
            }
        }
        for cmd in read_cmd_history() {
            if !cmd.trim().is_empty() && !cmd.starts_with("mksource") && !cmd.starts_with("source")
            {
                out.push_str(&cmd);
                out.push('\n');
            }
        }
        std::fs::write(&file, out)?;
        Ok(())
    }
}

impl CommandExecutor for MksourceCommand {
    fn name(&self) -> &'static str {
        "mksource"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let file = matches
            .get_one::<String>("file")
            .ok_or_else(|| anyhow!("missing argument: file"))?
            .clone();
        self.execute(file)
    }
}
