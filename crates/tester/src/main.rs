//! tester: local development helper for launching terminal_chat server/client instances.
//!
//! Subcommands:
//! - `test`: start the server in the background, wait for the port, then open
//!   `--count` client windows (default 2), each launched with `--auto-connect`.
//! - `server`: launch the server in the foreground.
//! - `client`: open `--count` client windows; assumes the server is already running.
//! - `issue`: run the per-issue regression suite. Scenarios that need a server
//!   and a client at the same time are driven here; the rest are pinned by
//!   in-crate unit tests or source contracts.
//!
//! The workspace is built once via `cargo build --workspace`, then host
//! instances are launched straight from `target/debug`. This crate is a
//! dev-only tool and is not shipped in the release archives.

mod issue;

use anyhow::{Context, Result, anyhow};
use clap::{Arg, ArgMatches, Command};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command as ProcCommand;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Default server port, matching the client seed and the server default.
const DEFAULT_PORT: u16 = 50051;

fn build_cli() -> Command {
    Command::new("tester")
        .about("Local dev helper to launch terminal_chat server/client instances")
        .subcommand(
            Command::new("test")
                .about("Start the server, then open N auto-connected client windows")
                .arg(
                    Arg::new("count")
                        .long("count")
                        .value_name("N")
                        .default_value("2")
                        .value_parser(clap::value_parser!(u32)),
                )
                .arg(Arg::new("tui").long("tui").help("Launch clients in the full-screen TUI"))
                .arg(extra_arg()),
        )
        .subcommand(
            Command::new("server").about("Launch the server in the foreground").arg(extra_arg()),
        )
        .subcommand(
            Command::new("client")
                .about("Open N client windows; assumes the server is already running")
                .arg(
                    Arg::new("count")
                        .long("count")
                        .value_name("N")
                        .default_value("1")
                        .value_parser(clap::value_parser!(u32)),
                )
                .arg(Arg::new("tui").long("tui").help("Launch clients in the full-screen TUI"))
                .arg(extra_arg()),
        )
        .subcommand(
            Command::new("issue")
                .about("Run the per-issue regression suite")
                .subcommand(Command::new("list").about("Print every issue scenario"))
                .subcommand(
                    Command::new("run")
                        .about("Execute issue scenarios (all of them when no id is given)")
                        .arg(
                            Arg::new("ids")
                                .value_name("ISSUE")
                                .num_args(0..)
                                .value_parser(clap::value_parser!(u32)),
                        )
                        .arg(
                            Arg::new("no_build")
                                .long("no-build")
                                .action(clap::ArgAction::SetTrue)
                                .help("Skip the workspace build before running"),
                        )
                        .arg(
                            Arg::new("keep_going")
                                .long("keep-going")
                                .short('k')
                                .action(clap::ArgAction::SetTrue)
                                .help("Keep running after a failure instead of stopping"),
                        ),
                ),
        )
}

/// Trailing catch-all for arguments forwarded verbatim to the launched program.
fn extra_arg() -> Arg {
    Arg::new("extra").trailing_var_arg(true).allow_hyphen_values(true).num_args(0..)
}

/// Collect the trailing forwarded arguments as strings.
fn extra_values(m: &ArgMatches) -> Vec<String> {
    m.get_many::<String>("extra").map(|v| v.cloned().collect()).unwrap_or_default()
}

/// Resolve a debug-profile host binary built under `<workspace>/target/debug`.
fn debug_bin(name: &str) -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("tester crate sits two levels under the workspace root");
    workspace_root
        .join("target")
        .join("debug")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// Build the argv for one client window, launching the built `cli` binary directly.
fn client_argv(tui: bool, extra: &[String]) -> Vec<String> {
    let mut argv = vec![debug_bin("tccli").to_string_lossy().into_owned()];
    if tui {
        argv.push("--tui".to_string());
    }
    argv.push("--auto-connect".to_string());
    argv.extend(extra.iter().cloned());
    argv
}

/// Build the whole workspace once before launching any instance.
///
/// The host crates (`cli`, `srv`) only link the `*-core-types` declarations;
/// the core implementation and standard plugin cdylibs are dlopen'd at runtime
/// and are outside a host crate's own cargo build graph, so a plain host run
/// would leave stale dylibs in `target/debug`. A full
/// `cargo build --workspace` brings every host and runtime-loaded cdylib up to
/// date first. Aborts the launch when the build fails.
fn build_workspace() -> Result<()> {
    eprintln!(
        "[tester] building workspace (`cargo build --workspace --exclude tester --exclude tcmd`)…"
    );
    // Never rebuild the running dev tools themselves: on Windows their .exe
    // files are locked and cargo fails with access denied (os error 5).
    let status = ProcCommand::new("cargo")
        .arg("build")
        .arg("--workspace")
        .arg("--exclude")
        .arg("tester")
        .arg("--exclude")
        .arg("tcmd")
        .status()
        .context("failed to build workspace")?;
    if !status.success() {
        anyhow::bail!("workspace build exited with status {status}");
    }
    Ok(())
}

fn main() -> Result<()> {
    let matches = build_cli().get_matches();
    match matches.subcommand() {
        Some(("test", sub)) => run_test(sub),
        Some(("server", sub)) => run_server(sub),
        Some(("client", sub)) => run_client(sub),
        Some(("issue", sub)) => match sub.subcommand() {
            Some(("list", _)) => issue::list(),
            Some(("run", run)) => {
                let ids: Vec<u32> =
                    run.get_many::<u32>("ids").map(|v| v.copied().collect()).unwrap_or_default();
                let skip_build = run.get_flag("no_build");
                let keep_going = run.get_flag("keep_going");
                issue::run(&ids, skip_build, keep_going)
            }
            _ => {
                let mut cmd = build_cli();
                if let Some(sub) = cmd.find_subcommand_mut("issue") {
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

fn run_test(m: &ArgMatches) -> Result<()> {
    let count = m.get_one::<u32>("count").copied().unwrap_or(2);
    let tui = m.contains_id("tui");
    let extra = extra_values(m);
    build_workspace()?;

    eprintln!("[tester] starting server (target/debug/tcsrv)…");
    let mut server =
        ProcCommand::new(debug_bin("tcsrv")).spawn().context("failed to spawn server")?;

    wait_port(DEFAULT_PORT, Duration::from_secs(20))?;
    eprintln!("[tester] server is up; opening {count} client window(s)…");

    for _ in 0..count {
        open_window(&client_argv(tui, &extra))?;
    }

    wait_for_interrupt();
    let _ = server.kill();
    let _ = server.wait();
    Ok(())
}

fn run_server(m: &ArgMatches) -> Result<()> {
    let extra = extra_values(m);
    build_workspace()?;
    let status = ProcCommand::new(debug_bin("tcsrv"))
        .args(extra)
        .status()
        .context("failed to run server")?;
    if !status.success() {
        anyhow::bail!("server exited with status {status}");
    }
    Ok(())
}

fn run_client(m: &ArgMatches) -> Result<()> {
    let count = m.get_one::<u32>("count").copied().unwrap_or(1);
    let tui = m.contains_id("tui");
    let extra = extra_values(m);
    build_workspace()?;
    for _ in 0..count {
        open_window(&client_argv(tui, &extra))?;
    }
    Ok(())
}

/// Wait until `127.0.0.1:port` accepts a TCP connection.
fn wait_port(port: u16, timeout: Duration) -> Result<()> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Err(anyhow!("server did not listen on 127.0.0.1:{port} within {timeout:?}"))
}

/// Block until Ctrl+C / SIGINT is received.
fn wait_for_interrupt() {
    let running = Arc::new(AtomicBool::new(true));
    let flag = running.clone();
    let _ = ctrlc::set_handler(move || flag.store(false, Ordering::SeqCst));
    while running.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Open a new terminal window running `inner` (argv starting with `cargo`).
#[cfg(target_os = "windows")]
fn open_window(inner: &[String]) -> Result<()> {
    let mut cmd = ProcCommand::new("cmd");
    cmd.arg("/C").arg("start").args(inner);
    cmd.spawn().context("failed to open client window")?;
    Ok(())
}

/// Open a new Terminal.app window running `inner` on macOS.
#[cfg(target_os = "macos")]
fn open_window(inner: &[String]) -> Result<()> {
    let script = format!(
        "tell application \"Terminal\" to do script \"{}\"",
        inner.join(" ").replace('"', "\\\"")
    );
    ProcCommand::new("osascript")
        .arg("-e")
        .arg(script)
        .spawn()
        .context("failed to open client window")?;
    Ok(())
}

/// Open a new terminal window on Linux via the first available emulator.
#[cfg(target_os = "linux")]
fn open_window(inner: &[String]) -> Result<()> {
    let Some((program, flag)) = linux_terminal() else {
        anyhow::bail!(
            "no supported terminal emulator found (install xterm, gnome-terminal, konsole, or xfce4-terminal)"
        );
    };
    let mut cmd = ProcCommand::new(program);
    if flag != "--" {
        cmd.arg(flag);
    }
    cmd.args(inner);
    cmd.spawn().context("failed to open client window")?;
    Ok(())
}

/// Probe common Linux terminal emulators; returns `(program, launcher_flag)`.
#[cfg(target_os = "linux")]
fn linux_terminal() -> Option<(&'static str, &'static str)> {
    let candidates =
        [("xterm", "-e"), ("gnome-terminal", "--"), ("konsole", "-e"), ("xfce4-terminal", "-e")];
    for (program, flag) in candidates {
        let found = ProcCommand::new("which")
            .arg(program)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if found {
            return Some((program, flag));
        }
    }
    None
}
