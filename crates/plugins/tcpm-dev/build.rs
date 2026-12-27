use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let yaml_path = Path::new("./commands.yaml");
    let yaml = tc_config::read_to_string(yaml_path)
        .expect("read commands config")
        .expect("Cannot read ./commands.yaml (or ./commands/), config missing");
    tc_config::emit_rerun(yaml_path);
    yaml2cmd_build::build_with_yaml(&yaml);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    fs::write(out_dir.join("commands.yaml"), yaml).expect("write merged commands.yaml");
}
