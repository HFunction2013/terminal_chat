// list.rs
// List plugins available from the registry
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

pub struct ListCommand;

impl ListCommand {
    /// `query` - Filter by name, tag or description, value_name: QUERY
    #[allow(unused_variables)]
    pub fn execute(&self, query: Option<String>) -> Result<()> {
        let query = query.unwrap_or_default();
        let rows = match crate::source::resolve() {
            crate::source::Source::Unset => {
                anyhow::bail!(
                    "no registry configured; set one with `setg REGISTRY <dir|github-repo>`"
                )
            }
            crate::source::Source::Local(dir) => crate::registry::list(&dir, &query),
            crate::source::Source::GitHub(repo) => {
                let root = crate::source::ensure_bundle(&repo)?;
                crate::registry::list(&root, &query)
            }
        };
        if rows.is_empty() {
            println!("no plugin matches `{query}`");
            return Ok(());
        }
        for row in rows {
            println!(
                "{} {} ({} bytes, sha256 {})",
                row.name,
                row.version,
                row.size,
                &row.sha256[..row.sha256.len().min(12)]
            );
            if !row.description.is_empty() {
                println!("  {}", row.description);
            }
            if !row.tags.is_empty() {
                println!("  tags: {}", row.tags.join(", "));
            }
        }
        Ok(())
    }
}

impl CommandExecutor for ListCommand {
    fn name(&self) -> &'static str {
        "list"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let query = matches.get_one::<String>("query").cloned();
        self.execute(query)
    }
}
