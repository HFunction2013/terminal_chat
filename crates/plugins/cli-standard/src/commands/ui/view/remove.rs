// ui view remove <VIEW...> (#207): hide Views but keep their registrations.
use crate::commands::CommandExecutor;
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct RemoveCommand;

impl RemoveCommand {
    pub fn execute(&self, views: Vec<String>) -> Result<()> {
        let lib = super::core_lib();
        cli_core_macros::load_core_symbols!(lib, remove_view, print_content);
        let rows = super::view_rows(lib);
        for name in &views {
            if !rows.iter().any(|v| &v.name == name) {
                return Err(anyhow!(
                    "{}",
                    crate::tr("std.err.view.unknown").replace("{view}", name)
                ));
            }
            if name == "main" {
                return Err(anyhow!("{}", crate::tr("std.err.view.main_locked")));
            }
        }
        for name in &views {
            let res = remove_view(&name.clone().into());
            if res.code != 0 {
                return Err(anyhow!("{}", res.message.to_string()));
            }
            print_content(&crate::tr("std.prompt.view.removed").replace("{view}", name).into());
        }
        Ok(())
    }
}

impl CommandExecutor for RemoveCommand {
    fn name(&self) -> &'static str {
        "remove"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let views: Vec<String> = matches
            .get_many::<String>("view")
            .map(|vals| vals.cloned().collect())
            .unwrap_or_default();
        if views.is_empty() {
            return Err(anyhow!(
                "{}",
                crate::tr("std.err.misc.missing_argument").replace("{arg}", "view")
            ));
        }
        self.execute(views)
    }
}
