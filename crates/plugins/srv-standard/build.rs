// Build script: compile the plugin dictionary from `translations.toml` into
// `OUT_DIR`, so no generated source lives in the repository.
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let toml_path = Path::new("./translations.toml");
    tc_config::emit_rerun(toml_path);
    let code = match tc_config::read_to_string(toml_path).expect("read translations config") {
        Some(toml) => i18n_build::generate(&toml),
        None => "// no translations.toml for this plugin\n".to_string(),
    };
    fs::write(out_dir.join("trans.rs"), code).expect("write generated trans module");
}
