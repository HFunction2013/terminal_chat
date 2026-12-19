//! Registry storage and installed-plugin inspection for `tcpm-srv` (#181).
//!
//! A registry is a directory holding published plugins:
//!
//! ```text
//! <registry root>/
//!   plugins/<name>/<version>/manifest.toml
//!   plugins/<name>/<version>/<dylib>
//! ```
//!
//! `manifest.toml` carries the metadata (`name`, `version`, `description`,
//! `author`, `license`, `homepage`, `dylib`, `tags`); the SHA-256 and size are
//! computed from the library on disk so a manifest cannot lie about them.
//!
//! Installing copies `plugins/<name>/<version>/<dylib>` (and the manifest) into
//! the host plugin directory as `plugins/<name>/<dylib>`, the layout the host
//! loader already scans.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tcpm_protos::*;

/// Manifest stored next to a published plugin library.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub(crate) name: String,
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) author: String,
    #[serde(default)]
    pub(crate) license: String,
    #[serde(default)]
    pub(crate) homepage: String,
    /// Library file name inside the version directory.
    pub(crate) dylib: String,
    #[serde(default)]
    pub(crate) tags: Vec<String>,
}

pub(crate) fn registry_root() -> PathBuf {
    if let Ok(dir) = std::env::var("TC_TCPM_REGISTRY_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    tc_common::server_data_dir().join("registry")
}

/// Host plugin directory (`<exe>/plugins`), where the loader looks first.
pub(crate) fn install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join("plugins")))
        .unwrap_or_else(|| PathBuf::from("plugins"))
}

/// Read `<root>/plugins/<name>/<version>/manifest.toml`.
pub(crate) fn read_manifest(root: &Path, name: &str, version: &str) -> Option<Manifest> {
    let path = root.join("plugins").join(name).join(version).join("manifest.toml");
    let text = std::fs::read_to_string(path).ok()?;
    toml::from_str(&text).ok()
}

/// Every published version directory of one plugin, newest name order first.
pub(crate) fn versions(root: &Path, name: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root.join("plugins").join(name))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    out.sort();
    out
}

/// Plugin names published in the registry.
pub(crate) fn names(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root.join("plugins"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    out.sort();
    out
}

fn sha256_of(path: &Path) -> Option<(String, u64)> {
    let bytes = std::fs::read(path).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Some((format!("{:x}", hasher.finalize()), bytes.len() as u64))
}

/// Resolve one published entry into the wire type, filling hash and size.
pub(crate) fn entry_of(root: &Path, manifest: &Manifest) -> RegistryEntry {
    let lib =
        root.join("plugins").join(&manifest.name).join(&manifest.version).join(&manifest.dylib);
    let (sha256, size) = sha256_of(&lib).unwrap_or_default();
    RegistryEntry {
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        author: manifest.author.clone(),
        license: manifest.license.clone(),
        homepage: manifest.homepage.clone(),
        dylib: manifest.dylib.clone(),
        sha256,
        size,
        tags: manifest.tags.clone(),
        installed: false,
    }
}

/// Scan the registry, optionally filtered by a substring of name/tag/description.
pub(crate) fn list(root: &Path, query: &str) -> Vec<RegistryEntry> {
    let needle = query.to_lowercase();
    let mut out = Vec::new();
    for name in names(root) {
        let Some(version) = versions(root, &name).pop() else { continue };
        let Some(manifest) = read_manifest(root, &name, &version) else { continue };
        if !needle.is_empty() {
            let hit = name.to_lowercase().contains(&needle)
                || manifest.description.to_lowercase().contains(&needle)
                || manifest.tags.iter().any(|t| t.to_lowercase().contains(&needle));
            if !hit {
                continue;
            }
        }
        out.push(entry_of(root, &manifest));
    }
    out
}

/// Installed plugins in the host plugin directory (`plugins/<name>/<dylib>`).
pub(crate) fn installed(dir: &Path) -> Vec<RegistryEntry> {
    let mut out = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let Some(manifest) = std::fs::read_to_string(path.join("manifest.toml"))
            .ok()
            .and_then(|t| toml::from_str::<Manifest>(&t).ok())
        else {
            continue;
        };
        let (sha256, size) = sha256_of(&path.join(&manifest.dylib)).unwrap_or_default();
        out.push(RegistryEntry {
            name: manifest.name,
            version: manifest.version,
            description: manifest.description,
            author: manifest.author,
            license: manifest.license,
            homepage: manifest.homepage,
            dylib: manifest.dylib,
            sha256,
            size,
            tags: manifest.tags,
            installed: true,
        });
    }
    out
}

/// Copy one published plugin into the host plugin directory.
pub(crate) fn install(
    root: &Path,
    dir: &Path,
    name: &str,
    version: &str,
) -> Result<RegistryEntry, String> {
    let version = if version.is_empty() {
        versions(root, name).pop().ok_or_else(|| format!("`{name}` is not published"))?
    } else {
        version.to_string()
    };
    let manifest = read_manifest(root, name, &version)
        .ok_or_else(|| format!("`{name}` {version} has no manifest"))?;
    let source = root.join("plugins").join(name).join(&version).join(&manifest.dylib);
    let bytes = std::fs::read(&source).map_err(|e| format!("{}: {e}", source.display()))?;

    let target_dir = dir.join(name);
    std::fs::create_dir_all(&target_dir).map_err(|e| format!("{}: {e}", target_dir.display()))?;
    std::fs::write(target_dir.join(&manifest.dylib), &bytes)
        .map_err(|e| format!("{}: {e}", target_dir.display()))?;
    std::fs::write(
        target_dir.join("manifest.toml"),
        toml::to_string(&manifest).unwrap_or_default(),
    )
    .map_err(|e| format!("{}: {e}", target_dir.display()))?;

    Ok(entry_of(root, &manifest))
}

/// Remove an installed plugin directory; returns whether it existed.
pub(crate) fn remove(dir: &Path, name: &str) -> bool {
    let target = dir.join(name);
    if !target.is_dir() {
        return false;
    }
    std::fs::remove_dir_all(target).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tcpm-srv-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn list_install_and_remove_roundtrip() {
        let root = temp_root("list");
        let publish_dir = root.join("plugins").join("demo").join("1.2.3");
        std::fs::create_dir_all(&publish_dir).unwrap();
        std::fs::write(publish_dir.join("libdemo.so"), b"demo-bytes").unwrap();
        let manifest = Manifest {
            name: "demo".into(),
            version: "1.2.3".into(),
            description: "demo plugin".into(),
            author: "tester".into(),
            license: "MIT".into(),
            homepage: String::new(),
            dylib: "libdemo.so".into(),
            tags: vec!["demo".into()],
        };
        std::fs::write(publish_dir.join("manifest.toml"), toml::to_string(&manifest).unwrap())
            .unwrap();

        let rows = list(&root, "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].version, "1.2.3");
        assert_eq!(rows[0].size, 10);
        assert!(!rows[0].sha256.is_empty());
        assert!(list(&root, "nope").is_empty());
        assert_eq!(list(&root, "demo").len(), 1);

        let install_root = root.join("host");
        std::fs::create_dir_all(&install_root).unwrap();
        let installed_entry = install(&root, &install_root, "demo", "").unwrap();
        assert_eq!(installed_entry.version, "1.2.3");
        assert!(install_root.join("demo").join("libdemo.so").is_file());
        assert_eq!(installed(&install_root).len(), 1);
        assert!(remove(&install_root, "demo"));
        assert!(!remove(&install_root, "demo"));
        assert!(installed(&install_root).is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_reports_unknown_plugin() {
        let root = temp_root("missing");
        let err = install(&root, &root, "ghost", "").unwrap_err();
        assert!(err.contains("not published"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
