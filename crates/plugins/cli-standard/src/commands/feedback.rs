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
    let built =
        format!("{}@{}", option_env!("GIT_COMMIT_HASH").unwrap_or("unknown"), built_info_branch());
    format!(
        "system={} {} client_version={} server_version={} built={} plugins=[{}]\nendpoint={}\ncontent={}\n--- log tail (sanitized) ---\n{sanitized_log}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        env!("CARGO_PKG_VERSION"),
        server_version(),
        built,
        plugins.join(","),
        target.as_deref().unwrap_or("server-only"),
        content
    )
}

/// Git branch the client was built from, or `unknown` for tarball builds.
fn built_info_branch() -> &'static str {
    option_env!("GIT_BRANCH").filter(|b| !b.is_empty()).unwrap_or("unknown")
}

/// Server version from the live `status` channel, or a reason it is missing.
///
/// Feedback must stay usable with no server connected, so this never fails the
/// report: it degrades to `offline` / `unknown`.
fn server_version() -> String {
    if !crate::connection::is_connected() {
        return "offline".to_string();
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_default();
    match crate::connection::rpc::<_, protos::connection::session::StatusResponse>(
        "status",
        &protos::connection::session::StatusRequest { nonce },
    ) {
        Ok(resp) if !resp.server_version.is_empty() => resp.server_version,
        Ok(_) => "unknown".to_string(),
        Err(_) => "unknown".to_string(),
    }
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
    is_tui_mode() != 0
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_carries_versions_and_degrades_without_a_server() {
        let report = collect_report("hello");
        assert!(report.contains("system="), "{report}");
        assert!(report.contains("client_version="), "{report}");
        // No server in a unit test: the field must still be present and honest.
        assert!(
            report.contains("server_version=offline") || report.contains("server_version=unknown"),
            "{report}"
        );
        assert!(report.contains("built="), "{report}");
        assert!(report.contains("content=hello"), "{report}");
        assert!(report.contains("--- log tail (sanitized) ---"), "{report}");
    }

    #[test]
    fn report_marks_the_real_endpoint_or_server_only() {
        let report = collect_report("x");
        assert!(
            report.contains("endpoint=server-only") || report.contains("endpoint=http"),
            "{report}"
        );
    }
}
