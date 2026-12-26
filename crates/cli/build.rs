use built::write_built_file;
use std::fs;
use std::path::PathBuf;

fn main() {
    write_built_file().unwrap();

    // Compile in the CLI four-language dictionary (en/zh/zh-tw/ja) from the
    // host crate translations.toml; the generated module is included by src/main.rs.
    let toml_path = "translations.toml";
    let toml = fs::read_to_string(toml_path).expect("read crates/cli/translations.toml");
    let code = i18n_build::generate(&toml);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    fs::write(out_dir.join("i18n_cli.rs"), code).expect("write generated i18n module");
    println!("cargo::rerun-if-changed={toml_path}");

    // Windows Explorer reads the application icon from the PE resource table.
    // Other targets ship docs/images/icon.png (and icon.icns on macOS) but bare
    // Unix executables have no portable place to embed an icon.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/images/icon.ico");
        println!("cargo::rerun-if-changed={}", icon.display());
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon.to_str().expect("UTF-8 icon path"));
        res.compile().expect("embed Windows application icon");
    }
}
