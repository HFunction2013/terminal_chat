//! Issue #237 — https://github.com/HFunction2013/terminal_chat/issues/237
//!
//! Built-in remote file viewer View with dynamic output component.

#[test]
fn remote_file_viewer_view_and_callback_are_registered() {
    let views = include_str!("../../../../plugins/cli-standard/src/views.rs");
    assert!(views.contains("register_view(&\"files\""));
    assert!(views.contains("register_view_component_callback"));
    assert!(views.contains("render_remote_files"));
    let core = include_str!("../../../../cli-core/src/registered_ui.rs");
    assert!(core.contains("fn register_view_component_callback"));
}
