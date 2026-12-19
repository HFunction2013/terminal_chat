// feedback.rs
// Send feedback
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use safer_ffi::prelude::*;

pub struct FeedbackCommand;

/// Collected report: sanitized, no credentials or absolute home paths beyond
/// the log *directory* hint.
fn collect_report(content: &str) -> String {
    let data = crate::local::state_dir();
    let log_dir = data.join("logs");
    let log_tail = latest_log_tail(&log_dir, 200);
    let sanitized_log = tc_common::sanitize_log(&log_tail);
    let plugins = loaded_plugins(&data.join("plugins"));
    let target = crate::connection::read_global("FEEDBACK").map(|v| v.to_string());
    format!(
        "system={} {} client_version={} server_version=unknown built={} plugins=[{}]\nendpoint={}\ncontent={}\n--- log tail (sanitized) ---\n{sanitized_log}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        env!("CARGO_PKG_VERSION"),
        option_env!("GIT_COMMIT_HASH").unwrap_or("unknown"),
        plugins.join(","),
        target.as_deref().unwrap_or("server-only"),
        content
    )
}

/// Tail of the newest log file (bounded by lines, not bytes).
fn latest_log_tail(dir: &std::path::Path, lines: usize) -> String {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return String::new();
    };
    let mut newest: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("log") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(modified) = meta.modified() else { continue };
        if newest.as_ref().is_none_or(|(t, _)| modified > *t) {
            newest = Some((modified, path));
        }
    }
    let Some((_, path)) = newest else {
        return String::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return String::new();
    };
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    all[start..].join("\n")
}

/// Names of plugin shared libraries present in the plugin directory.
fn loaded_plugins(dir: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let ext = path.extension().and_then(|s| s.to_str())?;
            let is_lib = matches!(ext, "dll" | "so" | "dylib");
            if is_lib { path.file_stem().map(|s| s.to_string_lossy().to_string()) } else { None }
        })
        .collect();
    names.sort();
    names
}

/// Whether the host currently runs the TUI front-end.
fn is_tui_mode() -> bool {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, is_tui_mode);
    unsafe { is_tui_mode() != 0 }
}

impl FeedbackCommand {
    fn pending_path() -> std::path::PathBuf {
        crate::local::state_dir().join(crate::local::PENDING_FEEDBACK_FILE)
    }

    /// `feedback --confirm`: deliver a staged report (TUI confirmation or crash recall).
    pub fn confirm(&self) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        let path = Self::pending_path();
        let report = std::fs::read_to_string(&path)
            .map_err(|_| anyhow!("{}", crate::tr("std.err.misc.no_pending_feedback")))?;
        self.deliver(&report, "")?;
        let _ = std::fs::remove_file(&path);
        print_content(&crate::tr("std.prompt.misc.feedback_thanks").into());
        Ok(())
    }

    /// `feedback --cancel`: drop a staged report without sending it.
    pub fn cancel(&self) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        let _ = std::fs::remove_file(Self::pending_path());
        print_content(&crate::tr("std.prompt.misc.feedback_discarded").into());
        Ok(())
    }

    fn deliver(&self, report: &str, content: &str) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        let target = crate::connection::read_global("FEEDBACK").map(|v| v.to_string());
        // Delivery rules (#184): FEEDBACK set -> website upload + mirror to the
        // connected server; FEEDBACK unset -> server only, and fail directly when
        // no server is connected.
        let url = target.as_deref().filter(|u| !u.is_empty());
        let connected = crate::connection::is_connected();
        let mut delivered = false;
        if let Some(url) = url {
            match post_report(url, report) {
                Ok(()) => {
                    delivered = true;
                    print_content(&crate::tr("std.prompt.misc.feedback_sent").into());
                }
                Err(e) => {
                    print_content(&safer_ffi::String::from(format!("feedback upload failed: {e}")))
                }
            }
        }
        if connected {
            let req = protos::feedback::FeedbackRequest {
                content: if content.is_empty() { report.to_string() } else { content.to_string() },
                client_version: env!("CARGO_PKG_VERSION").to_string(),
                system: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            };
            match crate::connection::rpc::<_, protos::feedback::FeedbackResponse>(
                "send_feedback",
                &req,
            ) {
                Ok(resp) if resp.success => delivered = true,
                Ok(resp) => print_content(&safer_ffi::String::from(format!(
                    "server rejected feedback: {}",
                    resp.message
                ))),
                Err(e) => {
                    print_content(&safer_ffi::String::from(format!("server feedback failed: {e}")))
                }
            }
        } else if url.is_none() {
            return Err(anyhow!(
                "feedback failed: no server connected and FEEDBACK endpoint is unset"
            ));
        }
        if !delivered {
            return Err(anyhow!("feedback delivery failed"));
        }
        let path = crate::local::state_dir().join(crate::local::FEEDBACK_FILE);
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        writeln!(f, "{report}")?;
        Ok(())
    }

    pub fn execute(&self, content: Option<String>, confirmed: bool, cancel: bool) -> Result<()> {
        if cancel {
            return self.cancel();
        }
        if confirmed {
            return self.confirm();
        }
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        let content = match content {
            Some(c) if !c.trim().is_empty() => c,
            _ => return Err(anyhow!("{}", crate::tr("std.err.misc.empty_feedback"))),
        };
        let report = collect_report(&content);
        // TUI asks before collecting/leaving the screen; REPL sends immediately.
        if is_tui_mode() {
            std::fs::write(Self::pending_path(), &report)?;
            print_content(&crate::tr("std.prompt.misc.feedback_pending").into());
            return Ok(());
        }
        self.deliver(&report, &content)?;
        print_content(&crate::tr("std.prompt.misc.feedback_thanks").into());
        Ok(())
    }
}

/// Minimal plain-HTTP POST (http://host[:port]/path) so feedback works without TLS deps.
fn post_report(url: &str, body: &str) -> std::io::Result<()> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    let rest = url.strip_prefix("http://").ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "only http:// supported")
    })?;
    let (host_port, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let addr =
        if host_port.contains(':') { host_port.to_string() } else { format!("{host_port}:80") };
    let mut stream = TcpStream::connect(addr)?;
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes())?;
    let mut status = String::new();
    let mut buf = [0u8; 64];
    let n = stream.read(&mut buf)?;
    status.push_str(&String::from_utf8_lossy(&buf[..n]));
    if status.contains(" 2") {
        Ok(())
    } else {
        Err(std::io::Error::other(status.lines().next().unwrap_or("bad response").to_string()))
    }
}

impl CommandExecutor for FeedbackCommand {
    fn name(&self) -> &'static str {
        "feedback"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let content = matches.get_one::<String>("content").cloned();
        let confirmed = matches.get_flag("confirm");
        let cancel = matches.get_flag("cancel");
        self.execute(content, confirmed, cancel)
    }
}
