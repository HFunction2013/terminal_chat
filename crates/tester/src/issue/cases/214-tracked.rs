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

    let ico = include_bytes!("../../../../../docs/images/icon.ico");
    assert_eq!(ico[0..4], [0, 0, 1, 0], "icon.ico must start with ICONDIR");
    assert_eq!(u16::from_le_bytes(ico[4..6].try_into().unwrap()), 7);
    assert_eq!(ico[6], 16, "first ICO image is 16px wide");
    assert_eq!(ico[6 + 6 * 16], 0, "last ICO entry is 256px (encoded as 0)");

    let icns = include_bytes!("../../../../../docs/images/icon.icns");
    assert_eq!(&icns[..4], b"icns", "icon.icns must start with the ICNS magic");

    let workflow = include_str!("../../../../../.github/workflows/release.yml");
    assert!(workflow.contains("prerelease: true"));
    assert!(workflow.contains("docs/images/*.png"));
    assert!(workflow.contains("$STAGE/srv/docs/images/"));
    assert!(workflow.contains("$Stage/srv/docs/images/"));
    assert!(workflow.contains("docs/images/icon.icns"));

    let cli_build = include_str!("../../../../../crates/cli/build.rs");
    let srv_build = include_str!("../../../../../crates/srv/build.rs");
    for build in [cli_build, srv_build] {
        assert!(build.contains("winresource"));
        assert!(build.contains("docs/images/icon.ico"));
    }
}
