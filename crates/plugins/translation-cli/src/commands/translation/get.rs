// get.rs
// Print every translation stored for a key
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct GetCommand;

impl GetCommand {
    /// `key` - Message key, for example cli.msg.help, required, value_name: KEY
    #[allow(unused_variables)]
    pub fn execute(&self, key: String) -> Result<()> {
        let hits = crate::dict::find(&key);
        if hits.is_empty() {
            eprintln!("no user translation for `{key}`");
            return Ok(());
        }
        for row in hits {
            println!("key: {}", row.key);
            println!("  en: {}", row.en);
            println!("  zh: {}", row.zh);
            println!("  zh_tw: {}", row.zh_tw);
            println!("  ja: {}", row.ja);
        }
        Ok(())
    }
}

impl CommandExecutor for GetCommand {
    fn name(&self) -> &'static str {
        "get"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let key = matches
            .get_one::<String>("key")
            .ok_or_else(|| anyhow!("Missing required argument: key"))?
            .clone();
        self.execute(key)
    }
}
