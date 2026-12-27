use built::write_built_file;
use std::fs;
use std::path::PathBuf;

fn main() {
    write_built_file().unwrap();

    // Compile in the CLI four-language dictionary (en/zh/zh-tw/ja) from the
    // host crate translations.toml; the generated module is included by src/main.rs.
    let toml_path = std::path::Path::new("translations.toml");
    let toml = tc_config::read_to_string(toml_path)
        .expect("read translations config")
        .expect("missing crates/cli/translations.toml");
    tc_config::emit_rerun(toml_path);
    let code = i18n_build::generate(&toml);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    fs::write(out_dir.join("i18n_cli.rs"), code).expect("write generated i18n module");

    // Generate platform icon formats from the single transparent PNG master at
    // compile time (#214): Windows embeds the ICO, macOS ships the ICNS.
    let icon_png = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/images/icon.png");
    println!("cargo::rerun-if-changed={}", icon_png.display());
    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("windows" | "macos")) {
        let (ico, _icns) = icon_build::generate_all(&icon_png, &out_dir)
            .expect("generate application icon formats");
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon(ico.to_str().expect("UTF-8 icon path"));
            res.compile().expect("embed Windows application icon");
        }
    }
}
