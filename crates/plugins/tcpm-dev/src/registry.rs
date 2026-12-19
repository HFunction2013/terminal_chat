//! Local registry and installed-plugin operations for the client (#181).
//!
//! Layout matches `tcpm-srv`:
//!
//! ```text
//! <registry>/plugins/<name>/<version>/manifest.toml
//! <registry>/plugins/<name>/<version>/<dylib>
//! ```
//!
//! Installing copies `<dylib>` and `manifest.toml` into the client plugin
//! directory (`<exe>/plugins/<name>/`), which the host loader already scans.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tcpm_protos::RegistryEntry;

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
    pub(crate) dylib: String,
    #[serde(default)]
    pub(crate) tags: Vec<String>,
}

/// Plugin directory of the running client.
pub(crate) fn install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join("plugins")))
        .unwrap_or_else(|| PathBuf::from("plugins"))
}

fn read_manifest(path: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(path.join("manifest.toml")).ok()?;
    toml::from_str(&text).ok()
}

fn versions(root: &Path, name: &str) -> Vec<String> {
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

fn entry_of(root: &Path, manifest: &Manifest) -> RegistryEntry {
    let lib =
        root.join("plugins").join(&manifest.name).join(&manifest.version).join(&manifest.dylib);
    let bytes = std::fs::read(&lib).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    RegistryEntry {
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        author: manifest.author.clone(),
        license: manifest.license.clone(),
        homepage: manifest.homepage.clone(),
        dylib: manifest.dylib.clone(),
        sha256: format!("{:x}", hasher.finalize()),
        size: bytes.len() as u64,
        tags: manifest.tags.clone(),
        installed: false,
    }
}

/// Newest published version of every plugin, optionally filtered.
pub(crate) fn list(root: &Path, query: &str) -> Vec<RegistryEntry> {
    let needle = query.to_lowercase();
    let mut names: Vec<String> = std::fs::read_dir(root.join("plugins"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();

    let mut out = Vec::new();
    for name in names {
        let Some(version) = versions(root, &name).pop() else { continue };
        let Some(manifest) = read_manifest(&root.join("plugins").join(&name).join(version)) else {
            continue;
        };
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

/// Install one published plugin into the client plugin directory.
pub(crate) fn install(root: &Path, name: &str, version: &str) -> Result<RegistryEntry> {
    let version = if version.is_empty() {
        versions(root, name).pop().with_context(|| format!("`{name}` is not published"))?
    } else {
        version.to_string()
    };
    let source_dir = root.join("plugins").join(name).join(&version);
    let manifest = read_manifest(&source_dir)
        .with_context(|| format!("`{name}` {version} has no manifest"))?;
    let bytes = std::fs::read(source_dir.join(&manifest.dylib))
        .with_context(|| format!("reading {}", source_dir.join(&manifest.dylib).display()))?;

    let target = install_dir().join(name);
    std::fs::create_dir_all(&target).with_context(|| format!("creating {}", target.display()))?;
    std::fs::write(target.join(&manifest.dylib), &bytes)
        .with_context(|| format!("writing {}", target.display()))?;
    std::fs::write(target.join("manifest.toml"), toml::to_string(&manifest)?)
        .with_context(|| format!("writing {}", target.display()))?;
    Ok(entry_of(root, &manifest))
}

/// Delete an installed plugin directory.
pub(crate) fn remove(name: &str) -> Result<bool> {
    let target = install_dir().join(name);
    if !target.is_dir() {
        return Ok(false);
    }
    std::fs::remove_dir_all(&target).with_context(|| format!("removing {}", target.display()))?;
    Ok(true)
}

/// Installed plugins of this client.
pub(crate) fn installed() -> Vec<RegistryEntry> {
    let dir = install_dir();
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .collect();
    entries.sort_by_key(|e| e.file_name());
    let mut out = Vec::new();
    for entry in entries {
        let path = entry.path();
        let Some(manifest) = read_manifest(&path) else { continue };
        let bytes = std::fs::read(path.join(&manifest.dylib)).unwrap_or_default();
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        out.push(RegistryEntry {
            name: manifest.name,
            version: manifest.version,
            description: manifest.description,
            author: manifest.author,
            license: manifest.license,
            homepage: manifest.homepage,
            dylib: manifest.dylib,
            sha256: format!("{:x}", hasher.finalize()),
            size: bytes.len() as u64,
            tags: manifest.tags,
            installed: true,
        });
    }
    out
}

/// Build a manifest and hash for a library the user wants to publish.
pub(crate) fn manifest_for(
    file: &Path,
    name: &str,
    version: &str,
    dylib: &str,
    description: &str,
    tags: &[String],
) -> Result<(Manifest, Vec<u8>, String)> {
    if name.trim().is_empty() || version.trim().is_empty() {
        bail!("name and version must not be empty");
    }
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let file_name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let dylib = if dylib.is_empty() { file_name } else { dylib.to_string() };
    if dylib.contains('/') || dylib.contains('\\') {
        bail!("dylib must be a plain file name");
    }
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha256 = format!("{:x}", hasher.finalize());
    let manifest = Manifest {
        name: name.to_string(),
        version: version.to_string(),
        description: description.to_string(),
        author: String::new(),
        license: String::new(),
        homepage: String::new(),
        dylib,
        tags: tags.to_vec(),
    };
    Ok((manifest, bytes, sha256))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tcpm-dev-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn list_picks_newest_version_and_filters() {
        let root = temp_dir("list");
        for version in ["1.0.0", "2.0.0"] {
            let dir = root.join("plugins").join("demo").join(version);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("libdemo.so"), b"bytes").unwrap();
            let manifest = Manifest {
                name: "demo".into(),
                version: version.into(),
                description: "demo plugin".into(),
                author: String::new(),
                license: "MIT".into(),
                homepage: String::new(),
                dylib: "libdemo.so".into(),
                tags: vec!["demo".into()],
            };
            std::fs::write(dir.join("manifest.toml"), toml::to_string(&manifest).unwrap()).unwrap();
        }
        let rows = list(&root, "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].version, "2.0.0");
        assert_eq!(rows[0].size, 5);
        assert!(list(&root, "zzz").is_empty());
        assert_eq!(list(&root, "demo").len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manifest_for_hashes_library_and_rejects_bad_names() {
        let root = temp_dir("manifest");
        let file = root.join("libx.so");
        std::fs::write(&file, b"abc").unwrap();
        let (manifest, bytes, sha) =
            manifest_for(&file, "x", "0.1.0", "", "desc", &["t".to_string()]).unwrap();
        assert_eq!(manifest.dylib, "libx.so");
        assert_eq!(bytes, b"abc");
        assert_eq!(sha.len(), 64);
        assert!(manifest_for(&file, "x", "0.1.0", "../evil.so", "", &[]).is_err());
        assert!(manifest_for(&file, "", "0.1.0", "", "", &[]).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
