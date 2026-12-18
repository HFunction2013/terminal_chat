//! tcmd: cross-platform development entrypoint for terminal_chat.
//!
//! `scripts/tcmd.sh`, `scripts/tcmd.bat` and `scripts/tcmd.ps1` are thin
//! wrappers around this binary. It dispatches the tester workflows
//! (`test` / `server` / `client` / `issue`) and scaffolds new plugins with
//! `plugin new`.

mod scaffold;

use anyhow::{Context, Result, bail};
use clap::{Arg, ArgAction, ArgMatches, Command};
use std::process::Command as ProcCommand;

fn extra_arg() -> Arg {
    Arg::new("extra").trailing_var_arg(true).allow_hyphen_values(true).num_args(0..)
}

fn build_cli() -> Command {
    Command::new("tcmd")
        .about("Development dispatcher for terminal_chat (scripts/tcmd.*)")
        .subcommand(
            Command::new("test")
                .about("Start the server, then open N auto-connected clients")
                .arg(extra_arg()),
        )
        .subcommand(
            Command::new("server").about("Launch the server in the foreground").arg(extra_arg()),
        )
        .subcommand(
            Command::new("client")
                .about("Open N clients against a running server")
                .arg(extra_arg()),
        )
        .subcommand(
            Command::new("issue").about("Run the per-issue regression suite").arg(extra_arg()),
        )
        .subcommand(
            Command::new("plugin").about("Plugin scaffolding").subcommand(
                Command::new("new")
                    .about("Create a new plugin crate under crates/plugins/")
                    .arg(
                        Arg::new("plugin-name")
                            .required(true)
                            .help("Plugin directory and crate name"),
                    )
                    .arg(
                        Arg::new("namespace-name")
                            .help("Command namespace (defaults to the plugin name)"),
                    )
                    .arg(
                        Arg::new("cli")
                            .long("cli")
                            .action(ArgAction::SetTrue)
                            .conflicts_with("srv")
                            .help("Generate a client plugin"),
                    )
                    .arg(
                        Arg::new("srv")
                            .long("srv")
                            .action(ArgAction::SetTrue)
                            .conflicts_with("cli")
                            .help("Generate a server plugin"),
                    ),
            ),
        )
}

fn extra_values(m: &ArgMatches) -> Vec<String> {
    m.get_many::<String>("extra").map(|v| v.cloned().collect()).unwrap_or_default()
}

/// Forward a tester subcommand plus its trailing arguments to `cargo run -p tester`.
fn run_tester(sub: &str, args: &[String]) -> Result<()> {
    let status = ProcCommand::new("cargo")
        .arg("run")
        .arg("--quiet")
        .arg("-p")
        .arg("tester")
        .arg("--")
        .arg(sub)
        .args(args)
        .status()
        .with_context(|| format!("failed to launch `cargo run -p tester -- {sub}`"))?;
    if !status.success() {
        bail!("tester {sub} exited with status {status}");
    }
    Ok(())
}

fn main() -> Result<()> {
    let matches = build_cli().get_matches();
    match matches.subcommand() {
        Some((sub @ ("test" | "server" | "client" | "issue"), m)) => {
            run_tester(sub, &extra_values(m))
        }
        Some(("plugin", m)) => match m.subcommand() {
            Some(("new", new)) => {
                let name = new.get_one::<String>("plugin-name").expect("required argument");
                let namespace = new
                    .get_one::<String>("namespace-name")
                    .cloned()
                    .unwrap_or_else(|| name.clone());
                let kind = if new.get_flag("srv") {
                    scaffold::Kind::Srv
                } else if new.get_flag("cli") {
                    scaffold::Kind::Cli
                } else {
                    bail!("specify --cli or --srv");
                };
                let root = scaffold::workspace_root()?;
                let created = scaffold::create_plugin(&root, name, &namespace, kind)?;
                println!("created {} plugin at {}", kind.label(), created.display());
                Ok(())
            }
            _ => {
                let mut cmd = build_cli();
                if let Some(sub) = cmd.find_subcommand_mut("plugin") {
                    sub.print_help()?;
                }
                Ok(())
            }
        },
        _ => {
            build_cli().print_help()?;
            Ok(())
        }
    }
}
