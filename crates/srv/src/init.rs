//! Startup configuration (`tcsrvinit.toml`).
//!
//! Two files are consulted, and for every key the later one wins:
//!
//! 1. `<data dir>/tcsrvinit.toml` — `TC_SRV_DATA_DIR`, else `~/.terminal_chat/server`,
//!    the same root the log files and the plugin state use.
//! 2. `./tcsrvinit.toml` — the working directory, so one deployment can run with
//!    a different plugin set or access list without touching the data volume.
//!
//! ```toml
//! [plugins]
//! load = ["srv_standard"]        # absent or empty falls back to srv_standard
//!
//! [access]
//! mode = "allow"                 # off (default) | deny | allow
//! ips = ["10.0.0.0/8", "127.0.0.1"]
//! password = "secret"            # optional connection password
//!
//! [certificate]
//! cert = "/etc/terminal_chat/server.pem"   # PEM leaf + optional intermediates
//! key = "/etc/terminal_chat/server-key.pem" # PKCS#8 private key
//! ```
//!
//! Without any file the server behaves exactly as before this module existed:
//! one plugin, everybody may connect.
//!
//! The file is read once at startup. An unreadable value is a hard error: a
//! typo in an allow list must stop the server instead of silently turning into
//! "allow everyone".

use std::net::IpAddr;
use std::path::PathBuf;

use serde::Deserialize;

use crate::logging;

/// File name looked up in both locations.
pub const INIT_FILE: &str = "tcsrvinit.toml";

/// Plugin loaded when the file does not name one.
pub const DEFAULT_PLUGIN: &str = "srv_standard";

/// Where the server keeps its data directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DataDirMode {
    /// `TC_SRV_DATA_DIR` when set, else `~/.terminal_chat/server`.
    #[default]
    NonPortable,
    /// A `terminal_chat` directory next to the running executable.
    Portable,
}

impl DataDirMode {
    fn parse(raw: &str) -> Result<DataDirMode, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "portable" => Ok(DataDirMode::Portable),
            "non_portable" | "non-portable" => Ok(DataDirMode::NonPortable),
            other => Err(format!("unknown data_dir `{other}` (use portable or non_portable)")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DataDirMode::NonPortable => "non_portable",
            DataDirMode::Portable => "portable",
        }
    }
}

/// Who may open a TCP connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Every peer is accepted.
    #[default]
    Off,
    /// Listed peers are dropped, everybody else is accepted.
    Deny,
    /// Only listed peers are accepted; loopback is always accepted.
    Allow,
}

impl Mode {
    fn parse(raw: &str) -> Result<Mode, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "none" => Ok(Mode::Off),
            "deny" | "blacklist" | "block" => Ok(Mode::Deny),
            "allow" | "whitelist" => Ok(Mode::Allow),
            other => Err(format!("unknown access mode `{other}` (use off, deny or allow)")),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Deny => "deny",
            Mode::Allow => "allow",
        }
    }
}

/// One entry of `ips`, either a single address or a `/prefix` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cidr {
    base: IpAddr,
    prefix: u8,
}

impl Cidr {
    pub fn parse(raw: &str) -> Result<Cidr, String> {
        let text = raw.trim();
        if text.is_empty() {
            return Err("empty address".to_string());
        }
        let (addr, prefix) = match text.split_once('/') {
            Some((addr, prefix)) => (addr.trim(), Some(prefix.trim())),
            None => (text, None),
        };
        let addr: IpAddr = addr.parse().map_err(|_| format!("`{text}` is not an IP address"))?;
        // A dual-stack listener reports IPv4 peers as `::ffff:a.b.c.d`; fold them
        // to plain IPv4 so one written rule matches both forms.
        let base = normalize(addr);
        let max = if base.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            Some(prefix) => prefix
                .parse::<u8>()
                .map_err(|_| format!("`{text}`: `{prefix}` is not a prefix length"))?,
            None => max,
        };
        if prefix > max {
            return Err(format!("`{text}`: /{prefix} is longer than the /{max} limit here"));
        }
        Ok(Cidr { base, prefix })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.base, normalize(ip)) {
            (IpAddr::V4(base), IpAddr::V4(ip)) => {
                let mask = if self.prefix == 0 { 0 } else { u32::MAX << (32 - self.prefix) };
                u32::from(base) & mask == u32::from(ip) & mask
            }
            (IpAddr::V6(base), IpAddr::V6(ip)) => {
                let mask = if self.prefix == 0 { 0 } else { u128::MAX << (128 - self.prefix) };
                u128::from(base) & mask == u128::from(ip) & mask
            }
            // A v4 rule never matches a native v6 peer; `::ffff:` peers were
            // folded above, so this really is a different address family.
            _ => false,
        }
    }
}

/// Access policy after merging both files.
#[derive(Debug, Clone, Default)]
pub struct Access {
    pub mode: Mode,
    pub rules: Vec<Cidr>,
    /// Optional shared password required after the encrypted handshake.
    pub password: Option<String>,
}

impl Access {
    pub fn allows(&self, peer: IpAddr) -> bool {
        let peer = normalize(peer);
        match self.mode {
            Mode::Off => true,
            Mode::Deny => !self.rules.iter().any(|rule| rule.contains(peer)),
            Mode::Allow => peer.is_loopback() || self.rules.iter().any(|rule| rule.contains(peer)),
        }
    }

    fn describe(&self) -> String {
        let rules: Vec<String> =
            self.rules.iter().map(|rule| format!("{}/{}", rule.base, rule.prefix)).collect();
        format!(
            "mode={}{} password={}",
            self.mode.as_str(),
            if rules.is_empty() { String::new() } else { format!(" ips=[{}]", rules.join(", ")) },
            if self.password.is_some() { "set" } else { "off" }
        )
    }
}

/// Optional server certificate presented to clients during the handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateConfig {
    pub cert: PathBuf,
    pub key: PathBuf,
}

impl CertificateConfig {
    fn describe(&self) -> String {
        format!("cert={} key={}", self.cert.display(), self.key.display())
    }
}

/// Merged startup configuration.
#[derive(Debug, Clone, Default)]
pub struct InitConfig {
    pub plugins: Vec<String>,
    pub access: Access,
    /// Optional certificate paths; both must be present together.
    pub certificate: Option<CertificateConfig>,
    /// Optional listen port from the startup file. `--port` and `SRV_PORT`
    /// still take precedence over this value.
    pub port: Option<u16>,
    pub data_dir_mode: DataDirMode,
    /// Files that were actually read, in the order they were applied.
    pub sources: Vec<PathBuf>,
}

impl InitConfig {
    pub fn describe(&self) -> String {
        let sources = if self.sources.is_empty() {
            "no init file".to_string()
        } else {
            self.sources.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(" + ")
        };
        format!(
            "plugins=[{}] access={{ {} }} certificate={{{} }} port={} data_dir={} from {}",
            self.plugins.join(", "),
            self.access.describe(),
            self.certificate
                .as_ref()
                .map(CertificateConfig::describe)
                .unwrap_or_else(|| "none".to_string()),
            self.port.map(|p| p.to_string()).unwrap_or_else(|| "default".to_string()),
            self.data_dir_mode.as_str(),
            sources
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    plugins: Option<RawPlugins>,
    access: Option<RawAccess>,
    port: Option<u16>,
    data_dir: Option<String>,
    certificate: Option<RawCertificate>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlugins {
    load: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAccess {
    mode: Option<String>,
    ips: Option<Vec<String>>,
    password: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCertificate {
    cert: Option<String>,
    key: Option<String>,
}

/// Candidate files in the order they are applied (later overrides earlier).
/// Read the startup configuration; an invalid file aborts startup.
///
/// The working-directory file is inspected first so `data_dir = "portable"`
/// can redirect the primary lookup to the directory next to the executable.
/// The data-dir file is applied first, then the working-directory file, so
/// the working-directory file still wins per key.
pub fn load() -> Result<InitConfig, String> {
    let cwd = PathBuf::from(INIT_FILE);
    let hint = data_dir_hint(&cwd)?;
    let data_path = logging::resolve_data_dir(hint).join(INIT_FILE);
    let mut paths = vec![data_path.clone()];
    if data_path != cwd {
        paths.push(cwd);
    }
    load_from(&paths)
}

/// Read only `data_dir` from one candidate file; missing file means default.
fn data_dir_hint(path: &PathBuf) -> Result<DataDirMode, String> {
    let text = match tc_config::read_to_string(path)? {
        Some(text) => text,
        None => return Ok(DataDirMode::default()),
    };
    let raw: RawFile = toml::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
    match raw.data_dir {
        Some(raw_mode) => DataDirMode::parse(&raw_mode),
        None => Ok(DataDirMode::default()),
    }
}

/// Same as [`load`] but with explicit candidates, for tests.
fn load_from(paths: &[PathBuf]) -> Result<InitConfig, String> {
    let mut plugins: Option<Vec<String>> = None;
    let mut mode: Option<String> = None;
    let mut ips: Option<Vec<String>> = None;
    let mut password: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut data_dir: Option<String> = None;
    let mut cert_path: Option<String> = None;
    let mut key_path: Option<String> = None;
    let mut sources = Vec::new();

    for path in paths {
        let text = match tc_config::read_to_string(path)? {
            Some(text) => text,
            None => continue,
        };
        let raw: RawFile =
            toml::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
        if let Some(plugins_file) = raw.plugins {
            if let Some(load) = plugins_file.load {
                plugins = Some(load);
            }
        }
        if let Some(p) = raw.port {
            if p == 0 {
                return Err(format!("{}: `port` must be between 1 and 65535", path.display()));
            }
            port = Some(p);
        }
        if let Some(d) = raw.data_dir {
            data_dir = Some(d);
        }
        if let Some(access_file) = raw.access {
            if let Some(mode_file) = access_file.mode {
                mode = Some(mode_file);
            }
            if let Some(ips_file) = access_file.ips {
                ips = Some(ips_file);
            }
            if let Some(password_file) = access_file.password {
                password = Some(password_file);
            }
        }
        if let Some(certificate_file) = raw.certificate {
            if let Some(cert) = certificate_file.cert {
                cert_path = Some(cert);
            }
            if let Some(key) = certificate_file.key {
                key_path = Some(key);
            }
        }
        sources.push(path.clone());
    }

    let plugins = normalize_plugins(plugins.unwrap_or_default());
    let mode = match mode {
        Some(raw) => Mode::parse(&raw)?,
        None if ips.as_ref().is_some_and(|list| !list.is_empty()) => {
            return Err(format!("{INIT_FILE}: `[access].ips` is set but `mode` is missing"));
        }
        None => Mode::Off,
    };
    let mut rules = Vec::new();
    for (index, raw) in ips.unwrap_or_default().iter().enumerate() {
        let rule =
            Cidr::parse(raw).map_err(|err| format!("{INIT_FILE}: [access].ips[{index}]: {err}"))?;
        rules.push(rule);
    }

    if let Some(raw) = &password {
        if raw.trim().is_empty() {
            return Err(format!("{INIT_FILE}: [access].password must be non-empty"));
        }
    }

    let data_dir_mode = match data_dir {
        Some(raw) => DataDirMode::parse(&raw)?,
        None => DataDirMode::default(),
    };

    let certificate = match (cert_path, key_path) {
        (None, None) => None,
        (Some(cert), Some(key)) => {
            if cert.trim().is_empty() || key.trim().is_empty() {
                return Err(format!("{INIT_FILE}: [certificate].cert and .key must be non-empty"));
            }
            Some(CertificateConfig { cert: PathBuf::from(cert), key: PathBuf::from(key) })
        }
        _ => {
            return Err(format!("{INIT_FILE}: [certificate] requires both `cert` and `key`"));
        }
    };

    Ok(InitConfig {
        plugins,
        access: Access { mode, rules, password },
        certificate,
        port,
        data_dir_mode,
        sources,
    })
}

/// `srv-standard` and `srv_standard` name the same library; keep one spelling.
fn normalize_plugins(raw: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in raw {
        let name = name.trim().replace('-', "_");
        if name.is_empty() || out.contains(&name) {
            continue;
        }
        out.push(name);
    }
    if out.is_empty() {
        out.push(DEFAULT_PLUGIN.to_string());
    }
    out
}

fn normalize(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
        v4 => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn write(dir: &std::path::Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, body).unwrap();
        path
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tc_srv_init_{tag}_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_files_fall_back_to_one_plugin_and_no_filter() {
        let cfg = load_from(&[PathBuf::from("/nonexistent/tcsrvinit.toml")]).unwrap();
        assert_eq!(cfg.plugins, vec![DEFAULT_PLUGIN.to_string()]);
        assert_eq!(cfg.access.mode, Mode::Off);
        assert!(cfg.access.allows(Ipv4Addr::new(203, 0, 113, 9).into()));
        assert!(cfg.sources.is_empty());
    }

    #[test]
    fn port_and_data_dir_merge_and_unknown_mode_is_rejected() {
        let dir = temp_dir("portmode");
        let first = write(&dir, "first.toml", "port = 60000\n");
        let second = write(&dir, "second.toml", "data_dir = \"portable\"\n");
        let cfg = load_from(&[first, second]).unwrap();
        assert_eq!(cfg.port, Some(60000));
        assert_eq!(cfg.data_dir_mode, DataDirMode::Portable);
        assert_eq!(cfg.data_dir_mode.as_str(), "portable");

        let bad = write(&dir, "bad.toml", "data_dir = \"usb\"\n");
        assert!(load_from(&[bad]).unwrap_err().contains("unknown data_dir"));

        let zero = write(&dir, "zero.toml", "port = 0\n");
        assert!(load_from(&[zero]).unwrap_err().contains("port"));

        let over: Result<u16, _> = "70000".parse();
        assert!(over.is_err());
    }

    #[test]
    fn empty_plugin_list_falls_back_to_standard() {
        let dir = temp_dir("empty");
        let path = write(&dir, INIT_FILE, "[plugins]\nload = []\n");
        let cfg = load_from(&[path]).unwrap();
        assert_eq!(cfg.plugins, vec![DEFAULT_PLUGIN.to_string()]);
    }

    #[test]
    fn plugin_names_are_deduplicated_and_dash_insensitive() {
        let cfg = normalize_plugins(vec![
            " srv-standard ".to_string(),
            "srv_standard".to_string(),
            "other-plugin".to_string(),
        ]);
        assert_eq!(cfg, vec!["srv_standard".to_string(), "other_plugin".to_string()]);
    }

    #[test]
    fn later_file_wins_per_field() {
        let dir = temp_dir("overlay");
        let data = write(
            &dir,
            "data.toml",
            "[plugins]\nload = [\"a\"]\n[access]\nmode = \"deny\"\nips = [\"1.2.3.4\"]\n",
        );
        let cwd = write(&dir, "cwd.toml", "[plugins]\nload = [\"b\"]\n");
        let cfg = load_from(&[data, cwd]).unwrap();
        assert_eq!(cfg.plugins, vec!["b".to_string()]);
        // `[access]` only exists in the first file, so it survives the overlay.
        assert_eq!(cfg.access.mode, Mode::Deny);
        assert!(!cfg.access.allows(Ipv4Addr::new(1, 2, 3, 4).into()));
        assert!(cfg.access.allows(Ipv4Addr::new(1, 2, 3, 5).into()));
        assert_eq!(cfg.sources.len(), 2);
    }

    #[test]
    fn ips_without_mode_is_an_error() {
        let dir = temp_dir("nomode");
        let path = write(&dir, INIT_FILE, "[access]\nips = [\"1.2.3.4\"]\n");
        let err = load_from(&[path]).unwrap_err();
        assert!(err.contains("mode"), "{err}");
    }

    #[test]
    fn unknown_mode_and_bad_cidr_are_errors() {
        let dir = temp_dir("bad");
        let path = write(&dir, INIT_FILE, "[access]\nmode = \"sometimes\"\n");
        assert!(load_from(&[path]).unwrap_err().contains("sometimes"));

        let path = write(&dir, "bad.toml", "[access]\nmode = \"deny\"\nips = [\"10.0.0.0/33\"]\n");
        let err = load_from(&[path]).unwrap_err();
        assert!(err.contains("[access].ips[0]"), "{err}");
    }

    #[test]
    fn cidr_matching_covers_v4_blocks_and_exact_hosts() {
        let block = Cidr::parse("10.0.0.0/8").unwrap();
        assert!(block.contains(Ipv4Addr::new(10, 255, 1, 2).into()));
        assert!(!block.contains(Ipv4Addr::new(11, 0, 0, 1).into()));
        let host = Cidr::parse("192.168.1.7").unwrap();
        assert!(host.contains(Ipv4Addr::new(192, 168, 1, 7).into()));
        assert!(!host.contains(Ipv4Addr::new(192, 168, 1, 8).into()));
        let all = Cidr::parse("0.0.0.0/0").unwrap();
        assert!(all.contains(Ipv4Addr::new(8, 8, 8, 8).into()));
        let v6 = Cidr::parse("2001:db8::/32").unwrap();
        assert!(v6.contains("2001:db8:1::1".parse::<IpAddr>().unwrap()));
        assert!(!v6.contains("2001:db9::1".parse::<IpAddr>().unwrap()));
    }

    #[test]
    fn v4_rules_match_v4_mapped_peers() {
        let rule = Cidr::parse("10.1.0.0/16").unwrap();
        let mapped: IpAddr = Ipv6Addr::from(Ipv4Addr::new(10, 1, 2, 3).to_ipv6_mapped()).into();
        assert!(rule.contains(mapped));
        let access = Access { mode: Mode::Deny, rules: vec![rule], password: None };
        assert!(!access.allows(mapped));
    }

    #[test]
    fn allow_mode_always_accepts_loopback() {
        let access = Access {
            mode: Mode::Allow,
            rules: vec![Cidr::parse("10.0.0.0/8").unwrap()],
            password: None,
        };
        assert!(access.allows(Ipv4Addr::LOCALHOST.into()));
        assert!(access.allows(Ipv6Addr::LOCALHOST.into()));
        assert!(!access.allows(Ipv4Addr::new(203, 0, 113, 1).into()));
    }

    #[test]
    fn certificate_requires_both_paths_and_merges_across_files() {
        let dir = temp_dir("cert");
        let first = write(&dir, "first.toml", "[certificate]\ncert = \"a.pem\"\n");
        let second = write(&dir, "second.toml", "[certificate]\nkey = \"a-key.pem\"\n");
        let cfg = load_from(&[first, second]).unwrap();
        let cert = cfg.certificate.expect("certificate config");
        assert_eq!(cert.cert, PathBuf::from("a.pem"));
        assert_eq!(cert.key, PathBuf::from("a-key.pem"));

        let only_cert = write(&dir, "only_cert.toml", "[certificate]\ncert = \"a.pem\"\n");
        let err = load_from(&[only_cert]).unwrap_err();
        assert!(err.contains("[certificate]"), "{err}");

        let partial = write(&dir, "partial.toml", "[certificate]\ncert = \"\"\nkey = \"k\"\n");
        assert!(load_from(&[partial]).unwrap_err().contains("non-empty"));
    }

    #[test]
    fn deny_mode_does_not_spare_loopback() {
        let access = Access {
            mode: Mode::Deny,
            rules: vec![Cidr::parse("127.0.0.1").unwrap()],
            password: None,
        };
        assert!(!access.allows(Ipv4Addr::LOCALHOST.into()));
    }

    #[test]
    fn optional_password_is_merged_and_rejects_empty() {
        let dir = temp_dir("password");
        let first = write(&dir, "first.toml", "[access]\npassword = \"old\"\n");
        let second = write(&dir, "second.toml", "[access]\npassword = \"new\"\n");
        let cfg = load_from(&[first, second]).unwrap();
        assert_eq!(cfg.access.password.as_deref(), Some("new"));
        assert!(cfg.describe().contains("password=set"));
        assert!(!cfg.describe().contains("new"));

        let blank = write(&dir, "blank.toml", "[access]\npassword = \"   \"\n");
        let err = load_from(&[blank]).unwrap_err();
        assert!(err.contains("[access].password"), "{err}");
    }
}
