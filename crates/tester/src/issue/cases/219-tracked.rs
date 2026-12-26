//! Issue #219 — https://github.com/HFunction2013/terminal_chat/issues/219
//!
//! Global VERIFY_SERVER_CERTIFICATE option (default off) and server certificate
//! verification during the handshake.

#[test]
fn verify_server_certificate_option_and_verification_are_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 219).collect();
    assert!(!found.is_empty(), "issue #219 must stay in the scenario table");

    let has_cert_unit = found.iter().any(|s| match &s.kind {
        Kind::Unit { pkg, filter, .. } => pkg == "net-frame" && filter.contains("cert::tests::"),
        _ => false,
    });
    assert!(has_cert_unit, "issue #219 needs the net-frame certificate unit test");

    let option_source = include_str!("../../../../../crates/plugins/cli-standard/src/lib.rs");
    assert!(option_source.contains("VERIFY_SERVER_CERTIFICATE"));
    assert!(option_source.contains("SERVER_CA_CERTIFICATE"));
}
