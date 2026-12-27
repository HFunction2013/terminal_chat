//! Server logging: stdout plus a per-process file under the data directory.
//!
//! Every run writes `<data>/logs/<YYYY-MM-DD>/<pid>-<HHMMSS>.log`, so a server
//! that was started hours ago can still be inspected after the terminal that
//! hosted it is gone. The data directory is `TC_SRV_DATA_DIR` when set and
//! `$HOME/.terminal_chat/server` otherwise, matching where the server plugin
//! keeps its persisted state.
//!
//! Level comes from `TC_SRV_LOG_LEVEL` (`error`, `warn`, `info`, `verbose`,
//! `silly`; default `info`). The file receives the same lines that reach
//! stdout, filtered by level; errors are never filtered out.

use crate::init::DataDirMode;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Environment variable that overrides the server data directory.
pub const DATA_ENV: &str = "TC_SRV_DATA_DIR";
/// Environment variable that sets the log level.
pub const LEVEL_ENV: &str = "TC_SRV_LOG_LEVEL";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Error,
    Warn,
    Info,
    Verbose,
    Silly,
}

impl Level {
    fn tag(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Warn => "WARN",
            Level::Info => "INFO",
            Level::Verbose => "VERBOSE",
            Level::Silly => "SILLY",
        }
    }

    fn parse(raw: &str) -> Option<Level> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "error" | "err" => Some(Level::Error),
            "warn" | "warning" => Some(Level::Warn),
            "info" => Some(Level::Info),
            "verbose" | "debug" => Some(Level::Verbose),
            "silly" | "trace" => Some(Level::Silly),
            _ => None,
        }
    }
}

static LEVEL: OnceLock<Level> = OnceLock::new();
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static SINK: LazyLock<Mutex<Option<File>>> = LazyLock::new(|| Mutex::new(None));

/// Create the log file for this process and remember its path.
pub fn init() {
    let level = std::env::var(LEVEL_ENV).ok().and_then(|v| Level::parse(&v)).unwrap_or(Level::Info);
    let _ = LEVEL.set(level);

    let (date, clock) = split_now();
    let dir = data_dir().join("logs").join(date);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(format!("{}-{clock}.log", std::process::id()));
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
        *SINK.lock().unwrap() = Some(file);
        write_line(Level::Info, &format!("[srv] log file: {}", path.display()));
    }
}

/// Append one line. Always echoes to stdout; the file only when the level is
/// enabled, so a quiet level still gives an operator live feedback.
pub fn log(level: Level, message: &str) {
    println!("{message}");
    if level <= *LEVEL.get().unwrap_or(&Level::Info) {
        write_line(level, message);
    }
}

fn write_line(level: Level, message: &str) {
    let mut guard = SINK.lock().unwrap();
    if let Some(file) = guard.as_mut() {
        let (_, clock) = split_now();
        let _ = writeln!(file, "{} {:<7} {}", clock, level.tag(), message);
        let _ = file.flush();
    }
}

/// Resolve the data directory for `mode` without installing it.
///
/// `Portable` puts a `terminal_chat` folder next to the running executable;
/// `NonPortable` keeps the `TC_SRV_DATA_DIR` / `~/.terminal_chat/server` rule.
pub(crate) fn resolve_data_dir(mode: DataDirMode) -> PathBuf {
    let exe = std::env::current_exe().ok();
    let env = std::env::var(DATA_ENV).ok();
    resolve_data_dir_for(mode, exe.as_deref(), env.as_deref())
}

/// Pure resolver for tests: `portable` ignores `TC_SRV_DATA_DIR` and uses
/// `<exe dir>/terminal_chat`; non-portable prefers a non-empty env override.
fn resolve_data_dir_for(
    mode: DataDirMode,
    exe: Option<&std::path::Path>,
    env: Option<&str>,
) -> PathBuf {
    match mode {
        DataDirMode::Portable => exe
            .and_then(|exe| exe.parent().map(|dir| dir.join("terminal_chat")))
            .unwrap_or_else(|| PathBuf::from("terminal_chat")),
        DataDirMode::NonPortable => {
            if let Some(dir) = env.filter(|d| !d.trim().is_empty()) {
                return PathBuf::from(dir);
            }
            tc_common::server_data_dir()
        }
    }
}

#[cfg(test)]
mod portable_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn portable_uses_directory_next_to_executable_and_ignores_env() {
        let exe = Path::new("/opt/tc/bin/tcsrv");
        assert_eq!(
            resolve_data_dir_for(DataDirMode::Portable, Some(exe), Some("/tmp/ignored")),
            PathBuf::from("/opt/tc/bin/terminal_chat")
        );
        assert_eq!(
            resolve_data_dir_for(DataDirMode::Portable, None, None),
            PathBuf::from("terminal_chat")
        );
    }

    #[test]
    fn non_portable_prefers_non_empty_env_override() {
        let exe = Path::new("/opt/tc/bin/tcsrv");
        assert_eq!(
            resolve_data_dir_for(DataDirMode::NonPortable, Some(exe), Some("/var/tc")),
            PathBuf::from("/var/tc")
        );
        assert_eq!(
            resolve_data_dir_for(DataDirMode::NonPortable, Some(exe), Some("")),
            tc_common::server_data_dir()
        );
    }
}

/// Install the resolved data directory before logging is initialized.
pub(crate) fn set_data_dir(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

pub(crate) fn data_dir() -> PathBuf {
    if let Some(dir) = DATA_DIR.get() {
        return dir.clone();
    }
    resolve_data_dir(DataDirMode::NonPortable)
}

/// Current UTC date (`YYYY-MM-DD`) and clock (`HHMMSS`) without pulling in a
/// date library; the server only needs a stable directory and file name.
fn split_now() -> (String, String) {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let clock = format!("{:02}{:02}{:02}", rem / 3600, (rem % 3600) / 60, rem % 60);
    (format!("{year:04}-{month:02}-{day:02}"), clock)
}

/// Days since 1970-01-01 → (year, month, day), Howard Hinnant's algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `srv_log!(Level::Info, "…")`: log at a level, formatting lazily.
macro_rules! srv_log {
    ($level:expr, $($arg:tt)*) => {
        $crate::logging::log($level, &format!($($arg)*))
    };
}
pub(crate) use srv_log;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_from_days_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_347), (2022, 12, 21));
        assert_eq!(civil_from_days(19_349), (2022, 12, 23));
        assert_eq!(civil_from_days(20_000), (2024, 10, 4));
    }

    #[test]
    fn level_ordering_keeps_errors_always_visible() {
        assert!(Level::Error < Level::Info);
        assert!(Level::Info < Level::Verbose);
        assert_eq!(Level::parse("SILLY"), Some(Level::Silly));
        assert_eq!(Level::parse("nonsense"), None);
    }
}
