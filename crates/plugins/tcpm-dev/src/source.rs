//! Where a plugin registry comes from (`tcpm-dev`, #181).
//!
//! Resolution order:
//!
//! 1. `TC_TCPM_REGISTRY` environment variable (used by tests and CI).
//! 2. the `REGISTRY` global option (`setg REGISTRY <value>`);
//! 3. nothing — there is no built-in default registry.
//!
//! Accepted values:
//!
//! * a local directory (`/srv/registry`, `./registry`) — read directly;
//! * a GitHub repository (`https://github.com/O/R`, `github.com/O/R`,
//!   `gh:O/R`) — the `plugins-<os>-<arch>.tar.gz` release asset of the newest
//!   release is downloaded with the `gh` CLI and cached locally.
//!
//! GitHub access always goes through `gh`, never a hand-rolled HTTP client.

use anyhow::{Context, Result, bail};
use cli_core_macros::load_core_symbols;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A resolved registry source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Source {
    /// A directory holding `plugins/<name>/<version>/...`.
    Local(PathBuf),
    /// A GitHub repository publishing a platform plugin bundle.
    GitHub(String),
    /// No registry configured.
    Unset,
}

/// Read `REGISTRY` from the host global options, falling back to the env var.
pub(crate) fn configured_registry() -> Option<String> {
    if let Ok(value) = std::env::var("TC_TCPM_REGISTRY")
        && !value.is_empty()
    {
        return Some(value);
    }
    let lib = crate::core_lib()?;
    load_core_symbols!(lib, get_global_option);
    let mut buf: std::mem::ManuallyDrop<safer_ffi::option::TaggedOption<safer_ffi::String>> =
        std::mem::ManuallyDrop::new(safer_ffi::option::TaggedOption::None);
    let _ = get_global_option(&"REGISTRY".into(), safer_ffi::prelude::Out::from(&mut buf));
    let value = match std::mem::ManuallyDrop::into_inner(buf) {
        safer_ffi::option::TaggedOption::Some(v) => v.to_string(),
        safer_ffi::option::TaggedOption::None => return None,
    };
    if value.is_empty() { None } else { Some(value) }
}

/// Parse a GitHub repository reference into `owner/repo`.
pub(crate) fn parse_github(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("gh:")
        .or_else(|| trimmed.strip_prefix("https://github.com/"))
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("github.com/"))?;
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    if owner.is_empty() || repo.is_empty() || parts.next().is_some() {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

/// Resolve the configured registry.
pub(crate) fn resolve() -> Source {
    let Some(value) = configured_registry() else { return Source::Unset };
    if let Some(repo) = parse_github(&value) {
        return Source::GitHub(repo);
    }
    Source::Local(PathBuf::from(tc_common::expand_path(&value)))
}

/// Release asset name carrying the plugin bundle for this platform.
pub(crate) fn bundle_name() -> String {
    format!("plugins-{}-{}.tar.gz", std::env::consts::OS, std::env::consts::ARCH)
}

/// Cache directory for downloaded bundles and archives.
pub(crate) fn cache_dir() -> PathBuf {
    tc_common::workspace_state_dir().join("tcpm-cache")
}

fn run_gh(args: &[&str]) -> Result<String> {
    let output = Command::new("gh").args(args).output().context("failed to run `gh`")?;
    if !output.status.success() {
        bail!("gh {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Asset names of the newest release of `repo`.
pub(crate) fn github_assets(repo: &str) -> Result<Vec<String>> {
    let out =
        run_gh(&["release", "view", "--repo", repo, "--json", "assets", "--jq", ".assets[].name"])?;
    Ok(out.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

/// Download `asset` from the newest release of `repo` into `dest`.
pub(crate) fn github_download(repo: &str, asset: &str, dest: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dest).with_context(|| format!("creating {}", dest.display()))?;
    run_gh(&[
        "release",
        "download",
        "--repo",
        repo,
        "--pattern",
        asset,
        "--dir",
        &dest.display().to_string(),
        "--clobber",
    ])?;
    Ok(dest.join(asset))
}

/// Extract a `.tar.gz` archive with the system `tar` (present on Linux, macOS
/// and Windows 10+).
pub(crate) fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest).with_context(|| format!("creating {}", dest.display()))?;
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .status()
        .context("failed to run `tar`")?;
    if !status.success() {
        bail!("tar failed to extract {}", archive.display());
    }
    Ok(())
}

/// Download and extract the platform bundle, returning the directory holding
/// `plugins/`. Cached per repository and asset name.
pub(crate) fn ensure_bundle(repo: &str) -> Result<PathBuf> {
    let asset = bundle_name();
    let root = cache_dir().join(repo.replace('/', "_")).join(&asset);
    if root.join("plugins").is_dir() {
        return Ok(root);
    }
    let archive = github_download(repo, &asset, &cache_dir().join(repo.replace('/', "_")))?;
    extract_tar_gz(&archive, &root)?;
    if !root.join("plugins").is_dir() {
        bail!("{} does not contain a plugins/ directory", archive.display());
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_github_accepts_common_forms() {
        assert_eq!(parse_github("https://github.com/O/R").as_deref(), Some("O/R"));
        assert_eq!(parse_github("https://github.com/O/R/").as_deref(), Some("O/R"));
        assert_eq!(parse_github("github.com/O/R").as_deref(), Some("O/R"));
        assert_eq!(parse_github("gh:O/R").as_deref(), Some("O/R"));
        assert_eq!(parse_github("/var/registry"), None);
        assert_eq!(parse_github("https://github.com/O"), None);
        assert_eq!(parse_github("gh:O/R/extra"), None);
    }

    #[test]
    fn bundle_name_mentions_platform() {
        let name = bundle_name();
        assert!(name.starts_with("plugins-"));
        assert!(name.ends_with(".tar.gz"));
        assert!(name.contains(std::env::consts::OS));
    }
}
