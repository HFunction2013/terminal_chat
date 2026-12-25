// ui view switch <VIEW> (#207): activate a non-removed View.
use crate::commands::CommandExecutor;
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct SwitchCommand;

impl SwitchCommand {
    pub fn execute(&self, view: String) -> Result<()> {
        let lib = super::core_lib();
        cli_core_macros::load_core_symbols!(lib, set_current_view, print_content);
        let rows = super::view_rows(lib);
        match rows.iter().find(|v| v.name == view) {
            None => {
                return Err(anyhow!(
                    "{}",
                    crate::tr("std.err.view.unknown").replace("{view}", &view)
                ));
            }
            Some(v) if v.removed => {
                return Err(anyhow!(
                    "{}",
                    crate::tr("std.err.view.removed").replace("{view}", &view)
                ));
            }
            Some(_) => {}
        }
        let res = set_current_view(&view.clone().into());
        if res.code != 0 {
            return Err(anyhow!("{}", res.message.to_string()));
        }
        print_content(&crate::tr("std.prompt.view.switched").replace("{view}", &view).into());
        Ok(())
    }
}

impl CommandExecutor for SwitchCommand {
    fn name(&self) -> &'static str {
        "switch"
    }

    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let view = matches
            .get_one::<String>("view")
            .ok_or_else(|| {
                anyhow!("{}", crate::tr("std.err.misc.missing_argument").replace("{arg}", "view"))
            })?
            .clone();
        self.execute(view)
    }
}
