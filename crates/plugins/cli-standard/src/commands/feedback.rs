// feedback.rs
// Send feedback
use crate::LIB;
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use safer_ffi::prelude::*;

pub struct FeedbackCommand;

impl FeedbackCommand {
    #[allow(unused_variables)]
    pub fn execute(&self, content: Option<String>) -> Result<()> {
        let lib = LIB.get().expect("`cli-core` not initialized");
        cli_core_macros::load_core_symbols!(lib, print_content);
        let content = match content {
            Some(c) if !c.trim().is_empty() => c,
            _ => return Err(anyhow!("{}", crate::tr("std.err.misc.empty_feedback"))),
        };
        let target = crate::connection::read_global("FEEDBACK").map(|v| v.to_string());
        let log_hint = std::env::var("HOME")
            .map(|h| format!("{h}/.terminal_chat/logs/"))
            .unwrap_or_else(|_| "logs/".to_string());
        let report = format!(
            "pid={} os={} arch={} client_version={} server_version=unknown build_info={} plugins=loaded log_dir={} endpoint={} content={}",
            std::process::id(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            env!("CARGO_PKG_VERSION"),
            option_env!("GIT_BRANCH").unwrap_or("unknown"),
            log_hint,
            target.as_deref().unwrap_or("server-only"),
            content
        );
        // Delivery rules (#184): FEEDBACK set -> website upload + mirror to the
        // connected server; FEEDBACK unset -> server only, and fail directly when
        // no server is connected.
        let url = target.as_deref().filter(|u| !u.is_empty());
        let connected = crate::connection::is_connected();
        let mut delivered = false;
        if let Some(url) = url {
            match post_report(url, &report) {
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
                content,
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
        Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            status.lines().next().unwrap_or("bad response").to_string(),
        ))
    }
}

impl CommandExecutor for FeedbackCommand {
    fn name(&self) -> &'static str {
        "feedback"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let content = matches.get_one::<String>("content").cloned();
        self.execute(content)
    }
}
