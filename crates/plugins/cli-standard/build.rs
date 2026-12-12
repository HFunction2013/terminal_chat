// Build script: compile the command tree from `commands.yaml` and the plugin
// dictionary from `translations.toml` into `OUT_DIR`, so no generated source
// lives in the repository.
use std::fs;
use std::path::PathBuf;

fn main() {
    let yaml_path = PathBuf::from("./commands.yaml");
    let yaml = fs::read_to_string(&yaml_path).expect("Cannot read ./commands.yaml, file missing");
    yaml2cmd_build::build_with_yaml(&yaml);
    println!("cargo:rerun-if-changed={}", yaml_path.display());

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let toml_path = PathBuf::from("./translations.toml");
    let code = match fs::read_to_string(&toml_path) {
        Ok(toml) => i18n_build::generate(&toml),
        Err(_) => "// no translations.toml for this plugin\n".to_string(),
    };
    fs::write(out_dir.join("trans.rs"), code).expect("write generated trans module");
    println!("cargo:rerun-if-changed={}", toml_path.display());
}
