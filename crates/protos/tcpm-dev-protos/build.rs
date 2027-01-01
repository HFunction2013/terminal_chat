use std::collections::HashMap;
use std::fs;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 优先使用系统 PROTOC；未设置时回退到随 crate 打包的 vendored protoc，
    // 这样 CI 各平台（Linux/macOS/Windows）无需单独安装 protoc。
    if std::env::var_os("PROTOC").is_none() {
        let protoc = protoc_bin_vendored::protoc_bin_path()?;
        // build script 单线程运行，set_var 在此处安全。
        unsafe { std::env::set_var("PROTOC", protoc) };
    }

    let mut config = prost_build::Config::new();
    // `tcpm.proto` is imported for reference only: `extern_path` keeps the
    // generated types in `tcpm-protos`, so both crates share one definition.
    // Reference-only import: every `tcpm` message is compiled by the sibling
    // `tcpm-protos` crate, so map them all to that crate's modules.
    for (name, path) in [
        ("RegistryEntry", "::tcpm_protos::tcpm::RegistryEntry"),
        ("ListRequest", "::tcpm_protos::tcpm::ListRequest"),
        ("ListResponse", "::tcpm_protos::tcpm::ListResponse"),
        ("InstallRequest", "::tcpm_protos::tcpm::InstallRequest"),
        ("InstallResponse", "::tcpm_protos::tcpm::InstallResponse"),
        ("RemoveRequest", "::tcpm_protos::tcpm::RemoveRequest"),
        ("RemoveResponse", "::tcpm_protos::tcpm::RemoveResponse"),
        ("InstalledRequest", "::tcpm_protos::tcpm::InstalledRequest"),
        ("InstalledResponse", "::tcpm_protos::tcpm::InstalledResponse"),
    ] {
        config.extern_path(format!(".tcpm.{name}"), path);
    }

    let protos: Vec<_> = glob::glob("./proto/**/*.proto")?.filter_map(|e| e.ok()).collect();

    let out_dir = std::env::var("OUT_DIR")?;

    // Watch source inputs, not generated files in OUT_DIR: rewriting OUT_DIR/lib.rs
    // below would otherwise make the build script dirty forever.
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PROTOC");
    println!("cargo:rerun-if-changed=./proto");
    println!("cargo:rerun-if-changed=./proto-import");

    if !protos.is_empty() {
        config.out_dir(&out_dir);
        config.compile_protos(&protos, &["./proto/", "./proto-import/"])?;
    }

    let out_path = Path::new(&out_dir);

    // 生成 lib.rs —— 只生成嵌套模块，不生成任何一级扁平模块
    let mut lib_content = String::new();

    if out_path.exists() {
        let mut entries: Vec<_> = fs::read_dir(out_path)?
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.path().extension().and_then(|s| s.to_str()) == Some("rs")
                    && e.path().file_stem().and_then(|s| s.to_str()) != Some("lib")
            })
            .collect();

        entries.sort_by_key(|e| e.file_name());

        // 收集嵌套关系
        let mut nested_modules: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut flat_files: Vec<String> = Vec::new();

        for entry in &entries {
            let file_name = entry.path().file_stem().unwrap().to_string_lossy().to_string();

            if file_name.contains('.') {
                let parts: Vec<&str> = file_name.split('.').collect();
                if parts.len() == 2 {
                    let parent = parts[0].to_string();
                    let child = parts[1].to_string();
                    nested_modules.entry(parent).or_default().push((child, file_name.clone()));
                }
            } else {
                flat_files.push(file_name);
            }
        }

        // 没有 . 的文件：直接一级 include
        for file_name in &flat_files {
            lib_content.push_str(&format!(
                "pub mod {} {{\n    include!(concat!(env!(\"OUT_DIR\"), \"/{}.rs\"));\n}}\n\n",
                file_name, file_name
            ));
        }

        // 有 . 的文件：直接嵌套 include，不经过一级模块
        for (parent, children) in nested_modules {
            lib_content.push_str(&format!("pub mod {} {{\n", parent));
            for (child, file_name) in children {
                lib_content.push_str(&format!(
                    "    pub mod {} {{\n        include!(concat!(env!(\"OUT_DIR\"), \"/{}.rs\"));\n    }}\n",
                    child, file_name
                ));
            }
            lib_content.push_str("}\n\n");
        }
    }

    let lib_out_path = out_path.join("lib.rs");
    fs::write(&lib_out_path, lib_content)?;

    Ok(())
}
