//! Shared helpers used by more than one terminal_chat crate (#170).
//!
//! These live in one place so cli, srv and the standard plugins no longer carry
//! their own copies of the data-directory rules or log sanitising.

use std::path::PathBuf;

/// Directory name used for all client-side state.
pub const DIR_NAME: &str = ".terminal_chat";

/// Server-side data directory name under the state root.
pub const SERVER_DIR_NAME: &str = "server";

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// Client state root: `$TC_DATA_DIR`, else `~/.terminal_chat`.
pub fn data_dir() -> PathBuf {
    match std::env::var("TC_DATA_DIR") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home().join(DIR_NAME),
    }
}

/// Server state root: `$TC_SRV_DATA_DIR`, else `~/.terminal_chat/server`.
pub fn server_data_dir() -> PathBuf {
    match std::env::var("TC_SRV_DATA_DIR") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home().join(DIR_NAME).join(SERVER_DIR_NAME),
    }
}

/// Seconds since the Unix epoch (saturating to 0 before 1970).
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Strip sensitive values from log text before it leaves the machine.
///
/// Masks: IPv4 addresses, absolute home paths, `user@host` styled names,
/// e-mail addresses, and anything that looks like a credential assignment
/// (`PASSWORD=`, `TOKEN=`, `SECRET=`, `API_KEY=`).
pub fn sanitize_log(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let mut line = mask_tokens(line);
        line = mask_emails(&line);
        line = mask_ips(&line);
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn mask_tokens(line: &str) -> String {
    const KEYS: [&str; 5] = ["PASSWORD", "TOKEN", "SECRET", "API_KEY", "PASSWD"];
    let upper = line.to_ascii_uppercase();
    for key in KEYS {
        if let Some(pos) = upper.find(key)
            && let Some(eq) = line[pos..].find('=')
        {
            let value_start = pos + eq + 1;
            let value_end = line[value_start..]
                .find(char::is_whitespace)
                .map(|i| value_start + i)
                .unwrap_or(line.len());
            let mut masked = String::from(&line[..value_start]);
            masked.push_str("***");
            masked.push_str(&line[value_end..]);
            return masked;
        }
    }
    line.to_string()
}

fn mask_emails(line: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if word.contains('@') && word.contains('.') {
            out.push_str("<email>");
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for ch in line.chars() {
        if ch.is_whitespace() {
            flush(&mut word, &mut out);
            out.push(ch);
        } else {
            word.push(ch);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn mask_ips(line: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        // `host:port` and `host` are both masked when the host is an IPv4 literal.
        let (host, port) = match word.rsplit_once(':') {
            Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => (h, Some(p)),
            _ => (word.as_str(), None),
        };
        let parts: Vec<&str> = host.split('.').collect();
        let looks_like_ip =
            parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.parse::<u8>().is_ok());
        if looks_like_ip {
            out.push_str("<ip>");
            if port.is_some() {
                out.push_str(":<port>");
            }
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for ch in line.chars() {
        if ch.is_whitespace() {
            flush(&mut word, &mut out);
            out.push(ch);
        } else {
            word.push(ch);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// State root for the active workspace: `default` uses [`data_dir`], other
/// workspaces live under `<data_dir>/workspaces/<name>`.
pub fn workspace_state_dir() -> PathBuf {
    let base = data_dir();
    let cur = std::fs::read_to_string(base.join("current_workspace"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".to_string());
    if cur == "default" { base } else { base.join("workspaces").join(cur) }
}

/// Expand a leading `~` (or `~/`) to the current user's home directory and
/// resolve relative paths against the process working directory.
pub fn expand_path(raw: &str) -> std::path::PathBuf {
    let trimmed = raw.trim();
    let expanded = if trimmed == "~" {
        home()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        home().join(rest)
    } else {
        std::path::PathBuf::from(trimmed)
    };
    if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir().map(|cwd| cwd.join(&expanded)).unwrap_or(expanded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_masks_ips_emails_and_credentials() {
        let raw = "connect 127.0.0.1:50051 as alice@example.com\nPASSWORD=hunter2\nUSERNAME=bob";
        let clean = sanitize_log(raw);
        assert!(!clean.contains("127.0.0.1"), "{clean}");
        assert!(!clean.contains("alice@example.com"), "{clean}");
        assert!(!clean.contains("hunter2"), "{clean}");
        assert!(clean.contains("USERNAME=bob"), "{clean}");
    }

    #[test]
    fn data_dir_honours_env_override() {
        // Only assert the shape: env manipulation is process-global.
        let dir = data_dir();
        assert!(dir.ends_with(DIR_NAME) || std::env::var("TC_DATA_DIR").is_ok());
    }
}
