use built::write_built_file;
use std::fs;
use std::path::PathBuf;

fn main() {
    write_built_file().unwrap();

    // Compile in the SRV four-language dictionary (en/zh/zh-tw/ja) from the
    // host crate translations.toml; the generated module is included by src/main.rs.
    let toml_path = "translations.toml";
    let toml = fs::read_to_string(toml_path).expect("read crates/srv/translations.toml");
    let code = i18n_build::generate(&toml);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    fs::write(out_dir.join("i18n_srv.rs"), code).expect("write generated i18n module");
    println!("cargo::rerun-if-changed={toml_path}");
}
