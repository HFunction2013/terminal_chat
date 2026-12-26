//! Issue #214 — https://github.com/HFunction2013/terminal_chat/issues/214
//!
//! Release pre-release marking, packaged documentation images, and the
//! executable application icon.

#[test]
fn icon_assets_and_release_packaging() {
    let png = include_bytes!("../../../../../docs/images/icon.png");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "icon.png must be a PNG");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 1024);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 1024);
    assert_eq!(png[25], 6, "icon.png must use RGBA (transparent corners)");

    // Only the PNG master is checked in; platform formats are generated at build time.
    let icon_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../docs/images");
    assert!(!icon_dir.join("icon.ico").exists(), "icon.ico must not be checked in");
    assert!(!icon_dir.join("icon.icns").exists(), "icon.icns must not be checked in");

    let helper = include_str!("../../../../../crates/helper/icon-build/src/lib.rs");
    assert!(helper.contains("pub fn build_ico"));
    assert!(helper.contains("pub fn build_icns"));
    assert!(helper.contains("pub fn generate_all"));
    assert!(helper.contains("ICO_SIZES"));
    assert!(helper.contains("ICNS_CHUNKS"));

    let workflow = include_str!("../../../../../.github/workflows/release.yml");
    assert!(workflow.contains("prerelease: true"));
    assert!(workflow.contains("docs/images/*.png"));
    assert!(workflow.contains("$STAGE/srv/docs/images/"));
    assert!(workflow.contains("$Stage/srv/docs/images/"));
    assert!(workflow.contains("find target/release/build -path '*/out/icon.icns'"));
    assert!(!workflow.contains("docs/images/icon.icns"));

    let cli_build = include_str!("../../../../../crates/cli/build.rs");
    let srv_build = include_str!("../../../../../crates/srv/build.rs");
    for build in [cli_build, srv_build] {
        assert!(build.contains("winresource"));
        assert!(build.contains("icon_build::generate_all"));
        assert!(build.contains("docs/images/icon.png"));
        assert!(build.contains("CARGO_CFG_TARGET_OS"));
    }
}
