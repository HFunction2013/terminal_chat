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
//! Titles are the original issue titles, shortened where the full title only
//! repeated the bug narrative.
//!
//! Every scenario also declares which front-end it exercises ([`Frontend`]).
//! REPL and TUI scenarios are tracked separately on purpose (#150): a TUI bug
//! is not proven by driving the REPL, and the GUI needs no third category
//! because it renders the same registry snapshot the TUI harness asserts.

use crate::issue::harness::{Client, Server};
use anyhow::Result;
use anyhow::anyhow;

/// A check that needs both a server and a client.
pub type LiveFn = fn(&mut Client, &Server, u32) -> Result<()>;
/// A check that only needs a client process.
pub type CliFn = fn(&mut Client) -> Result<()>;

/// Which cargo target holds the unit test.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitTarget {
    Lib,
    Bins,
}

pub enum Kind {
    Live(LiveFn),
    Cli(CliFn),
    Unit { pkg: &'static str, target: UnitTarget, filter: &'static str },
    Source { file: &'static str, needle: &'static str, present: bool },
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
    pub title: &'static str,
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
                if *pkg == "edit-tui" || filter.contains("tui::") {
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
    c.run(&format!("upload {} {remote}", dir.display()), "uploaded")?;
    let tree = c.run(&format!("tree {remote}"), "a.txt")?;
    if !tree.contains("b.txt") {
        return Err(anyhow!("nested file missing from uploaded tree:\n{tree}"));
    }
    let local = std::env::temp_dir().join(format!("tc-issue-{issue}-down"));
    let out = c.run(&format!("download {remote}/a.txt {}", local.display()), "downloaded")?;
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
    let out = c.run_raw(&format!("upload {} {dir}", local.display()))?;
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
    c.run(&format!("upload {} {base}.txt", local.display()), "uploaded")?;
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
    let out = c.run(&format!("upload {} /nofreq.txt", local.display()), "freq")?;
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
    c.run(&format!("upload {} /persist.txt", local.display()), "uploaded")?;
    let mut second = peer(server, issue, "v")?;
    // The VFS is per freq, so the second session has to join before it can
    // read what the first session uploaded.
    second.run(&format!("join_freq {f}"), "joined freq")?;
    let down = std::env::temp_dir().join(format!("persist{issue}-down.txt"));
    second.run(&format!("download /persist.txt {}", down.display()), "downloaded")?;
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
    if !out.contains("Currently set") {
        return Err(anyhow!("`show options` does not report current values:\n{out}"));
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

fn c71_banner(c: &mut Client) -> Result<()> {
    let text = c.transcript();
    for needle in ["Terminal Chat Starting", "cli 0.1.0"] {
        if !text.contains(needle) {
            return Err(anyhow!("REPL banner is missing {needle:?}:\n{text}"));
        }
    }
    // In pipe mode the prompt is not painted on its own line; it shows up as
    // the `tc> <line>` prefix the host writes for every typed command.
    let echoed = c.run_with_echo("version", "tc> version")?;
    if !echoed.contains("cli 0.1.0") {
        return Err(anyhow!("`version` did not reprint the banner:\n{echoed}"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Table
// ---------------------------------------------------------------------------

fn unit(pkg: &'static str, target: UnitTarget, filter: &'static str) -> Kind {
    Kind::Unit { pkg, target, filter }
}

fn source(file: &'static str, needle: &'static str) -> Kind {
    Kind::Source { file, needle, present: true }
}

fn source_absent(file: &'static str, needle: &'static str) -> Kind {
    Kind::Source { file, needle, present: false }
}

pub fn all() -> Vec<Scenario> {
    use Kind::{Cli, Live};
    use UnitTarget::{Bins, Lib};
    vec![
        Scenario {
            issue: 1,
            title: "host version checked when loading a plugin",
            kind: source("crates/cli-core/src/plugins.rs", "check_host_version"),
        },
        Scenario {
            issue: 2,
            title: "srv-standard mirrors the cli-standard layout",
            kind: source("crates/plugins/srv-standard/src/lib.rs", "mod handlers"),
        },
        Scenario { issue: 3, title: "muting a member silences them", kind: Live(s3_mute) },
        Scenario { issue: 4, title: "join notifications are pushed", kind: Live(s4_join_push) },
        Scenario { issue: 5, title: "omit @IP when the name is unique", kind: Live(s5_omit_ip) },
        Scenario { issue: 6, title: "`cd /` keeps the root name", kind: Live(s6_cd_root) },
        Scenario {
            issue: 7,
            title: "msg falls back to the editor",
            kind: source("crates/plugins/cli-standard/src/commands/msg.rs", "crate::editor::open"),
        },
        Scenario { issue: 8, title: "moderator count is per-mod", kind: Live(s8_mod_count) },
        Scenario { issue: 9, title: "`away off` clears presence", kind: Live(s9_away_off) },
        Scenario {
            issue: 10,
            title: "generated files carry and drop the cmd-gen tag",
            kind: source("crates/helper/cmd-gen/src/main.rs", "AUTO_GENERATED_TAG"),
        },
        Scenario {
            issue: 11,
            title: "srv-standard uses plugin entry points",
            kind: source("crates/plugins/srv-standard/src/lib.rs", "on_init_plugin"),
        },
        Scenario { issue: 12, title: "remote filesystem", kind: Live(s12_remote_fs) },
        Scenario {
            issue: 13,
            title: "`create_freq -n` makes a mod-free freq",
            kind: Live(s13_no_mod),
        },
        Scenario {
            issue: 14,
            title: "omit IP in command parameters",
            kind: Live(s14_omit_ip_params),
        },
        Scenario {
            issue: 15,
            title: "pushes arrive over the long connection",
            kind: Live(s15_push_no_poll),
        },
        Scenario {
            issue: 16,
            title: "show options reflects the real registry",
            kind: Cli(c16_show_options),
        },
        Scenario {
            issue: 17,
            title: "--tui flag",
            kind: source("crates/cli/src/main.rs", "--tui"),
        },
        Scenario {
            issue: 18,
            title: "workspaces are independent environments",
            kind: Cli(c18_workspaces),
        },
        Scenario { issue: 19, title: "notification coverage", kind: Live(s19_notify_full) },
        Scenario { issue: 20, title: "QUIET suppresses pushes", kind: Cli(c20_quiet) },
        Scenario { issue: 21, title: "upload/download a directory", kind: Live(s21_upload_dir) },
        Scenario { issue: 22, title: "scheduled messages", kind: Live(s22_schedule) },
        Scenario { issue: 23, title: "`show plugins`", kind: Cli(c23_show_plugins) },
        Scenario { issue: 24, title: "cannot call yourself", kind: Live(s24_call_self) },
        Scenario {
            issue: 25,
            title: "call only works inside a freq",
            kind: Live(s25_call_needs_freq),
        },
        Scenario { issue: 26, title: "ignore/unignore", kind: Live(s26_ignore) },
        Scenario { issue: 27, title: "session manager", kind: Cli(c27_sessions) },
        Scenario {
            issue: 28,
            title: "completions",
            kind: unit("cli", Bins, "tui::tests::completes_command_prefix"),
        },
        Scenario { issue: 29, title: "`disband -f`", kind: Live(s29_disband_force) },
        Scenario { issue: 30, title: "call cooldown", kind: Live(s30_call_cooldown) },
        Scenario {
            issue: 31,
            title: "namespace unload really unloads",
            kind: Cli(c31_namespace_cycle),
        },
        Scenario { issue: 32, title: "log on/off and levels", kind: Cli(c32_logs) },
        Scenario { issue: 33, title: "heartbeat command removed", kind: Cli(c33_no_heartbeat) },
        Scenario { issue: 34, title: "msg delivers", kind: Live(s34_msg) },
        Scenario {
            issue: 35,
            title: "`freq_info` defaults to the current freq",
            kind: Live(s35_freq_info_default),
        },
        Scenario {
            issue: 36,
            title: "remote name equal to a directory name",
            kind: Live(s36_name_clash),
        },
        Scenario { issue: 37, title: "`shell` command", kind: Cli(c37_shell) },
        Scenario { issue: 38, title: "more remote file commands", kind: Live(s38_more_fs) },
        Scenario {
            issue: 39,
            title: "TUI gates connection-dependent commands",
            kind: unit("cli", Bins, "tui::tests::form_action_blocked_when_not_connected"),
        },
        Scenario {
            issue: 40,
            title: "TUI gates connection-dependent commands",
            kind: unit("cli", Bins, "tui::tests::needs_connection_classifies_cloud_and_local"),
        },
        Scenario {
            issue: 41,
            title: "TUI menu entries are classified correctly",
            kind: unit("cli", Bins, "tui::tests::builtin_groups_hold_only_exit_and_info_dialogs"),
        },
        Scenario {
            issue: 42,
            title: "TUI confirms destructive commands",
            kind: unit("cli", Bins, "tui::tests::dangerous_command_opens_confirm_without_running"),
        },
        Scenario {
            issue: 43,
            title: "PREFER_COMMAND_LINE is honoured",
            kind: unit("cli", Bins, "tui::tests::effective_option_session_overrides_global"),
        },
        Scenario {
            issue: 44,
            title: "chat history scrolls",
            kind: unit("cli", Bins, "tui::tests::chat_offset_follows_bottom_then_backtracks"),
        },
        Scenario {
            issue: 45,
            title: "chat history scrolls",
            kind: unit("cli", Bins, "tui::tests::chat_scroll_clamps_at_zero"),
        },
        Scenario {
            issue: 46,
            title: "all commands reachable from the interface",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::registry_form_spec_matches_single_and_compound_commands",
            ),
        },
        Scenario {
            issue: 47,
            title: "registered option registry",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::completes_registered_option_prefix_case_insensitive",
            ),
        },
        Scenario {
            issue: 48,
            title: "completion popup window",
            kind: unit("cli", Bins, "tui::tests::completion_view_shows_all_when_fewer_than_view"),
        },
        Scenario {
            issue: 49,
            title: "REPL echoes the typed command",
            kind: unit("cli", Bins, "tests::repl_echo_line_prefixes_command"),
        },
        Scenario { issue: 50, title: "startup progress does not flicker", kind: kind_banner() },
        Scenario {
            issue: 51,
            title: "prefer-cli prefills instead of running",
            kind: unit("cli", Bins, "tui::tests::form_action_prefills_when_prefer_cli"),
        },
        Scenario {
            issue: 52,
            title: "modal width fits its title",
            kind: unit("cli", Bins, "tui::tests::info_dialog_button_is_centered_and_focused"),
        },
        Scenario {
            issue: 53,
            title: "history recall and popup scrolling",
            kind: unit("cli", Bins, "tui::tests::history_prev_recalls_older_commands"),
        },
        Scenario {
            issue: 54,
            title: "IPv4 clients reach the wildcard listener",
            kind: Live(s54_ipv4_reachable),
        },
        Scenario {
            issue: 55,
            title: "Tab accepts a completion",
            kind: unit("cli", Bins, "tui::tests::tab_accept_completion_keeps_focus_in_input"),
        },
        Scenario {
            issue: 56,
            title: "first RPC after connect does not abort",
            kind: Live(s56_first_rpc),
        },
        Scenario {
            issue: 57,
            title: "built-in help opens a modal",
            kind: unit("cli", Bins, "tui::tests::builtin_help_opens_modal_not_log"),
        },
        Scenario {
            issue: 58,
            title: "local-path completions",
            kind: unit("cli", Bins, "tui::tests::local_candidates_filters_and_marks_dirs"),
        },
        Scenario {
            issue: 59,
            title: "upload reports failure outside a freq",
            kind: Live(s59_upload_requires_freq),
        },
        Scenario {
            issue: 60,
            title: "help modal and Help menu",
            kind: unit("cli", Bins, "tui::tests::builtin_about_copyright_open_dialogs"),
        },
        Scenario {
            issue: 61,
            title: "debug auto-connect seed",
            kind: unit("cli", Bins, "tui::tests::nickname_is_hf_two_lowercase_letters"),
        },
        Scenario {
            issue: 62,
            title: "popup wheel scrolling",
            kind: unit("cli", Bins, "tui::tests::completion_window_follows_highlight_up"),
        },
        Scenario {
            issue: 63,
            title: "missing args open the form",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::missing_arg_command_opens_form_when_not_prefer_cli",
            ),
        },
        Scenario {
            issue: 64,
            title: "info modal fits content",
            kind: unit("cli", Bins, "tui::tests::enter_on_info_button_closes_dialog"),
        },
        Scenario {
            issue: 65,
            title: "kernel-level test injection",
            kind: unit(
                "edit-tui",
                Lib,
                "tui::testing_harness_tests::snapshot_reads_label_text_layout_and_focus",
            ),
        },
        Scenario {
            issue: 66,
            title: "commands run off the UI thread",
            kind: unit("cli", Bins, "tui::tests::command_dispatched_to_worker_runs_off_ui_thread"),
        },
        Scenario {
            issue: 67,
            title: "Ctrl+C interrupts a running command",
            kind: unit("cli", Bins, "tui::tests::fire_interrupt_signals_core_and_notifies"),
        },
        Scenario {
            issue: 68,
            title: "events pushed over the persistent connection",
            kind: Live(s68_push_login),
        },
        Scenario {
            issue: 69,
            title: "roster includes members already in the freq",
            kind: Live(s69_roster_after_join),
        },
        Scenario {
            issue: 70,
            title: "alternate-screen restore around subprocesses",
            kind: unit(
                "edit-tui",
                Lib,
                "tui::testing_harness_tests::force_full_redraw_emits_full_screen_output",
            ),
        },
        Scenario { issue: 71, title: "REPL banner and prompt", kind: Cli(c71_banner) },
        Scenario {
            issue: 72,
            title: "subcommand completion advances",
            kind: unit("cli", Bins, "tui::tests::accept_subcommand_advances_past_separator"),
        },
        Scenario {
            issue: 73,
            title: "results refresh without an extra keypress",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::background_refresh_stays_silent_but_typed_command_echoes",
            ),
        },
        Scenario {
            issue: 74,
            title: "dialog layout and credits",
            kind: unit("cli", Bins, "tui::tests::copyright_text_names_hfunction_author"),
        },
        Scenario {
            issue: 75,
            title: "dialog close button and scroll track",
            kind: unit("cli", Bins, "tui::tests::esc_through_kernel_closes_confirm_dialog"),
        },
        Scenario {
            issue: 76,
            title: "confirm button, completion, sessions, wheel",
            kind: unit("cli", Bins, "tui::tests::enter_on_confirm_button_confirms_dialog"),
        },
        Scenario {
            issue: 77,
            title: "terminal hook ABI alignment",
            kind: unit(
                "cli-core",
                Lib,
                "terminal_hooks::tests::hooks_run_when_registered_and_are_noop_when_cleared",
            ),
        },
        Scenario {
            issue: 213,
            title: "cli-first REPL dispatch runs the register_hook chain",
            kind: unit("cli-core", Lib, "run_commands::tests::cli_first_dispatch_runs_hook_chain"),
        },
        Scenario {
            issue: 214,
            title: "release ships the transparent icon and embeds it on Windows",
            kind: Kind::Unit {
                pkg: "tester",
                target: UnitTarget::Bins,
                filter: "issue::cases::issue_214::icon_assets_and_release_packaging",
            },
        },
        Scenario {
            issue: 214,
            title: "Windows host builds embed the application icon",
            kind: source("crates/cli/build.rs", "winresource"),
        },
        Scenario {
            issue: 215,
            title: "Ctrl+Z / Ctrl+Y undo and redo in the TUI prompt",
            kind: unit("cli", Bins, "tui::tests::ctrl_z_and_ctrl_y_undo_and_redo_the_input"),
        },
        Scenario {
            issue: 215,
            title: "Ctrl+Z / Ctrl+Y undo and redo in the GUI prompt",
            kind: unit("cli", Bins, "gui::imp::tests::ctrl_z_and_ctrl_y_undo_and_redo_the_prompt"),
        },
        Scenario {
            issue: 215,
            title: "GUI shows the root completion popup without an anchor",
            kind: unit("cli", Bins, "gui::imp::tests::root_completions_pop_without_an_anchor"),
        },
        Scenario {
            issue: 211,
            title: "moderation actions notify the operated-on target",
            kind: unit(
                "srv-standard",
                Lib,
                "handlers::moderation::tests::moderation_actions_notify_the_operated_target",
            ),
        },
        Scenario {
            issue: 212,
            title: "a disabled front-end reports it in plain localized text",
            kind: unit("cli", Bins, "frontend_msg::tests::debug_builds_name_the_cargo_feature"),
        },
        Scenario {
            issue: 212,
            title: "the disabled-front-end text goes through the host dictionary",
            kind: source("crates/cli/src/frontend_msg.rs", "cli.frontend.disabled"),
        },
        Scenario {
            issue: 210,
            title: "status bar drops the sound/quiet segment",
            kind: unit(
                "cli-standard",
                Lib,
                "statusbar::tests::compose_line_has_no_sound_or_quiet_segment",
            ),
        },
        Scenario {
            issue: 210,
            title: "status bar timestamp renders human or raw",
            kind: unit("cli-standard", Lib, "statusbar::tests::timestamp_renders_human_or_raw"),
        },
        Scenario {
            issue: 210,
            title: "a failed frequency join leaves the status-bar snapshot alone",
            kind: unit("cli", Bins, "tui::tests::failed_join_keeps_the_previous_freq_snapshot"),
        },
        Scenario {
            issue: 210,
            title: "clicking the status row toggles the timestamp",
            kind: unit("cli", Bins, "tui::tests::clicking_the_status_row_queues_a_clock_toggle"),
        },
        Scenario {
            issue: 210,
            title: "the wheel over the sidebar does not scroll the chat log",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::wheel_over_the_sidebar_does_not_scroll_the_chat_log",
            ),
        },
        Scenario {
            issue: 209,
            title: "inline option=value applies temporarily and is restored",
            kind: unit(
                "cli-core",
                Lib,
                "run_commands::tests::inline_options_apply_temporarily_and_restore",
            ),
        },
        Scenario {
            issue: 209,
            title: "unknown inline option is rejected",
            kind: unit(
                "cli-core",
                Lib,
                "run_commands::tests::run_command_rejects_unknown_inline_option",
            ),
        },
        Scenario {
            issue: 209,
            title: "bare input routing follows PREFER_NAKED_COMMANDS",
            kind: unit(
                "cli",
                Bins,
                "input_route::tests::plain_input_is_a_message_when_naked_commands_are_off",
            ),
        },
        Scenario {
            issue: 209,
            title: "TUI submit routes bare input to message or command",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::bare_input_is_a_literal_message_when_naked_commands_are_off",
            ),
        },
        Scenario {
            issue: 209,
            title: "inline option prefix keeps builtin detection",
            kind: unit("cli", Bins, "tui::tests::inline_option_prefix_keeps_builtin_detection"),
        },
        Scenario {
            issue: 209,
            title: "msg without text opens a multi-line form",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::msg_without_text_opens_multiline_form_unless_external_editor_is_preferred",
            ),
        },
        Scenario {
            issue: 209,
            title: "multi-line form inserts newlines and submits on Ctrl+Enter",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::multiline_form_field_inserts_newlines_and_ctrl_enter_submits",
            ),
        },
        Scenario {
            issue: 215,
            title: "command YAML aliases route to the real subcommand",
            kind: unit(
                "cli-standard",
                Lib,
                "alias_tests::yaml_aliases_route_to_the_real_subcommand",
            ),
        },
        Scenario {
            issue: 208,
            title: "savedInstance put/get/list/delete round-trip under saved_instances/",
            kind: unit("tc-common", Lib, "saved_instance_tests::put_get_list_delete_round_trip"),
        },
        Scenario {
            issue: 208,
            title: "savedInstance clears only the target plugin folder",
            kind: unit(
                "tc-common",
                Lib,
                "saved_instance_tests::clear_removes_the_whole_plugin_folder",
            ),
        },
        Scenario {
            issue: 208,
            title: "core savedInstance hooks round-trip and clear per plugin",
            kind: unit(
                "cli-core",
                Lib,
                "saved_instances::tests::hooks_round_trip_under_the_base_and_clear_only_that_plugin",
            ),
        },
        Scenario {
            issue: 208,
            title: "received messages are saved to cli-standard savedInstance",
            kind: unit(
                "cli-core",
                Lib,
                "saved_instances::tests::received_messages_are_recorded_under_cli_standard_and_capped",
            ),
        },
        Scenario {
            issue: 208,
            title: "closing a session marks the user offline but keeps freq membership",
            kind: unit(
                "srv-standard",
                Lib,
                "saved_state_tests::session_close_marks_offline_keeps_membership_and_notifies_others",
            ),
        },
        Scenario {
            issue: 208,
            title: "offline notification backlog survives and keeps order",
            kind: unit(
                "srv-standard",
                Lib,
                "saved_state_tests::offline_backlog_is_kept_and_flush_preserves_order_on_failure",
            ),
        },
        Scenario {
            issue: 208,
            title: "server state and backlog round-trip; restored users start offline",
            kind: unit(
                "srv-standard",
                Lib,
                "saved_state_tests::saved_state_round_trips_and_restores_users_offline",
            ),
        },
        Scenario {
            issue: 208,
            title: "session lifecycle events reach registered callbacks",
            kind: unit(
                "srv-core",
                Lib,
                "sessions::tests::session_event_reaches_registered_callbacks",
            ),
        },
        Scenario {
            issue: 208,
            title: "plugin terminate is declared in the std command tree",
            kind: source("crates/plugins/cli-standard/commands.yaml", "name: terminate"),
        },
        Scenario {
            issue: 208,
            title: "background no longer sends leave_freq",
            kind: source_absent(
                "crates/plugins/cli-standard/src/commands/background.rs",
                "rpc(\"leave_freq\"",
            ),
        },
        Scenario {
            issue: 208,
            title: "macros are saved into cli-standard savedInstance",
            kind: source("crates/cli-core/src/macros.rs", "SAVED_MACROS_KEY"),
        },
        Scenario {
            issue: 208,
            title: "plugin terminate clears the saved instance",
            kind: source(
                "crates/plugins/cli-standard/src/commands/plugin/terminate.rs",
                "saved_instance_clear",
            ),
        },
        Scenario {
            issue: 78,
            title: "license dialog shows flat text",
            kind: unit("cli", Bins, "tui::tests::builtin_license_opens_plain_dialog"),
        },
        Scenario {
            issue: 79,
            title: "LICENSE uses ASCII quotes",
            kind: source_absent("LICENSE", "\u{201c}"),
        },
        Scenario {
            issue: 80,
            title: "roster is fresh after kick",
            kind: Live(s80_roster_after_kick),
        },
        Scenario {
            issue: 81,
            title: "focus returns to the input after accepting",
            kind: unit("cli", Bins, "tui::tests::refocus_after_accept_returns_focus_to_input"),
        },
        Scenario {
            issue: 82,
            title: "sidebar marks the current session",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::reconcile_parses_session_list_current_and_background",
            ),
        },
        Scenario {
            issue: 83,
            title: "collapsible sidebar sections",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::sidebar_section_header_collapses_and_expands_on_click",
            ),
        },
        Scenario {
            issue: 84,
            title: "sidebar headers keep their colour",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::registry_sidebar_renders_sections_and_dispatches_snapshot",
            ),
        },
        Scenario {
            issue: 85,
            title: "arg positions do not suggest every command",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::no_command_names_after_command_without_arg_source",
            ),
        },
        Scenario {
            issue: 86,
            title: "repaint after an external subprocess",
            kind: unit("cli", Bins, "tui::tests::tui_frame_snapshot_reads_sidebar_without_tty"),
        },
        Scenario {
            issue: 87,
            title: "plugin grouping and sidebar insert",
            kind: unit("cli", Bins, "tui::tests::append_entry_to_input_adds_space_separated_name"),
        },
        Scenario {
            issue: 88,
            title: "generated tags and cmd-gen routing",
            kind: unit(
                "cli-core",
                Lib,
                "registered_commands::tests::hidden_command_is_not_listed_as_completion",
            ),
        },
        Scenario {
            issue: 89,
            title: "silence scoped to background refreshes",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::info_command_prints_to_log_when_prefer_cli_and_pops_dialog_otherwise",
            ),
        },
        Scenario {
            issue: 90,
            title: "no leaked background-refresh lines",
            kind: unit("cli", Bins, "tui::tests::drain_background_honors_silent_flag"),
        },
        Scenario {
            issue: 91,
            title: "form tests do not race on shared stubs",
            kind: unit("cli", Bins, "tui::tests::form_argv_join_omits_empty_password"),
        },
        Scenario {
            issue: 92,
            title: "minimal example plugin",
            kind: source("crates/plugins/example/src/lib.rs", "tc_complete_arg"),
        },
        Scenario {
            issue: 93,
            title: "global routing and registry teardown",
            kind: unit(
                "cli-core",
                Lib,
                "plugins::tests::global_command_table_registers_and_unregisters",
            ),
        },
        Scenario {
            issue: 94,
            title: "unload clears cached menu groups",
            kind: unit("cli", Bins, "tui::tests::plugin_mutation_always_schedules_plugin_refresh"),
        },
        Scenario {
            issue: 95,
            title: "completion from the core registry",
            kind: unit("cli", Bins, "tests::repl_custom_arg_routes_to_plugin_callback"),
        },
        Scenario {
            issue: 96,
            title: "help/about do not fall through",
            kind: unit("cli", Bins, "tui::tests::unknown_command_is_not_builtin"),
        },
        Scenario {
            issue: 97,
            title: "`sleep` is not a host built-in",
            kind: unit(
                "cli-core",
                Lib,
                "registered_commands::tests::builtin_commands_listed_without_owner",
            ),
        },
        Scenario {
            issue: 98,
            title: "REPL stays on the main screen",
            kind: unit("cli", Bins, "tui::tests::builtin_exit_sets_flag"),
        },
        Scenario {
            issue: 99,
            title: "flags are not positional args",
            kind: unit(
                "cli-core",
                Lib,
                "registered_commands::tests::flags_do_not_occupy_positional_arg_index",
            ),
        },
        Scenario {
            issue: 100,
            title: "unload leaves no stale candidates",
            kind: unit(
                "cli-core",
                Lib,
                "registered_commands::tests::detach_keeps_namespace_prefix_routing_and_completion",
            ),
        },
        Scenario {
            issue: 101,
            title: "namespace mount does not read namespaces.txt",
            kind: unit(
                "cli-core",
                Lib,
                "plugins::tests::loaded_but_unmounted_is_not_routable_until_mounted",
            ),
        },
        Scenario {
            issue: 102,
            title: "dialog completion keeps focus",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::dialog_mouse_accept_completion_returns_focus_to_dialog_input",
            ),
        },
        Scenario {
            issue: 103,
            title: "Chinese/English i18n",
            kind: unit(
                "cli-core",
                Lib,
                "i18n::tests::register_and_translate_picks_language_with_fallbacks",
            ),
        },
        Scenario {
            issue: 104,
            title: "clap about/help are localized",
            kind: unit(
                "cli-standard",
                Lib,
                "i18n_tests::help_metadata_entries_lookup_both_languages",
            ),
        },
        Scenario {
            issue: 105,
            title: "internal batches are not rejected as busy",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::silent_background_job_keeps_marker_after_completion",
            ),
        },
        Scenario {
            issue: 106,
            title: "locale auto-detection in Chinese",
            kind: unit("cli-core", Lib, "i18n::tests::parse_value_recognizes_chinese_aliases"),
        },
        Scenario {
            issue: 107,
            title: "legacy load/unload marked deprecated",
            kind: unit(
                "cli-standard",
                Lib,
                "i18n_tests::deprecated_legacy_about_entries_both_languages",
            ),
        },
        Scenario {
            issue: 108,
            title: "mounted namespaces marked with `*`",
            kind: unit("cli", Bins, "tui::tests::sidebar_plugin_namespace_marks_active_with_star"),
        },
        Scenario {
            issue: 109,
            title: "unused example plugins removed",
            kind: source_absent("crates/plugins/ai-glm/Cargo.toml", "name"),
        },
        Scenario {
            issue: 110,
            title: "plugin-local translations.toml",
            kind: unit("cli-standard", Lib, "i18n_tests::four_language_lookup_sample"),
        },
        Scenario {
            issue: 111,
            title: "restart reloads runtime state",
            kind: unit("cli-core", Lib, "restart::tests::request_sets_flag_then_take_clears_once"),
        },
        Scenario {
            issue: 112,
            title: "content-addressed upload",
            kind: unit("srv-standard", Lib, "storage::tests::store_chunk_rejects_mismatched_hash"),
        },
        Scenario {
            issue: 113,
            title: "shell capture and finish line",
            kind: unit(
                "cli-standard",
                Lib,
                "commands::shell::tests::finish_line_formats_three_decimal_seconds_and_return_code",
            ),
        },
        Scenario {
            issue: 114,
            title: "headless no-pty test gate",
            kind: unit("cli", Bins, "tui::tests::tui_frame_snapshot_reads_sidebar_without_tty"),
        },
        Scenario {
            issue: 115,
            title: "VFS persisted across sessions",
            kind: Live(s115_persist_across_sessions),
        },
        Scenario {
            issue: 116,
            title: "regression: deprecated about entries",
            kind: unit(
                "cli-standard",
                Lib,
                "i18n_tests::deprecated_legacy_about_entries_both_languages",
            ),
        },
        Scenario {
            issue: 117,
            title: "regression: mounted namespace star",
            kind: unit("cli", Bins, "tui::tests::reconcile_plugins_from_core_marks_active_state"),
        },
        Scenario {
            issue: 118,
            title: "detach keeps prefix routing",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::reconcile_plugins_from_core_clears_stale_star_after_detach",
            ),
        },
        Scenario {
            issue: 119,
            title: "collapse glyph under CJK titles",
            kind: unit("cli", Bins, "tui::tests::section_header_text_keeps_glyph_for_cjk_title"),
        },
        Scenario {
            issue: 120,
            title: "static option-value completion",
            kind: unit(
                "cli-core",
                Lib,
                "registered_options::tests::builtin_language_and_yesno_seeds_have_static_values",
            ),
        },
        Scenario {
            issue: 121,
            title: "namespace alias subcommand completion",
            kind: unit(
                "cli-core",
                Lib,
                "registered_commands::tests::list_subcommands_expands_namespace_alias_to_top_level",
            ),
        },
        Scenario {
            issue: 122,
            title: "clap help follows LANGUAGE at runtime",
            kind: unit("cli", Bins, "tests::i18n_lookup_en_zh_and_fallback"),
        },
        Scenario {
            issue: 123,
            title: "Japanese and Traditional Chinese dictionaries",
            kind: unit("cli-standard", Lib, "i18n_tests::zh_tw_and_ja_entries_populated"),
        },
        Scenario {
            issue: 125,
            title: "release archives classify docs",
            kind: source(".github/workflows/release.yml", "docs/user"),
        },
        Scenario {
            issue: 126,
            title: "tester crate and cargo aliases",
            kind: source(".cargo/config.toml", "runTest"),
        },
        Scenario {
            issue: 127,
            title: "protos and i18n-build restructure",
            kind: source("crates/protos/standard-protos/Cargo.toml", "standard-protos"),
        },
        Scenario {
            issue: 128,
            title: "tester never launches tc-client",
            kind: source_absent("crates/tester/src/main.rs", "tc-client"),
        },
        Scenario {
            issue: 129,
            title: "tester builds the workspace first",
            kind: source("crates/tester/src/main.rs", "\"--workspace\""),
        },
        Scenario {
            issue: 130,
            title: "AES-256 transport encryption",
            kind: unit("net-frame", Lib, "tests::encrypted_roundtrip_hides_plaintext"),
        },
        Scenario {
            issue: 131,
            title: "ls does not glue the type letter to the name",
            kind: Live(s131_ls_marks_dirs_with_a_slash),
        },
        Scenario {
            issue: 132,
            title: "unset option is not an unknown key",
            kind: Cli(c132_absent_keys),
        },
        Scenario {
            issue: 147,
            title: "server access refusal explains itself to the client",
            kind: Live(s147_refusal_reaches_the_client),
        },
        Scenario {
            issue: 153,
            title: "msg completion excludes the current user",
            kind: unit("cli", Bins, "tui::tests::member_completion_excludes_own_nickname"),
        },
        Scenario {
            issue: 154,
            title: "built info shows detached hash instead of no branch",
            kind: unit(
                "cli",
                Bins,
                "tests::branch_label_strips_prefix_and_falls_back_to_detached_hash",
            ),
        },
        Scenario {
            issue: 156,
            title: "QUIET mutes pushes but not the user's own command result",
            kind: unit("cli-core", Lib, "print_content::tests::own_command_output_survives_quiet"),
        },
        Scenario {
            issue: 155,
            title: "missing translation falls back to generic text without leaking the key",
            kind: unit("cli-core", Lib, "i18n::tests::missing_key_never_echoes_the_key"),
        },
        Scenario {
            issue: 157,
            title: "Up/Down drive completion; Shift+Up/Down walk history",
            kind: unit("cli", Bins, "tui::tests::arrow_keys_split_completion_from_history"),
        },
        Scenario {
            issue: 159,
            title: "registered options expose owner and description",
            kind: unit(
                "cli-core",
                Lib,
                "registered_options::tests::detailed_rows_expose_owner_and_description",
            ),
        },
        Scenario {
            issue: 160,
            title: "Windows-style aliases route to the file-operation commands",
            kind: Live(s160_windows_aliases),
        },
        Scenario {
            issue: 162,
            title: "server shutdown notice maps to a friendly client message",
            kind: unit(
                "cli-core",
                Lib,
                "network::tests::shutdown_frame_maps_to_the_server_message",
            ),
        },
        Scenario {
            issue: 179,
            title: "tcmd scaffolds client and server plugin templates",
            kind: unit(
                "tcmd",
                Bins,
                "scaffold::tests::cli_scaffold_creates_commented_templates_and_registers_member",
            ),
        },
        Scenario {
            issue: 161,
            title: "srv-core exports run the before/on/after hook chain",
            kind: unit(
                "srv-core",
                Lib,
                "channels::tests::has_channel_handler_runs_registered_after_hook",
            ),
        },
        Scenario {
            issue: 163,
            title: "tcsrvinit supports optional port and portable data dir mode",
            kind: unit(
                "srv",
                Bins,
                "init::tests::port_and_data_dir_merge_and_unknown_mode_is_rejected",
            ),
        },
        Scenario {
            issue: 149,
            title: "project conventions live in AGENTS.md",
            kind: source("AGENTS.md", "conventions"),
        },
        Scenario {
            issue: 150,
            title: "per-issue tests split REPL and TUI scenarios",
            kind: source("crates/tester/src/issue/scenarios.rs", "pub enum Frontend"),
        },
        Scenario {
            issue: 151,
            title: "sweep record for the closed checklist items",
            kind: source("docs/checklist-status.md", "#149-#151"),
        },
        Scenario {
            issue: 152,
            title: "four-language dictionary completeness",
            kind: unit("cli-standard", Lib, "i18n_tests::four_language_lookup_sample"),
        },
        Scenario {
            issue: 158,
            title: "interpolated messages use formatted strings",
            kind: unit(
                "cli-core",
                Lib,
                "i18n::tests::register_and_translate_picks_language_with_fallbacks",
            ),
        },
        Scenario {
            issue: 164,
            title: "plugin search order: exe/plugins, exe, data dir",
            kind: source("crates/cli-core/src/plugins.rs", "add_path(dir.join(\"plugins\"))"),
        },
        Scenario {
            issue: 165,
            title: "rc files: #If mode gates and brace blocks",
            kind: unit("cli", Bins, "rc::tests::mode_gate_applies_to_next_command_or_block"),
        },
        Scenario {
            issue: 166,
            title: "PORTABLE keeps the data dir under the cwd",
            kind: source("crates/plugins/cli-standard/src/local.rs", "PORTABLE"),
        },
        Scenario {
            issue: 167,
            title: "source and mksource rc-file commands",
            kind: source("crates/plugins/cli-standard/src/commands/mksource.rs", "mksource"),
        },
        Scenario {
            issue: 168,
            title: "LOGLEVEL option and log file under the data dir",
            kind: source("crates/plugins/cli-standard/src/lib.rs", "LOGLEVEL"),
        },
        Scenario {
            issue: 169,
            title: "one enable-tui flag and commands.yaml command type",
            kind: source("crates/cli/src/tui_off.rs", "enable-tui"),
        },
        Scenario {
            issue: 170,
            title: "shared helpers live once in tc-common",
            kind: source("crates/tc-common/src/lib.rs", "pub fn expand_path"),
        },
        Scenario {
            issue: 171,
            title: "deprecated pb_len removed from PluginMetadata",
            kind: source_absent("crates/cli-core-types/src/plugins.rs", "pb_len"),
        },
        Scenario {
            issue: 172,
            title: "startup state is visible to plugins while rc runs",
            kind: source("crates/cli/src/main.rs", "set_startup_state"),
        },
        Scenario {
            issue: 173,
            title: "sidebar entries register click and double-click actions",
            kind: unit(
                "cli",
                Bins,
                "tui::tests::sidebar_section_header_collapses_and_expands_on_click",
            ),
        },
        Scenario {
            issue: 174,
            title: "sidebar/statusbar toggles and alias rename",
            kind: source("crates/plugins/cli-standard/src/menu.rs", "#174"),
        },
        Scenario {
            issue: 175,
            title: "unified file picker style and simple connect form",
            kind: source("crates/plugins/cli-standard/src/forms.rs", "LOCAL_PATH"),
        },
        Scenario {
            issue: 176,
            title: "smaller binaries via fat LTO and stripping",
            kind: source("Cargo.toml", "lto = \"fat\""),
        },
        Scenario {
            issue: 177,
            title: "remote edit locks, view does not lock",
            kind: source("crates/plugins/srv-standard/src/handlers/fs/mod.rs", "handle_lock_file"),
        },
        Scenario {
            issue: 178,
            title: "packets.yaml grouping with a generated packets.lock",
            kind: source(
                "crates/plugins/srv-standard/src/lib.rs",
                "packets_lock_matches_generated_table",
            ),
        },
        Scenario {
            issue: 180,
            title: "translation plugins load data-dir dictionaries",
            kind: unit(
                "translation-cli",
                Lib,
                "dict::tests::parse_dict_reads_entries_and_rejects_empty_keys",
            ),
        },
        Scenario {
            issue: 181,
            title: "tcpm registry, install and remove over channels",
            kind: unit("tcpm-srv", Lib, "registry::tests::list_install_and_remove_roundtrip"),
        },
        Scenario {
            issue: 182,
            title: "tcpm update channels and reserved core names",
            kind: source("crates/plugins/cli-standard/src/commands/tcpm/update.rs", "nightly"),
        },
        Scenario {
            issue: 183,
            title: "the website lives in its own repository",
            kind: source("docs/client/user/README.md", "terminal-chat-web"),
        },
        Scenario {
            issue: 184,
            title: "feedback endpoint option and crash recall",
            kind: source("crates/plugins/cli-standard/src/commands/feedback.rs", "FEEDBACK"),
        },
        Scenario {
            issue: 185,
            title: "enable-gui window and the three-build matrix",
            kind: source("crates/cli/src/gui.rs", "eframe"),
        },
        Scenario {
            issue: 186,
            title: "README and three-layer docs kept in sync",
            kind: source("docs/client/user/README.md", "gui.md"),
        },
        Scenario {
            issue: 216,
            title: "release workflow includes a native Linux ARM64 build",
            kind: Kind::Unit {
                pkg: "tester",
                target: UnitTarget::Bins,
                filter: "issue::cases::issue_216::release_workflow_builds_linux_arm64",
            },
        },
        Scenario {
            issue: 217,
            title: "SECURITY.md and CONTRIBUTING.md are complete and linked",
            kind: Kind::Unit {
                pkg: "tester",
                target: UnitTarget::Bins,
                filter: "issue::cases::issue_217::security_and_contributing_docs_are_complete",
            },
        },
        Scenario {
            issue: 218,
            title: "release workflow can backfill assets for an existing tag",
            kind: Kind::Unit {
                pkg: "tester",
                target: UnitTarget::Bins,
                filter: "issue::cases::issue_218::release_workflow_can_backfill_existing_tag",
            },
        },
    ]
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

fn kind_banner() -> Kind {
    // The startup animation is replaced by a plain banner; the REPL must not
    // leave progress artefacts in the transcript.
    Kind::Cli(|c: &mut Client| {
        // The banner may still be streaming when the REPL is ready, so wait for
        // it instead of sampling the transcript once.
        let text = c.wait("Terminal Chat Starting", std::time::Duration::from_secs(10))?;
        for artefact in ["100%", "Downloading", "Fetching"] {
            if text.contains(artefact) {
                return Err(anyhow!("startup left {artefact:?} in the transcript:\n{text}"));
            }
        }
        Ok(())
    })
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
                seen.insert((scenario.issue, scenario.title)),
                "issue #{} lists the scenario {:?} twice",
                scenario.issue,
                scenario.title
            );
        }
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
