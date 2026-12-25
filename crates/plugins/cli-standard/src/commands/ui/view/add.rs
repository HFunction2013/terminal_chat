// ui view add <VIEW...> (#207): restore removed Views.
use crate::commands::CommandExecutor;
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct AddCommand;

impl AddCommand {
    pub fn execute(&self, views: Vec<String>) -> Result<()> {
        let lib = super::core_lib();
        cli_core_macros::load_core_symbols!(lib, add_view, print_content);
        let rows = super::view_rows(lib);
        for name in &views {
            if !rows.iter().any(|v| &v.name == name) {
                return Err(anyhow!(
                    "{}",
                    crate::tr("std.err.view.unknown").replace("{view}", name)
                ));
            }
        }
        for name in &views {
            let res = add_view(&name.clone().into());
            if res.code != 0 {
                return Err(anyhow!("{}", res.message.to_string()));
            }
            print_content(&crate::tr("std.prompt.view.added").replace("{view}", name).into());
        }
        Ok(())
    }
}

impl CommandExecutor for AddCommand {
    fn name(&self) -> &'static str {
        "add"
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
