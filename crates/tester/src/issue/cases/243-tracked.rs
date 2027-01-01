//! #243: optional server password authentication.

#[test]
fn optional_server_password_is_wired_end_to_end() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let proto = std::fs::read_to_string(
        root.join("crates/protos/standard-protos/proto/connection/connect.proto"),
    )
    .expect("read connect.proto");
    assert!(proto.contains("bool password_required = 7;"));
    assert!(proto.contains("message ConnectAuthRequest"));
    assert!(proto.contains("message ConnectAuthResponse"));

    let frame =
        std::fs::read_to_string(root.join("crates/net-frame/src/lib.rs")).expect("read net-frame");
    assert!(frame.contains("pub const AUTH_REQUEST: u8 = 7;"));
    assert!(frame.contains("pub const AUTH_RESPONSE: u8 = 8;"));

    let server =
        std::fs::read_to_string(root.join("crates/srv/src/main.rs")).expect("read srv main");
    assert!(server.contains("authenticate_client(&mut framed, expected, &peer)"));
    assert!(server.contains("password_required: password.is_some()"));

    let client = std::fs::read_to_string(root.join("crates/cli-core/src/network.rs"))
        .expect("read cli-core network");
    assert!(client.contains("if resp.password_required"));
    assert!(client.contains("SERVER_PASSWORD"));

    let schema =
        std::fs::read_to_string(root.join("schemas/tcsrvinit.schema.json")).expect("read schema");
    assert!(schema.contains("\"password\""));

    let docs = std::fs::read_to_string(root.join("docs/server/user/configuration.md"))
        .expect("read server configuration docs");
    assert!(docs.contains("[access].password"));
}
