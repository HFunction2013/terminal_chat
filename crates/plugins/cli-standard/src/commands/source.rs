// source.rs
// Run commands from an rc-syntax file.
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use safer_ffi::prelude::*;

pub struct SourceCommand;

impl SourceCommand {
    pub fn execute(&self, file: String) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content, run_command);
        let text = std::fs::read_to_string(&file)?;
        let mut gate: Option<bool> = None;
        let mut in_block = false;
        let mut block_ok = true;
        for (idx, raw) in text.lines().enumerate() {
            let lineno = idx + 1;
            let line = raw.trim();
            if line.is_empty() || (line.starts_with('#') && !line.starts_with("#If")) {
                continue;
            }
            if let Some(rest) = line.strip_prefix("#If") {
                let mode =
                    rest.trim().strip_prefix("mode=").unwrap_or("").trim().to_ascii_lowercase();
                gate = match mode.as_str() {
                    "tui" | "repl" => Some(true),
                    _ => None,
                };
                continue;
            }
            let mut run: Option<&str> = None;
            if !in_block && line == "{" {
                in_block = true;
                block_ok = gate.take().unwrap_or(true);
                continue;
            }
            if in_block {
                if line == "}" {
                    in_block = false;
                } else if block_ok {
                    run = Some(line);
                }
            } else {
                if !gate.take().unwrap_or(true) {
                    continue;
                }
                run = Some(if line.starts_with('{') && line.ends_with('}') && line.len() >= 2 {
                    line[1..line.len() - 1].trim()
                } else {
                    line
                });
            }
            let Some(line) = run else { continue };
            let words = match shell_words::split(line) {
                Ok(w) if !w.is_empty() => w,
                _ => {
                    print_content(
                        &format!("{file}:{lineno}: {line} (invalid command line)").into(),
                    );
                    continue;
                }
            };
            let argv: safer_ffi::Vec<safer_ffi::String> =
                words.into_iter().map(Into::into).collect::<Vec<_>>().into();
            let r = run_command(&argv);
            if r.code != 0 {
                print_content(&format!("{file}:{lineno}: {line} ({})", r.message).into());
            }
        }
        Ok(())
    }
}

impl CommandExecutor for SourceCommand {
    fn name(&self) -> &'static str {
        "source"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let file = matches
            .get_one::<String>("file")
            .ok_or_else(|| anyhow!("missing argument: file"))?
            .clone();
        self.execute(file)
    }
}
