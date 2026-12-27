//! Optional folder-split configuration loader.
//!
//! A config path such as `commands.yaml` may be either a single file or a
//! sibling folder named without the extension (`commands/`). The two forms are
//! mutually exclusive. Folders are traversed recursively in sorted relative
//! path order; YAML/TOML mappings merge by key, sequences concatenate, and
//! conflicting scalar values are errors.

use serde_yaml::Value as YamlValue;
use std::fs;
use std::path::{Path, PathBuf};
use toml::Value as TomlValue;

fn extension_of(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase())
}

fn folder_for(path: &Path) -> PathBuf {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    path.with_file_name(stem)
}

fn check_no_conflicts(dir: &Path, ext: &str) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            check_no_conflicts(&path, ext)?;
        } else if extension_of(&path).as_deref() == Some(ext) {
            let sibling = folder_for(&path);
            if sibling.is_dir() {
                return Err(format!(
                    "{}: both `{}` and folder `{}` cannot coexist",
                    dir.display(),
                    path.file_name().unwrap().to_string_lossy(),
                    sibling.display()
                ));
            }
        }
    }
    Ok(())
}

fn collect_files(
    root: &Path,
    dir: &Path,
    ext: &str,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, ext, out)?;
        } else if extension_of(&path).as_deref() == Some(ext) {
            let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

/// Read a config as a single file or merged from a sibling folder.
/// Returns `Ok(None)` when neither exists.
pub fn read_to_string(path: &Path) -> Result<Option<String>, String> {
    let folder = folder_for(path);
    let file_exists = path.is_file();
    let folder_exists = folder.is_dir();
    if file_exists && folder_exists {
        return Err(format!(
            "config conflict: `{}` and folder `{}` cannot coexist",
            path.display(),
            folder.display()
        ));
    }
    if file_exists {
        return fs::read_to_string(path).map(Some).map_err(|e| format!("{}: {e}", path.display()));
    }
    if !folder_exists {
        return Ok(None);
    }
    let ext = extension_of(path).ok_or_else(|| format!("{}: missing extension", path.display()))?;
    check_no_conflicts(&folder, &ext)?;
    let mut files = Vec::new();
    collect_files(&folder, &folder, &ext, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    if files.is_empty() {
        return Err(format!("{}: config folder contains no .{ext} files", folder.display()));
    }
    match ext.as_str() {
        "yaml" | "yml" => merge_yaml_files(&files).map(Some),
        "toml" => merge_toml_files(&files).map(Some),
        other => Err(format!("{}: unsupported config extension .{other}", folder.display())),
    }
}

/// Request Cargo re-runs for the file or every source file in the folder.
pub fn emit_rerun(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
    let folder = folder_for(path);
    if folder.is_dir() {
        fn walk(dir: &Path) {
            println!("cargo:rerun-if-changed={}", dir.display());
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        walk(&p);
                    } else {
                        println!("cargo:rerun-if-changed={}", p.display());
                    }
                }
            }
        }
        walk(&folder);
    }
}

fn merge_yaml(base: &mut YamlValue, next: YamlValue, origin: &str) -> Result<(), String> {
    if matches!(base, YamlValue::Null) {
        *base = next;
        return Ok(());
    }
    if next.is_null() {
        return Ok(());
    }
    match (base, next) {
        (YamlValue::Mapping(a), YamlValue::Mapping(b)) => {
            for (k, v) in b {
                if let Some(existing) = a.get_mut(&k) {
                    merge_yaml(existing, v, origin)?;
                } else {
                    a.insert(k, v);
                }
            }
            Ok(())
        }
        (YamlValue::Sequence(a), YamlValue::Sequence(mut b)) => {
            a.append(&mut b);
            Ok(())
        }
        (a, b) if a == &b => Ok(()),
        _ => Err(format!("{origin}: conflicting YAML scalar values")),
    }
}

fn merge_yaml_files(files: &[(String, PathBuf)]) -> Result<String, String> {
    let mut merged = YamlValue::Null;
    for (rel, path) in files {
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if text.trim().is_empty() {
            continue;
        }
        let value: YamlValue =
            serde_yaml::from_str(&text).map_err(|e| format!("{} ({rel}): {e}", path.display()))?;
        merge_yaml(&mut merged, value, rel)?;
    }
    serde_yaml::to_string(&merged).map_err(|e| format!("serialize merged YAML: {e}"))
}

fn merge_toml(base: &mut TomlValue, next: TomlValue, origin: &str) -> Result<(), String> {
    match (base, next) {
        (TomlValue::Table(a), TomlValue::Table(b)) => {
            for (k, v) in b {
                if let Some(existing) = a.get_mut(&k) {
                    merge_toml(existing, v, origin)?;
                } else {
                    a.insert(k, v);
                }
            }
            Ok(())
        }
        (TomlValue::Array(a), TomlValue::Array(mut b)) => {
            a.append(&mut b);
            Ok(())
        }
        (a, b) if a == &b => Ok(()),
        _ => Err(format!("{origin}: conflicting TOML values")),
    }
}

fn merge_toml_files(files: &[(String, PathBuf)]) -> Result<String, String> {
    let mut merged = TomlValue::Table(toml::map::Map::new());
    for (rel, path) in files {
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if text.trim().is_empty() {
            continue;
        }
        let value: TomlValue =
            text.parse().map_err(|e| format!("{} ({rel}): {e}", path.display()))?;
        merge_toml(&mut merged, value, rel)?;
    }
    toml::to_string(&merged).map_err(|e| format!("serialize merged TOML: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tc_config_{tag}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn yaml_folder_merges_maps_concatenates_and_nests() {
        let root = temp("yaml");
        let folder = root.join("commands");
        fs::create_dir_all(folder.join("nested")).unwrap();
        fs::write(folder.join("b.yaml"), "list: [c]\nmap:\n  z: 1\n").unwrap();
        fs::write(folder.join("a.yaml"), "list: [a, b]\nmap:\n  a: 2\n").unwrap();
        fs::write(folder.join("nested/c.yaml"), "list: [d]\nextra: true\n").unwrap();
        let text = read_to_string(&root.join("commands.yaml")).unwrap().unwrap();
        let v: YamlValue = serde_yaml::from_str(&text).unwrap();
        let names: Vec<&str> =
            v["list"].as_sequence().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        assert_eq!(names, vec!["a", "b", "c", "d"]);
        assert_eq!(v["map"]["a"].as_i64(), Some(2));
        assert_eq!(v["extra"].as_bool(), Some(true));
    }

    #[test]
    fn toml_folder_merges_nested_tables() {
        let root = temp("toml");
        let folder = root.join("translations");
        fs::create_dir_all(folder.join("sub")).unwrap();
        fs::write(folder.join("a.toml"), "[menu]\nen = \"File\"\n").unwrap();
        fs::write(folder.join("sub/b.toml"), "[menu]\nzh = \"文件\"\n[other]\nen = \"Other\"\n")
            .unwrap();
        let text = read_to_string(&root.join("translations.toml")).unwrap().unwrap();
        let v: TomlValue = text.parse().unwrap();
        assert_eq!(v["menu"]["en"].as_str(), Some("File"));
        assert_eq!(v["menu"]["zh"].as_str(), Some("文件"));
        assert_eq!(v["other"]["en"].as_str(), Some("Other"));
    }

    #[test]
    fn file_and_folder_cannot_coexist() {
        let root = temp("conflict");
        fs::write(root.join("commands.yaml"), "a: 1\n").unwrap();
        fs::create_dir_all(root.join("commands")).unwrap();
        let err = read_to_string(&root.join("commands.yaml")).unwrap_err();
        assert!(err.contains("cannot coexist"), "{err}");
    }

    #[test]
    fn nested_folder_and_file_conflict_is_rejected() {
        let root = temp("nested");
        let folder = root.join("commands");
        fs::create_dir_all(folder.join("child")).unwrap();
        fs::write(folder.join("child.yaml"), "a: 1\n").unwrap();
        let err = read_to_string(&root.join("commands.yaml")).unwrap_err();
        assert!(err.contains("cannot coexist"), "{err}");
    }
}
