//! One executable check per closed issue.
//!
//! Every entry names the issue it pins and falls into one of four kinds:
//!
//! - [`Kind::Live`] — needs a server *and* a client running together. The
//!   scenario drives a real `cli` against the shared `srv` and asserts what a
//!   user would see (output, pushes, moderation results).
//! - [`Kind::Cli`] — client process only, no server (CLI surface: options,
//!   banner, shell capture, workspace switching).
//! - [`Kind::Unit`] — the regression lives in an in-crate test (TUI snapshot,
//!   registry, i18n, framing). The runner executes that exact test.
//! - [`Kind::Source`] — the fix is a structural contract with no runtime
//!   surface (a file must exist, a marker must be present or absent).
//!
//! The table itself lives in [`scenarios.yaml`](./scenarios.yaml) and is parsed
//! at runtime by [`all`]. Titles are the original issue titles, shortened where
//! the full title only repeated the bug narrative.
//!
//! Every scenario also declares which front-end it exercises ([`Frontend`]).
//! REPL and TUI scenarios are tracked separately on purpose (#150): a TUI bug
//! is not proven by driving the REPL, and the GUI needs no third category
//! because it renders the same registry snapshot the TUI harness asserts.

use crate::issue::harness::{Client, Server};
use anyhow::Result;
use anyhow::anyhow;
use serde::Deserialize;

/// A check that needs both a server and a client.
pub type LiveFn = fn(&mut Client, &Server, u32) -> Result<()>;
/// A check that only needs a client process.
pub type CliFn = fn(&mut Client) -> Result<()>;

/// Which cargo target holds the unit test.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnitTarget {
    Lib,
    Bins,
}

pub enum Kind {
    Live(LiveFn),
    Cli(CliFn),
    Unit { pkg: String, target: UnitTarget, filter: String, features: Vec<String> },
    Source { file: String, needle: String, present: bool },
}

/// Which front-end a scenario exercises.
///
/// `Both` means the check sits below the front-ends (core behaviour, a source
/// contract) and therefore holds for every build.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Frontend {
    Repl,
    Tui,
    Both,
}

impl Frontend {
    pub fn label(self) -> &'static str {
        match self {
            Frontend::Repl => "repl",
            Frontend::Tui => "tui",
            Frontend::Both => "both",
        }
    }
}

pub struct Scenario {
    pub issue: u32,
    pub title: String,
    pub kind: Kind,
}

impl Scenario {
    /// Short label used in the run log, e.g. `#130 unit tui net-frame`.
    pub fn label(&self) -> String {
        let kind = match self.kind {
            Kind::Live(_) => "live",
            Kind::Cli(_) => "cli",
            Kind::Unit { .. } => "unit",
            Kind::Source { .. } => "source",
        };
        format!("#{:<3} {:<6} {:<4} {}", self.issue, kind, self.frontend().label(), self.title)
    }

    /// The front-end this scenario exercises.
    ///
    /// Derived from the kind rather than stored per row, so the 150+ existing
    /// entries needed no annotation and cannot drift out of sync with what the
    /// runner actually does: `Live`/`Cli` drive the REPL, `Source` contracts
    /// are front-end agnostic, and a `Unit` filter that names a `tui::` test
    /// exercises the headless TUI harness.
    pub fn frontend(&self) -> Frontend {
        match &self.kind {
            Kind::Live(_) | Kind::Cli(_) => Frontend::Repl,
            Kind::Source { .. } => Frontend::Both,
            Kind::Unit { pkg, filter, .. } => {
                if pkg == "edit-tui" || filter.contains("tui::") {
                    Frontend::Tui
                } else {
                    Frontend::Both
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// Format a local path for a REPL command line.
///
/// Windows temp paths contain backslashes, which the command-line splitter
/// treats as escapes; forward slashes work in Windows APIs and quote only when
/// the path contains whitespace.
fn local_path_arg(path: &std::path::Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.chars().any(char::is_whitespace) { format!("\"{text}\"") } else { text }
}

/// A freq id unique to the scenario (freq ids are decimals in `[0, 1]`).
fn freq(issue: u32) -> String {
    format!("0.{issue:03}")
}

/// Open (create and join) a fresh freq for this scenario.
fn open_freq(c: &mut Client, issue: u32) -> Result<String> {
    let f = freq(issue);
    c.run(&format!("create_freq {f}"), "created")?;
    Ok(f)
}

/// Connect a second client with a scenario-specific name.
fn peer(server: &Server, issue: u32, name: &str) -> Result<Client> {
    Client::connect(server.port(), &format!("u{issue}{name}"))
}

// ---------------------------------------------------------------------------
// Live scenarios
// ---------------------------------------------------------------------------

fn s3_mute(creator: &mut Client, server: &Server, issue: u32) -> Result<()> {
    let f = open_freq(creator, issue)?;
    let mut other = peer(server, issue, "m")?;
    other.run(&format!("join_freq {f}"), "joined")?;
    creator.run(&format!("mute u{issue}m"), "muted")?;
    let out = other.run("msg -m should-be-blocked", "muted")?;
    if out.contains("should-be-blocked") {
        return Err(anyhow!("a muted member could still speak:\n{out}"));
    }
    other.quit()
}

fn s4_join_push(creator: &mut Client, server: &Server, issue: u32) -> Result<()> {
    let f = open_freq(creator, issue)?;
    let mut other = peer(server, issue, "j")?;
    other.run(&format!("join_freq {f}"), "joined")?;
    creator.wait_since(0, "[join]", std::time::Duration::from_secs(10))?;
    other.quit()
}

fn s5_omit_ip(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let out = c.run("msg -m no-at-ip", "[")?;
    if out.contains('@') {
        return Err(anyhow!("unique member still rendered with @IP:\n{out}"));
    }
    Ok(())
}

fn s6_cd_root(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    c.run("cd /", "now at /")?;
    let out = c.run("pwd", "/")?;
    if out.contains("no directory") {
        return Err(anyhow!("`pwd` at root lost the root name:\n{out}"));
    }
    Ok(())
}

fn s131_ls_marks_dirs_with_a_slash(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let dir = format!("/x{issue}");
    c.run(&format!("mkdir {dir}"), "created directory")?;
    let out = c.run("ls /", &format!("x{issue}/"))?;
    if out.contains(&format!("dx{issue}")) {
        return Err(anyhow!("the type letter is still glued to the name:\n{out}"));
    }
    Ok(())
}

fn s8_mod_count(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let out = c.run("show moderators", "moderator")?;
    if !out.contains("1 moderator") {
        return Err(anyhow!("moderator count is wrong for a single-member freq:\n{out}"));
    }
    Ok(())
}

fn s9_away_off(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    c.run("status busy", "busy")?;
    // `away` survives as an alias of the renamed presence command.
    let out = c.run("away off", "online")?;
    if !out.contains("presence set to `online`") {
        return Err(anyhow!("`away off` did not clear presence:\n{out}"));
    }
    Ok(())
}

fn s12_remote_fs(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let dir = format!("/fs{issue}");
    c.run(&format!("mkdir {dir}"), "created directory")?;
    c.run("ls /", &format!("fs{issue}"))?;
    c.run("tree /", &format!("fs{issue}"))?;
    c.run(&format!("rm -r {dir}"), "removed")?;
    Ok(())
}

fn s13_no_mod(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    let f = freq(issue);
    c.run(&format!("create_freq {f} -n"), "created")?;
    let out = c.run("leave_freq", "left freq")?;
    if !out.contains("left freq") {
        return Err(anyhow!("creator could not leave a -n freq:\n{out}"));
    }
    Ok(())
}

fn s14_omit_ip_params(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let name = format!("u{issue}");
    let out = c.run(&format!("user_info {name}"), "User:")?;
    if !out.contains(&name) {
        return Err(anyhow!("`user_info` did not resolve the bare name:\n{out}"));
    }
    Ok(())
}

fn s15_push_no_poll(creator: &mut Client, server: &Server, issue: u32) -> Result<()> {
    let f = open_freq(creator, issue)?;
    let mut other = peer(server, issue, "p")?;
    other.run(&format!("join_freq {f}"), "joined")?;
    creator.wait_since(0, "[join]", std::time::Duration::from_secs(10))?;
    other.run("msg -m pushed-live", "pushed-live")?;
    creator.wait_since(0, "[msg]", std::time::Duration::from_secs(10))?;
    other.quit()
}

fn s19_notify_full(creator: &mut Client, server: &Server, issue: u32) -> Result<()> {
    let f = open_freq(creator, issue)?;
    let mut other = peer(server, issue, "n")?;
    other.run(&format!("join_freq {f}"), "joined")?;
    let text = creator.wait_since(0, "[join]", std::time::Duration::from_secs(10))?;
    other.run("msg -m notify-me", "notify-me")?;
    let text =
        format!("{text}{}", creator.wait_since(0, "[msg]", std::time::Duration::from_secs(10))?);
    for tag in ["[join]", "[msg]"] {
        if !text.contains(tag) {
            return Err(anyhow!("push kind {tag} never arrived:\n{text}"));
        }
    }
    other.quit()
}

fn s21_upload_dir(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    let dir = std::env::temp_dir().join(format!("tc-issue-{issue}"));
    std::fs::create_dir_all(dir.join("nested"))?;
    std::fs::write(dir.join("a.txt"), b"hello-a")?;
    std::fs::write(dir.join("nested/b.txt"), b"hello-b")?;
    open_freq(c, issue)?;
    let remote = format!("/up{issue}");
    c.run(&format!("upload {} {remote}", local_path_arg(&dir)), "uploaded")?;
    let tree = c.run(&format!("tree {remote}"), "a.txt")?;
    if !tree.contains("b.txt") {
        return Err(anyhow!("nested file missing from uploaded tree:\n{tree}"));
    }
    let local = std::env::temp_dir().join(format!("tc-issue-{issue}-down"));
    let out =
        c.run(&format!("download {remote}/a.txt {}", local_path_arg(&local)), "downloaded")?;
    if !out.contains("bytes") {
        return Err(anyhow!("download did not report a size:\n{out}"));
    }
    let got = std::fs::read(&local).unwrap_or_default();
    if got != b"hello-a" {
        return Err(anyhow!("downloaded bytes differ: {got:?}"));
    }
    Ok(())
}

fn s22_schedule(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    c.run("schedule_msg +30s -m later", "scheduled")?;
    let tasks = c.run("tasks", "#1")?;
    if !tasks.contains("[msg]") {
        return Err(anyhow!("scheduled message task is not listed:\n{tasks}"));
    }
    c.run("cancel 1", "cancelled")?;
    let after = c.run("tasks", "no scheduled tasks")?;
    if after.contains("#1") {
        return Err(anyhow!("cancelled task still listed:\n{after}"));
    }
    Ok(())
}

fn s24_call_self(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let name = format!("u{issue}");
    let out = c.run(&format!("call {name}"), "cannot call yourself")?;
    if !out.contains("cannot call yourself") {
        return Err(anyhow!("self-call was not refused:\n{out}"));
    }
    Ok(())
}

fn s25_call_needs_freq(c: &mut Client, server: &Server, issue: u32) -> Result<()> {
    // Connected, but not in any freq.
    let mut other = peer(server, issue, "f")?;
    other.run("create_freq 0.900", "created")?;
    let out = c.run(&format!("call u{issue}f"), "freq")?;
    if !out.to_lowercase().contains("freq") {
        return Err(anyhow!("call outside a freq did not report the freq requirement:\n{out}"));
    }
    other.quit()
}

fn s26_ignore(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let name = format!("u{issue}");
    c.run(&format!("ignore {name}"), "ignoring")?;
    c.run(&format!("unignore {name}"), "no longer ignoring")?;
    Ok(())
}

fn s29_disband_force(creator: &mut Client, server: &Server, issue: u32) -> Result<()> {
    let f = open_freq(creator, issue)?;
    let mut other = peer(server, issue, "d")?;
    other.run(&format!("join_freq {f}"), "joined")?;
    creator.run("disband -f", "disbanded")?;
    other.wait_since(0, "[disband]", std::time::Duration::from_secs(10))?;
    other.quit()
}

fn s30_call_cooldown(c: &mut Client, server: &Server, issue: u32) -> Result<()> {
    let f = open_freq(c, issue)?;
    let mut other = peer(server, issue, "c")?;
    other.run(&format!("join_freq {f}"), "joined")?;
    c.run(&format!("call u{issue}c"), "calling")?;
    let out = c.run(&format!("call u{issue}c"), "cooldown")?;
    if !out.contains("cooldown") {
        return Err(anyhow!("second call was not rate limited:\n{out}"));
    }
    other.quit()
}

fn s34_msg(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let out = c.run("msg -m hello-msg", "hello-msg")?;
    if !out.contains("hello-msg") {
        return Err(anyhow!("own message did not come back:\n{out}"));
    }
    Ok(())
}

fn s35_freq_info_default(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    let f = open_freq(c, issue)?;
    let out = c.run("freq_info", "Freq:")?;
    if !out.contains(&f) {
        return Err(anyhow!(
            "`freq_info` without an argument did not default to the current freq:\n{out}"
        ));
    }
    Ok(())
}

fn s36_name_clash(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let dir = format!("/clash{issue}");
    c.run(&format!("mkdir {dir}"), "created directory")?;
    let local = std::env::temp_dir().join(format!("clash{issue}.txt"));
    std::fs::write(&local, b"x")?;
    // Uploading onto an existing directory name must answer, not hang or panic.
    let out = c.run_raw(&format!("upload {} {dir}", local_path_arg(&local)))?;
    if out.trim().is_empty() {
        return Err(anyhow!("upload onto a directory name produced no answer"));
    }
    c.run("whoami", "you are")?;
    Ok(())
}

fn s38_more_fs(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let local = std::env::temp_dir().join(format!("fs{issue}.txt"));
    std::fs::write(&local, b"payload")?;
    let base = format!("/m{issue}");
    c.run(&format!("upload {} {base}.txt", local_path_arg(&local)), "uploaded")?;
    c.run(&format!("cp {base}.txt {base}.copy"), "copied")?;
    c.run(&format!("mv {base}.copy {base}.moved"), "moved")?;
    let info = c.run(&format!("file_info {base}.moved"), "Size:")?;
    if !info.contains("7 bytes") {
        return Err(anyhow!("file_info reported the wrong size:\n{info}"));
    }
    c.run(&format!("rm {base}.moved"), "removed")?;
    Ok(())
}

fn s160_windows_aliases(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let dir = format!("/alias{issue}");
    c.run(&format!("mkdir {dir}"), "created directory")?;
    // `dir` is the Windows-style alias of `ls`.
    c.run("dir /", &format!("alias{issue}"))?;
    // `del` is the Windows-style alias of `rm`.
    c.run(&format!("del -r {dir}"), "removed")?;
    Ok(())
}

fn s54_ipv4_reachable(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    let out = c.run("whoami", "you are")?;
    if !out.contains("127.0.0.1") {
        return Err(anyhow!("client did not reach the server over IPv4:\n{out}"));
    }
    Ok(())
}

fn s56_first_rpc(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    // The regression: the first create_freq right after connecting aborted.
    open_freq(c, issue)?;
    c.run("whoami", "you are")?;
    Ok(())
}

fn s59_upload_requires_freq(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    let local = std::env::temp_dir().join(format!("nofreq{issue}.txt"));
    std::fs::write(&local, b"z")?;
    let out = c.run(&format!("upload {} /nofreq.txt", local_path_arg(&local)), "freq")?;
    if out.contains("uploaded") {
        return Err(anyhow!("upload reported success while not in a freq:\n{out}"));
    }
    Ok(())
}

fn s68_push_login(c: &mut Client, _s: &Server, issue: u32) -> Result<()> {
    open_freq(c, issue)?;
    c.run("ping", "pong")?;
    Ok(())
}

fn s69_roster_after_join(joiner: &mut Client, server: &Server, issue: u32) -> Result<()> {
    let mut owner = peer(server, issue, "o")?;
    let f = freq(issue);
    owner.run(&format!("create_freq {f}"), "created")?;
    joiner.run(&format!("join_freq {f}"), "joined")?;
    let out = joiner.run("show active_users", "user(s)")?;
    if !out.contains(&format!("u{issue}o")) {
        return Err(anyhow!("existing member missing from the roster after joining:\n{out}"));
    }
    owner.quit()
}

fn s80_roster_after_kick(creator: &mut Client, server: &Server, issue: u32) -> Result<()> {
    let f = open_freq(creator, issue)?;
    let mut other = peer(server, issue, "k")?;
    other.run(&format!("join_freq {f}"), "joined")?;
    creator.run(&format!("kick u{issue}k"), "kicked")?;
    let out = creator.run("show active_users", "user(s)")?;
    if out.contains(&format!("u{issue}k")) {
        return Err(anyhow!("kicked member still in the roster:\n{out}"));
    }
    other.quit()
}

fn s115_persist_across_sessions(c: &mut Client, server: &Server, issue: u32) -> Result<()> {
    let f = freq(issue);
    let local = std::env::temp_dir().join(format!("persist{issue}.txt"));
    std::fs::write(&local, b"persisted-bytes")?;
    open_freq(c, issue)?;
    c.run(&format!("upload {} /persist.txt", local_path_arg(&local)), "uploaded")?;
    let mut second = peer(server, issue, "v")?;
    // The VFS is per freq, so the second session has to join before it can
    // read what the first session uploaded.
    second.run(&format!("join_freq {f}"), "joined freq")?;
    let down = std::env::temp_dir().join(format!("persist{issue}-down.txt"));
    second.run(&format!("download /persist.txt {}", local_path_arg(&down)), "downloaded")?;
    let got = std::fs::read(&down).unwrap_or_default();
    if got != b"persisted-bytes" {
        return Err(anyhow!("uploaded file did not survive into another session: {got:?}"));
    }
    second.quit()
}

// ---------------------------------------------------------------------------
// CLI-only scenarios
// ---------------------------------------------------------------------------

fn c16_show_options(c: &mut Client) -> Result<()> {
    c.run("setg QUIET off", "QUIET")?;
    let out = c.run("show options", "Registered options")?;
    for key in ["PORT", "USERNAME", "SERVER", "LANGUAGE"] {
        if !out.contains(key) {
            return Err(anyhow!("`show options` does not list {key}:\n{out}"));
        }
    }
    if !out.contains("QUIET = off") {
        return Err(anyhow!("`show options` does not report the current QUIET value:\n{out}"));
    }
    Ok(())
}

fn c18_workspaces(c: &mut Client) -> Result<()> {
    let out = c.run("workspace list", "workspace")?;
    if !out.contains("no workspaces yet") && !out.contains("workspaces") {
        return Err(anyhow!("`workspace list` printed nothing useful:\n{out}"));
    }
    c.run("workspace new wsmoke", "created")?;
    let list = c.run("workspace list", "wsmoke")?;
    if !list.contains("wsmoke") {
        return Err(anyhow!("new workspace missing from the list:\n{list}"));
    }
    c.run("workspace switch wsmoke", "witched")?;
    Ok(())
}

fn c20_quiet(c: &mut Client) -> Result<()> {
    c.run("setg QUIET on", "QUIET")?;
    let out = c.run("getg QUIET", "on")?;
    if !out.contains("on") {
        return Err(anyhow!("QUIET did not stick:\n{out}"));
    }
    c.run("setg QUIET off", "QUIET")?;
    Ok(())
}

fn c23_show_plugins(c: &mut Client) -> Result<()> {
    let out = c.run("show plugins", "cli-standard")?;
    if !out.contains("cli-standard") {
        return Err(anyhow!("`show plugins` does not list the standard plugin:\n{out}"));
    }
    Ok(())
}

fn c27_sessions(c: &mut Client) -> Result<()> {
    let out = c.run("sessions list", "main console")?;
    if !out.contains("main console") {
        return Err(anyhow!("`sessions list` does not show the main console:\n{out}"));
    }
    Ok(())
}

fn c31_namespace_cycle(c: &mut Client) -> Result<()> {
    c.run("namespace list", "std")?;
    let unloaded = c.run("namespace unload std", "detached")?;
    if !unloaded.contains("plugin kept loaded") {
        return Err(anyhow!("unload did not keep the plugin loaded:\n{unloaded}"));
    }
    // `namespace` itself ships with std, so unloading the namespace removes the
    // management command together with every other std command.
    c.run("namespace list", "not found")?;
    c.run("ls /", "not found")?;
    Ok(())
}

fn c32_logs(c: &mut Client) -> Result<()> {
    // `log` replaced the debug-only `logs` command; `logs` survives as alias.
    c.run("log on", "Logging opened")?;
    c.run("logs on", "Logging opened")?;
    c.run("log verbose", "level verbose")?;
    c.run("log silly", "level silly")?;
    c.run("log bogus", "invalid log level")?;
    c.run("log off", "Logging closed")?;
    Ok(())
}

fn c132_absent_keys(c: &mut Client) -> Result<()> {
    // A registered option without a value is not a typo.
    let out = c.run("getg LANGUAGE", "not set globally")?;
    if out.contains("doesn't exist") {
        return Err(anyhow!("an unset registered key still reads as unknown:\n{out}"));
    }
    c.run("get LANGUAGE", "not set in this session")?;
    c.run("unset LANGUAGE", "not set in this session")?;
    // Keys the registry never heard of keep the old wording.
    c.run("getg NOT_A_REAL_KEY", "doesn't exist")?;
    c.run("get NOT_A_REAL_KEY", "doesn't exist")?;
    Ok(())
}

fn c33_no_heartbeat(c: &mut Client) -> Result<()> {
    let out = c.run("heartbeat", "not found")?;
    if !out.contains("not found") {
        return Err(anyhow!("`heartbeat` still exists as a command:\n{out}"));
    }
    Ok(())
}

fn c37_shell(c: &mut Client) -> Result<()> {
    let out = c.run("shell echo hi", "hi")?;
    if !out.contains("[finish]") {
        return Err(anyhow!("shell capture did not print a finish line:\n{out}"));
    }
    Ok(())
}

/// The startup progress note animates by flipping one letter's case, so compare
/// it case-insensitively instead of pinning one frame of the animation.
fn has_startup_note(text: &str) -> bool {
    text.to_ascii_lowercase().contains("terminal chat starting")
}

fn c71_banner(c: &mut Client) -> Result<()> {
    let text = c.transcript();
    if !has_startup_note(&text) {
        return Err(anyhow!("REPL banner is missing the startup note:\n{text}"));
    }
    if !text.contains("cli 0.1.0") {
        return Err(anyhow!("REPL banner is missing the version:\n{text}"));
    }
    // In pipe mode the prompt is not painted on its own line; it shows up as
    // the `tc> <line>` prefix the host writes for every typed command.
    let echoed = c.run_with_echo("version", "tc> /version")?;
    if !echoed.contains("cli 0.1.0") {
        return Err(anyhow!("`version` did not reprint the banner:\n{echoed}"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Table
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ScenarioFile {
    scenarios: Vec<RawScenario>,
}

/// Raw YAML row; `kind` selects which of the optional fields are required.
#[derive(Deserialize)]
struct RawScenario {
    issue: u32,
    title: String,
    kind: String,
    #[serde(default)]
    check: Option<String>,
    #[serde(default)]
    pkg: Option<String>,
    #[serde(default)]
    target: Option<UnitTarget>,
    #[serde(default)]
    filter: Option<String>,
    #[serde(default)]
    features: Option<Vec<String>>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    needle: Option<String>,
    #[serde(default)]
    present: Option<bool>,
}

fn parse_table(yaml: &str) -> Result<Vec<Scenario>> {
    let parsed: ScenarioFile = serde_yaml::from_str(yaml)?;
    let mut scenarios = Vec::with_capacity(parsed.scenarios.len());
    for raw in parsed.scenarios {
        let require = |value: Option<String>, field: &str| {
            value.ok_or_else(|| anyhow!("#{} `{}` is missing `{field}`", raw.issue, raw.kind))
        };
        let kind = match raw.kind.as_str() {
            "live" => {
                let name = require(raw.check, "check")?;
                let f = live_fn(&name)
                    .ok_or_else(|| anyhow!("#{}: unknown live check `{name}`", raw.issue))?;
                Kind::Live(f)
            }
            "cli" => {
                let name = require(raw.check, "check")?;
                let f = cli_fn(&name)
                    .ok_or_else(|| anyhow!("#{}: unknown cli check `{name}`", raw.issue))?;
                Kind::Cli(f)
            }
            "unit" => Kind::Unit {
                pkg: require(raw.pkg, "pkg")?,
                target: raw
                    .target
                    .ok_or_else(|| anyhow!("#{} unit scenario is missing `target`", raw.issue))?,
                filter: require(raw.filter, "filter")?,
                features: raw.features.unwrap_or_default(),
            },
            "source" => Kind::Source {
                file: require(raw.file, "file")?,
                needle: require(raw.needle, "needle")?,
                present: raw.present.unwrap_or(true),
            },
            other => return Err(anyhow!("#{}: unknown scenario kind `{other}`", raw.issue)),
        };
        scenarios.push(Scenario { issue: raw.issue, title: raw.title, kind });
    }
    Ok(scenarios)
}

fn scenarios_text() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/issue/scenarios.yaml");
    tc_config::read_to_string(&path)
        .expect("read issue scenarios config")
        .expect("missing src/issue/scenarios.yaml or scenarios/ folder")
}

pub fn all() -> Vec<Scenario> {
    parse_table(&scenarios_text()).expect("invalid issue scenarios YAML")
}

fn live_fn(name: &str) -> Option<LiveFn> {
    Some(match name {
        "s3_mute" => s3_mute,
        "s4_join_push" => s4_join_push,
        "s5_omit_ip" => s5_omit_ip,
        "s6_cd_root" => s6_cd_root,
        "s8_mod_count" => s8_mod_count,
        "s9_away_off" => s9_away_off,
        "s12_remote_fs" => s12_remote_fs,
        "s13_no_mod" => s13_no_mod,
        "s14_omit_ip_params" => s14_omit_ip_params,
        "s15_push_no_poll" => s15_push_no_poll,
        "s19_notify_full" => s19_notify_full,
        "s21_upload_dir" => s21_upload_dir,
        "s22_schedule" => s22_schedule,
        "s24_call_self" => s24_call_self,
        "s25_call_needs_freq" => s25_call_needs_freq,
        "s26_ignore" => s26_ignore,
        "s29_disband_force" => s29_disband_force,
        "s30_call_cooldown" => s30_call_cooldown,
        "s34_msg" => s34_msg,
        "s35_freq_info_default" => s35_freq_info_default,
        "s36_name_clash" => s36_name_clash,
        "s38_more_fs" => s38_more_fs,
        "s54_ipv4_reachable" => s54_ipv4_reachable,
        "s56_first_rpc" => s56_first_rpc,
        "s59_upload_requires_freq" => s59_upload_requires_freq,
        "s68_push_login" => s68_push_login,
        "s69_roster_after_join" => s69_roster_after_join,
        "s80_roster_after_kick" => s80_roster_after_kick,
        "s115_persist_across_sessions" => s115_persist_across_sessions,
        "s131_ls_marks_dirs_with_a_slash" => s131_ls_marks_dirs_with_a_slash,
        "s147_refusal_reaches_the_client" => s147_refusal_reaches_the_client,
        "s160_windows_aliases" => s160_windows_aliases,
        "s243_server_password" => s243_server_password,
        _ => return None,
    })
}

fn cli_fn(name: &str) -> Option<CliFn> {
    Some(match name {
        "c16_show_options" => c16_show_options,
        "c18_workspaces" => c18_workspaces,
        "c20_quiet" => c20_quiet,
        "c23_show_plugins" => c23_show_plugins,
        "c27_sessions" => c27_sessions,
        "c31_namespace_cycle" => c31_namespace_cycle,
        "c32_logs" => c32_logs,
        "c33_no_heartbeat" => c33_no_heartbeat,
        "c37_shell" => c37_shell,
        "kind_banner" => kind_banner,
        "c71_banner" => c71_banner,
        "c132_absent_keys" => c132_absent_keys,
        _ => return None,
    })
}

/// #147: the server answers a denied peer with a `ConnectResponse` carrying the
/// reason, so the client shows an explanation instead of a bare EOF. A server
/// that only hangs up must still produce an actionable line, not
/// `failed to fill whole buffer`.
fn s147_refusal_reaches_the_client(_c: &mut Client, _s: &Server, _issue: u32) -> Result<()> {
    let denied = Server::start_with_init("[access]\nmode = \"deny\"\nips = [\"127.0.0.1\"]\n")?;
    // The shared client is already attached to the shared server, so the refusal
    // needs a client of its own.
    let mut cli = Client::spawn()?;
    cli.run("setg USERNAME refuse147", "=>")?;
    let out = cli.run(&format!("connect 127.0.0.1:{}", denied.port()), "access policy")?;
    if out.contains("Connected to") {
        return Err(anyhow!("the denying server reported a successful connect:\n{out}"));
    }
    if out.contains("failed to fill whole buffer") {
        return Err(anyhow!("the refusal reason never reached the client:\n{out}"));
    }
    drop(denied);

    // Silent hang-up: no refusal frame at all, so the client has to infer it.
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            drop(stream);
        }
    });
    let out = cli
        .run(&format!("connect 127.0.0.1:{port}"), "closed the connection during the handshake")?;
    if out.contains("Connected to") {
        return Err(anyhow!("a closed socket reported a successful connect:\n{out}"));
    }
    Ok(())
}

/// #243: a server configured with `[access].password` rejects missing and
/// wrong passwords after the encrypted handshake, accepts the right one, and
/// never exposes the password through `show globals`.
fn s243_server_password(_c: &mut Client, _s: &Server, _issue: u32) -> Result<()> {
    let guarded = Server::start_with_init("[access]\npassword = \"s3cret\"\n")?;
    let mut cli = Client::spawn()?;
    cli.run("setg USERNAME auth243", "=>")?;
    let missing =
        cli.run(&format!("connect 127.0.0.1:{}", guarded.port()), "server password is incorrect")?;
    if missing.contains("Connected to") {
        return Err(anyhow!("missing password unexpectedly connected:\n{missing}"));
    }
    cli.run("setg SERVER_PASSWORD wrong", "=>")?;
    let wrong =
        cli.run(&format!("connect 127.0.0.1:{}", guarded.port()), "server password is incorrect")?;
    if wrong.contains("Connected to") {
        return Err(anyhow!("wrong password unexpectedly connected:\n{wrong}"));
    }
    cli.run("setg SERVER_PASSWORD s3cret", "=>")?;
    let ok = cli.run(&format!("connect 127.0.0.1:{}", guarded.port()), "Connected to")?;
    if !ok.contains("Connected to") {
        return Err(anyhow!("correct password failed to connect:\n{ok}"));
    }
    let shown = cli.run("show globals", "SERVER_PASSWORD")?;
    if shown.contains("s3cret") {
        return Err(anyhow!("show globals leaked the server password:\n{shown}"));
    }
    cli.quit()?;
    drop(guarded);
    Ok(())
}

fn kind_banner(c: &mut Client) -> Result<()> {
    // The startup animation is replaced by a plain banner; the REPL must not
    // leave progress artefacts in the transcript.
    // The banner may still be streaming when the REPL is ready, so wait for
    // the stable trailing marker instead of pinning the animated note casing.
    let text = c.wait("for more information", std::time::Duration::from_secs(10))?;
    if !has_startup_note(&text) {
        return Err(anyhow!("REPL banner is missing the startup note:\n{text}"));
    }
    for artefact in ["100%", "Downloading", "Fetching"] {
        if text.contains(artefact) {
            return Err(anyhow!("startup left {artefact:?} in the transcript:\n{text}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issues_are_unique_and_titles_are_present() {
        let table = all();
        assert!(!table.is_empty(), "the regression table must not be empty");
        // One issue may own several scenarios (one per front-end / per fix), so the
        // identity of an entry is the (issue, title) pair; accidental duplicates of
        // the same check still fail.
        let mut seen = std::collections::HashSet::new();
        for scenario in &table {
            assert!(!scenario.title.trim().is_empty(), "issue #{} has no title", scenario.issue);
            assert!(
                seen.insert((scenario.issue, scenario.title.clone())),
                "issue #{} lists the scenario {:?} twice",
                scenario.issue,
                scenario.title
            );
        }
    }

    #[test]
    fn yaml_table_parses_without_unknown_checks() {
        let raw = scenarios_text();
        let table = parse_table(&raw).expect("scenarios.yaml must parse");
        assert_eq!(table.len(), all().len());
        assert!(raw.contains("scenarios:"));
    }

    #[test]
    fn tui_scenarios_only_run_tui_unit_tests() {
        for scenario in all() {
            if scenario.frontend() == Frontend::Tui {
                match scenario.kind {
                    Kind::Unit { pkg, filter, .. } => assert!(
                        pkg == "edit-tui" || filter.starts_with("tui::"),
                        "#{}: `{pkg}` `{filter}` is not a TUI test",
                        scenario.issue
                    ),
                    _ => panic!("#{}: only unit tests can be TUI scenarios", scenario.issue),
                }
            }
        }
    }

    #[test]
    fn startup_note_matches_the_case_animation() {
        assert!(has_startup_note("Terminal Chat Starting"));
        assert!(has_startup_note("Terminal Chat StartiNg"));
        assert!(has_startup_note("tErminaL cHat Starting"));
        assert!(!has_startup_note("Terminal Chat"));
    }

    #[test]
    fn every_scenario_has_a_per_issue_case_file() {
        // The one-file-per-issue convention starts at #149 (see #150); older
        // issues are pinned by the table alone.
        const FIRST_TRACKED_FILE: u32 = 149;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/issue/cases");
        for scenario in all() {
            if scenario.issue < FIRST_TRACKED_FILE {
                continue;
            }
            let file = dir.join(format!("{}-tracked.rs", scenario.issue));
            assert!(
                file.exists(),
                "issue #{} has no per-issue case file at {}",
                scenario.issue,
                file.display()
            );
        }
    }

    #[test]
    fn frontend_labels_are_distinct() {
        assert_ne!(Frontend::Repl.label(), Frontend::Tui.label());
        assert_ne!(Frontend::Both.label(), Frontend::Tui.label());
    }
}
