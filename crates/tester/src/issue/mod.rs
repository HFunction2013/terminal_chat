//! Issue regression runner.
//!
//! `tester issue list` prints the table; `tester issue run [IDS…]` executes it.
//! Scenarios that need a live server share one `srv` process started on a free
//! port; each gets its own `cli` process. Unit and source checks do not touch
//! the network at all, so a partial run (for example `tester issue run 130`)
//! stays fast.

mod cases;
mod harness;
mod scenarios;

use anyhow::{Context, Result, anyhow};
use harness::{Client, Server, workspace_root};
use scenarios::{Frontend, Kind, Scenario, UnitTarget};
use std::collections::HashMap;
use std::process::Command;
use std::time::Instant;

/// Print the scenario table, grouped by front-end (#150).
pub fn list() -> Result<()> {
    let table = scenarios::all();
    for frontend in [Frontend::Repl, Frontend::Tui, Frontend::Both] {
        let group: Vec<&Scenario> = table.iter().filter(|s| s.frontend() == frontend).collect();
        println!("{} scenario(s) ({})", group.len(), frontend.label());
        for scenario in group {
            println!("  {}", scenario.label());
        }
        println!();
    }
    println!("{} scenario(s) total", table.len());
    Ok(())
}

/// Run the selected scenarios (all of them when `only` is empty).
pub fn run(only: &[u32], skip_build: bool, keep_going: bool) -> Result<()> {
    if !skip_build {
        crate::build_workspace()?;
    }

    let table = scenarios::all();
    let selected: Vec<&Scenario> = if only.is_empty() {
        table.iter().collect()
    } else {
        for id in only {
            if !table.iter().any(|s| s.issue == *id) {
                return Err(anyhow!("issue #{id} has no scenario"));
            }
        }
        // Every scenario owned by a requested issue is selected (an issue can
        // have REPL, TUI, GUI and source scenarios).
        table.iter().filter(|s| only.contains(&s.issue)).collect()
    };

    let mut units = Units::new();
    let mut server: Option<Server> = None;
    let mut failures: Vec<u32> = Vec::new();
    let mut passed = 0usize;
    // Per front-end tallies: a REPL pass says nothing about the TUI, so the
    // report keeps them apart instead of printing one global number (#150).
    let mut per_frontend: Vec<(Frontend, usize, usize)> =
        vec![(Frontend::Repl, 0, 0), (Frontend::Tui, 0, 0), (Frontend::Both, 0, 0)];
    let started = Instant::now();

    for scenario in &selected {
        print!("{} … ", scenario.label());
        {
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }

        let outcome = match &scenario.kind {
            Kind::Live(check) => {
                if server.is_none() {
                    server = Some(Server::start()?);
                }
                let srv = server.as_ref().unwrap();
                match Client::connect(srv.port(), &format!("u{}", scenario.issue)) {
                    Ok(mut client) => {
                        let result = check(&mut client, srv, scenario.issue);
                        let _ = client.quit();
                        result
                    }
                    Err(err) => Err(err),
                }
            }
            Kind::Cli(check) => match Client::spawn() {
                Ok(mut client) => {
                    let result = check(&mut client);
                    let _ = client.quit();
                    result
                }
                Err(err) => Err(err),
            },
            Kind::Unit { pkg, target, filter, features } => {
                units.check(pkg, *target, filter, features)
            }
            Kind::Source { file, needle, present } => run_source(file, needle, *present),
        };

        match outcome {
            Ok(()) => {
                passed += 1;
                if let Some(row) = per_frontend.iter_mut().find(|r| r.0 == scenario.frontend()) {
                    row.1 += 1;
                }
                println!("ok");
            }
            Err(err) => {
                println!("FAIL");
                println!("    {err:#}");
                if let Some(row) = per_frontend.iter_mut().find(|r| r.0 == scenario.frontend()) {
                    row.2 += 1;
                }
                failures.push(scenario.issue);
                if !keep_going {
                    break;
                }
            }
        }
    }

    harness::cleanup_run_root();
    for (frontend, ok, failed) in &per_frontend {
        if *ok + *failed > 0 {
            println!("{}: {} passed, {} failed", frontend.label(), ok, failed);
        }
    }
    println!(
        "\n{} passed, {} failed, {} selected, {:.1}s",
        passed,
        failures.len(),
        selected.len(),
        started.elapsed().as_secs_f32()
    );
    if failures.is_empty() {
        return Ok(());
    }
    println!("\nfailed issues: {failures:?}");
    Err(anyhow!("{} issue scenario(s) failed", failures.len()))
}

/// Locate the cargo binary.
///
/// The suite is often started from a shell that does not export the rustup
/// directory, so a bare `cargo` lookup can fail with ENOENT even though the
/// toolchain is installed. `CARGO` (set by cargo itself for child processes)
/// wins, then PATH, then the rustup default location.
fn cargo_bin() -> String {
    if let Ok(cargo) = std::env::var("CARGO") {
        return cargo;
    }
    if let Ok(home) = std::env::var("HOME") {
        let candidate = format!("{home}/.cargo/bin/cargo");
        if std::path::Path::new(&candidate).exists() {
            return candidate;
        }
    }
    "cargo".to_string()
}

/// Cached unit-test results.
///
/// One filtered `cargo test` per scenario spends more time in cargo bookkeeping
/// than in the tests, so every (package, target) pair runs once and each
/// scenario then looks its own test name up in the parsed output.
struct Units {
    results: HashMap<(String, UnitTarget, Vec<String>), HashMap<String, bool>>,
}

impl Units {
    fn new() -> Self {
        Self { results: HashMap::new() }
    }

    fn check(
        &mut self,
        pkg: &str,
        target: UnitTarget,
        filter: &str,
        features: &[String],
    ) -> Result<()> {
        let key = (pkg.to_string(), target, features.to_vec());
        if !self.results.contains_key(&key) {
            let table = run_package(pkg, target, features)?;
            self.results.insert(key.clone(), table);
        }
        let table = &self.results[&key];
        if let Some(passed) = table.get(filter) {
            return if *passed {
                Ok(())
            } else {
                Err(anyhow!("unit test `{filter}` in `{pkg}` fails"))
            };
        }
        // A filter ending in `::` selects every test in that module, mirroring
        // `cargo test`'s prefix filter while still failing when the module is gone.
        if filter.ends_with("::") {
            let matches: Vec<(&String, &bool)> =
                table.iter().filter(|(name, _)| name.starts_with(filter)).collect();
            if !matches.is_empty() {
                let failed: Vec<&str> =
                    matches.iter().filter(|(_, ok)| !**ok).map(|(name, _)| name.as_str()).collect();
                return if failed.is_empty() {
                    Ok(())
                } else {
                    Err(anyhow!("unit tests in `{pkg}` fail: {}", failed.join(", ")))
                };
            }
        }
        Err(anyhow!("unit test `{filter}` no longer exists in `{pkg}` (renamed or removed?)"))
    }
}

/// Run a whole test target and return `name → passed` for every test it lists.
///
/// A non-zero exit is expected when the package has an unrelated failing test,
/// so only a run that never reported a `test result:` line counts as an error.
fn run_package(
    pkg: &str,
    target: UnitTarget,
    features: &[String],
) -> Result<HashMap<String, bool>> {
    let mut command = Command::new(cargo_bin());
    command.current_dir(workspace_root()).arg("test").arg("-p").arg(pkg).arg(match target {
        UnitTarget::Lib => "--lib",
        UnitTarget::Bins => "--bins",
    });
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
    let output = command
        .arg("--")
        .arg("--test-threads=1")
        .output()
        .with_context(|| format!("failed to run cargo test for {pkg}"))?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !combined.contains("test result:") {
        return Err(anyhow!("cargo test for `{pkg}` did not run:\n{combined}"));
    }
    let mut table = HashMap::new();
    for line in combined.lines() {
        let Some(rest) = line.trim().strip_prefix("test ") else {
            continue;
        };
        let Some((name, status)) = rest.rsplit_once(" ... ") else {
            continue;
        };
        table.insert(name.trim().to_string(), status.trim() == "ok");
    }
    Ok(table)
}

fn read_source_path(path: &std::path::Path) -> std::io::Result<String> {
    if !path.is_dir() {
        return std::fs::read_to_string(path);
    }
    // Config folders are logically one document: concatenate every nested file
    // in stable order so source contracts can point at `commands/` as a whole.
    let mut files = Vec::new();
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let entry_path = entry.path();
            if entry_path.is_dir() {
                stack.push(entry_path);
            } else if entry_path.is_file() {
                files.push(entry_path);
            }
        }
    }
    files.sort();
    let mut text = String::new();
    for file in files {
        text.push_str(&std::fs::read_to_string(&file)?);
        text.push('\n');
    }
    Ok(text)
}

fn run_source(file: &str, needle: &str, present: bool) -> Result<()> {
    let path = workspace_root().join(file);
    let text = match read_source_path(&path) {
        Ok(text) => text,
        // A missing file cannot contain the needle; that satisfies an
        // "absent" contract (removed plugin) but fails a "present" one.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && !present => return Ok(()),
        Err(err) => return Err(anyhow!("cannot read {}: {err}", path.display())),
    };
    if text.contains(needle) == present {
        return Ok(());
    }
    if present {
        Err(anyhow!("{} no longer contains {needle:?}", path.display()))
    } else {
        Err(anyhow!("{} still contains {needle:?}", path.display()))
    }
}
