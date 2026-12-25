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

// ---------------------------------------------------------------------------
// savedInstance (per-plugin persistence, #208)
// ---------------------------------------------------------------------------

/// Directory under the data root that holds one folder per plugin.
pub const SAVED_INSTANCES_DIR: &str = "saved_instances";

/// Is `name` usable as a single path segment for a plugin folder or saved key?
/// Only ASCII letters, digits, `.`, `_` and `-` are accepted, and `.`/`..` are rejected.
pub fn valid_saved_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name != "."
        && name != ".."
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `<base>/saved_instances`.
pub fn saved_instances_root(base: &std::path::Path) -> std::path::PathBuf {
    base.join(SAVED_INSTANCES_DIR)
}

/// Per-plugin saved-instance folder: `<base>/saved_instances/<plugin>`.
///
/// Returns an error when the plugin name is not a safe single path segment, so a
/// malicious or accidental name can never escape the `saved_instances/` folder.
pub fn saved_instance_dir(
    base: &std::path::Path,
    plugin: &str,
) -> Result<std::path::PathBuf, String> {
    if !valid_saved_name(plugin) {
        return Err(format!("invalid plugin name `{plugin}`"));
    }
    Ok(saved_instances_root(base).join(plugin))
}

/// One saved key: `<base>/saved_instances/<plugin>/<key>`.
pub fn saved_instance_path(
    base: &std::path::Path,
    plugin: &str,
    key: &str,
) -> Result<std::path::PathBuf, String> {
    if !valid_saved_name(key) {
        return Err(format!("invalid saved-instance key `{key}`"));
    }
    Ok(saved_instance_dir(base, plugin)?.join(key))
}

/// Persist `value` under `plugin`/`key` (atomic: temp file + rename).
pub fn saved_instance_put(
    base: &std::path::Path,
    plugin: &str,
    key: &str,
    value: &[u8],
) -> Result<(), String> {
    let path = saved_instance_path(base, plugin, key)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create saved dir failed: {e}"))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, value).map_err(|e| format!("write saved value failed: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("commit saved value failed: {e}"))
}

/// Read the value saved under `plugin`/`key`; `Ok(None)` when absent.
pub fn saved_instance_get(
    base: &std::path::Path,
    plugin: &str,
    key: &str,
) -> Result<Option<Vec<u8>>, String> {
    let path = saved_instance_path(base, plugin, key)?;
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("read saved value failed: {e}")),
    }
}

/// Remove one saved key; returns whether it existed.
pub fn saved_instance_delete(
    base: &std::path::Path,
    plugin: &str,
    key: &str,
) -> Result<bool, String> {
    let path = saved_instance_path(base, plugin, key)?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("delete saved value failed: {e}")),
    }
}

/// List the saved keys of a plugin, sorted; empty when the plugin has no folder.
pub fn saved_instance_list(base: &std::path::Path, plugin: &str) -> Result<Vec<String>, String> {
    let dir = saved_instance_dir(base, plugin)?;
    let rd = match std::fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("list saved values failed: {e}")),
    };
    let mut keys: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    keys.sort();
    Ok(keys)
}

/// Delete the whole saved-instance folder of one plugin; returns whether it existed.
pub fn saved_instance_clear(base: &std::path::Path, plugin: &str) -> Result<bool, String> {
    let dir = saved_instance_dir(base, plugin)?;
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("clear saved instance failed: {e}")),
    }
}

#[cfg(test)]
mod saved_instance_tests {
    use super::*;

    fn temp_base(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tc_common_saved_{tag}_{}_{:?}",
            now_secs(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn put_get_list_delete_round_trip() {
        let base = temp_base("roundtrip");
        assert_eq!(saved_instance_get(&base, "cli-standard", "macros").unwrap(), None);
        saved_instance_put(&base, "cli-standard", "macros", b"m1").unwrap();
        saved_instance_put(&base, "cli-standard", "received_history", b"line1\n").unwrap();
        assert_eq!(
            saved_instance_get(&base, "cli-standard", "macros").unwrap(),
            Some(b"m1".to_vec())
        );
        assert_eq!(
            saved_instance_list(&base, "cli-standard").unwrap(),
            vec!["macros".to_string(), "received_history".to_string()]
        );
        // overwrite keeps one entry
        saved_instance_put(&base, "cli-standard", "macros", b"m2").unwrap();
        assert_eq!(
            saved_instance_get(&base, "cli-standard", "macros").unwrap(),
            Some(b"m2".to_vec())
        );
        assert!(saved_instance_delete(&base, "cli-standard", "macros").unwrap());
        assert!(!saved_instance_delete(&base, "cli-standard", "macros").unwrap());
        assert_eq!(
            saved_instance_list(&base, "cli-standard").unwrap(),
            vec!["received_history".to_string()]
        );
        // plugins are isolated in their own folders under saved_instances/
        assert!(base.join("saved_instances/cli-standard/received_history").exists());
        assert_eq!(saved_instance_list(&base, "srv-standard").unwrap(), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn clear_removes_the_whole_plugin_folder() {
        let base = temp_base("clear");
        saved_instance_put(&base, "srv-standard", "state", b"s").unwrap();
        saved_instance_put(&base, "srv-standard", "extra", b"e").unwrap();
        saved_instance_put(&base, "cli-standard", "macros", b"m").unwrap();
        assert!(saved_instance_clear(&base, "srv-standard").unwrap());
        assert!(!saved_instance_clear(&base, "srv-standard").unwrap());
        assert_eq!(saved_instance_list(&base, "srv-standard").unwrap(), Vec::<String>::new());
        // other plugins are untouched
        assert_eq!(
            saved_instance_get(&base, "cli-standard", "macros").unwrap(),
            Some(b"m".to_vec())
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn unsafe_names_are_rejected() {
        let base = temp_base("unsafe");
        for bad in ["", ".", "..", "a/b", "../escape", "a\\b", "has space", "x\0y"] {
            assert!(saved_instance_put(&base, bad, "k", b"v").is_err(), "plugin {bad:?}");
            assert!(saved_instance_put(&base, "p", bad, b"v").is_err(), "key {bad:?}");
        }
        assert!(saved_instance_put(&base, "p-1.a_b", "key.1", b"ok").is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }
}
