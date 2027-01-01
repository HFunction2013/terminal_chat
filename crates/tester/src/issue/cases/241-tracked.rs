//! Issue #241 — https://github.com/HFunction2013/terminal_chat/issues/241
//!
//! Proto build scripts must watch source inputs, never generated files in OUT_DIR.

#[test]
fn proto_build_scripts_watch_inputs_not_generated_outputs() {
    for script in [
        include_str!("../../../../../crates/protos/standard-protos/build.rs"),
        include_str!("../../../../../crates/protos/tcpm-protos/build.rs"),
        include_str!("../../../../../crates/protos/tcpm-dev-protos/build.rs"),
    ] {
        assert!(script.contains("cargo:rerun-if-changed=./proto"));
        assert!(
            !script.contains("rerun-if-changed={}\", lib_out_path"),
            "OUT_DIR/lib.rs must not be watched"
        );
    }
    let dev = include_str!("../../../../../crates/protos/tcpm-dev-protos/build.rs");
    assert!(dev.contains("cargo:rerun-if-changed=./proto-import"));
}
