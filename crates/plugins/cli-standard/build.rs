// Build script: compile the command tree from `commands.yaml` and the plugin
// dictionary from `translations.toml` into `OUT_DIR`, so no generated source
// lives in the repository. Both configs may be folder-split (`commands/`,
// `translations/`) and are merged by tc-config.
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let yaml_path = Path::new("commands.yaml");
    let yaml = tc_config::read_to_string(yaml_path)
        .expect("read commands config")
        .expect("Cannot read ./commands.yaml (or ./commands/), config missing");
    tc_config::emit_rerun(yaml_path);
    yaml2cmd_build::build_with_yaml(&yaml);

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    fs::write(out_dir.join("commands.yaml"), yaml).expect("write merged commands.yaml");

    let toml_path = Path::new("translations.toml");
    tc_config::emit_rerun(toml_path);
    let code = match tc_config::read_to_string(toml_path).expect("read translations config") {
        Some(toml) => i18n_build::generate(&toml),
        None => "// no translations.toml for this plugin\n".to_string(),
    };
    fs::write(out_dir.join("trans.rs"), code).expect("write generated trans module");
}
