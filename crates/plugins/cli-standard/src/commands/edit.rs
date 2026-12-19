// edit.rs
// Edit a remote file (takes an exclusive lock)
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct EditCommand;

impl EditCommand {
    /// `path` - remote file to edit, required, value_name: PATH
    pub fn execute(&self, path: String) -> Result<()> {
        let lib = crate::LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);

        super::remote_edit::lock(&path)?;
        // 取锁成功后，无论编辑/上传是否失败都要把锁放掉。
        let result = (|| -> Result<()> {
            let original = super::remote_edit::download(&path)?;
            let staging = super::remote_edit::staging_path(&path);
            std::fs::write(&staging, &original)
                .map_err(|e| anyhow!("cannot write `{}`: {e}", staging.display()))?;

            let editor = super::editor::EditorCommand::choose_editor()
                .ok_or_else(|| anyhow!("{}", crate::tr("std.prompt.fs.no_editor")))?;
            let status = std::process::Command::new(&editor)
                .arg(&staging)
                .status()
                .map_err(|e| anyhow!("cannot start `{editor}`: {e}"))?;
            if !status.success() {
                return Err(anyhow!("editor `{editor}` exited with {status}"));
            }

            let edited = std::fs::read(&staging)
                .map_err(|e| anyhow!("cannot read `{}`: {e}", staging.display()))?;
            if edited == original {
                print_content(&crate::tr("std.prompt.fs.unchanged").into());
            } else {
                super::remote_edit::upload(&path, &edited)?;
                print_content(
                    &crate::tr("std.prompt.fs.edit_uploaded")
                        .replace("{path}", &path)
                        .replace("{count}", &edited.len().to_string())
                        .into(),
                );
            }
            let _ = std::fs::remove_file(&staging);
            Ok(())
        })();

        if let Err(e) = super::remote_edit::unlock(&path) {
            print_content(&format!("[!] {e}").into());
        }
        result
    }
}

impl CommandExecutor for EditCommand {
    fn name(&self) -> &'static str {
        "edit"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let path = matches
            .get_one::<String>("path")
            .ok_or_else(|| anyhow!("Missing required argument: path"))?
            .clone();
        self.execute(path)
    }
}
