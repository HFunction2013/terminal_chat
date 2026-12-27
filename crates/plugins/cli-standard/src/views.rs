//! View registrations (#207, #238): `main` plus the remote file viewer view.
//!
//! `files` is backed by a dynamic output component rendered from the remote
//! filesystem (`remote_pwd` + `remote_ls`) and the last `/view` preview.

use libloading::Library;
use safer_ffi::prelude::*;
use std::sync::Mutex;

static REMOTE_VIEW_CACHE: Mutex<Option<String>> = Mutex::new(None);
static REMOTE_PREVIEW: Mutex<Option<(String, String)>> = Mutex::new(None);

const PREVIEW_MAX_BYTES: usize = 16 * 1024;
const PREVIEW_MAX_LINES: usize = 160;

/// Drop the cached remote file view text so the next UI refresh re-queries.
pub fn invalidate_remote_view() {
    if let Ok(mut cache) = REMOTE_VIEW_CACHE.lock() {
        *cache = None;
    }
}

/// Remember the last previewed remote file for the files view.
pub fn set_remote_preview(path: &str, content: &[u8]) {
    let text = String::from_utf8_lossy(content);
    let mut preview = text.lines().take(PREVIEW_MAX_LINES).collect::<Vec<_>>().join("\n");
    if preview.len() > PREVIEW_MAX_BYTES {
        let mut cut = PREVIEW_MAX_BYTES;
        while cut > 0 && !preview.is_char_boundary(cut) {
            cut -= 1;
        }
        preview.truncate(cut);
    }
    if let Ok(mut slot) = REMOTE_PREVIEW.lock() {
        *slot = Some((path.to_string(), preview));
    }
    invalidate_remote_view();
}

fn files_view_active() -> bool {
    let Some(lib) = crate::LIB.get() else { return false };
    cli_core_macros::load_core_symbols!(lib, get_current_view);
    let mut buf: std::mem::ManuallyDrop<safer_ffi::String> =
        std::mem::ManuallyDrop::new(safer_ffi::String::from(String::new()));
    let _ = get_current_view(Out::from(&mut buf));
    std::mem::ManuallyDrop::into_inner(buf).to_string() == "files"
}

/// Whether the active View is the built-in remote file viewer.
pub fn is_files_view_active() -> bool {
    files_view_active()
}

fn render_remote_files() -> String {
    let mut out = String::new();
    if !crate::connection::is_connected() {
        out.push_str(&crate::tr("std.view.files.disconnected"));
        return out;
    }
    let pwd: protos::remote::fs::PwdResponse =
        match crate::connection::rpc("remote_pwd", &protos::remote::fs::PwdRequest {}) {
            Ok(resp) => resp,
            Err(err) => return format!("{}: {err}", crate::tr("std.view.files.disconnected")),
        };
    let ls: protos::remote::fs::LsResponse = match crate::connection::rpc(
        "remote_ls",
        &protos::remote::fs::LsRequest { dir: String::new() },
    ) {
        Ok(resp) => resp,
        Err(err) => return format!("{}: {err}", crate::tr("std.view.files.disconnected")),
    };
    out.push_str(&crate::tr("std.view.files.heading"));
    out.push_str("\n");
    out.push_str(&pwd.directory);
    out.push_str("\n");
    if !ls.success {
        out.push_str(&ls.message);
    } else if ls.entries.is_empty() {
        out.push_str(&crate::tr("std.view.files.empty"));
    } else {
        let mut dirs: Vec<_> = ls.entries.iter().filter(|e| e.is_dir).collect();
        let mut files: Vec<_> = ls.entries.iter().filter(|e| !e.is_dir).collect();
        dirs.sort_by(|a, b| a.name.cmp(&b.name));
        files.sort_by(|a, b| a.name.cmp(&b.name));
        for e in dirs.into_iter().chain(files) {
            out.push_str("  ");
            out.push_str(&e.name);
            if e.is_dir {
                out.push('/');
            }
            out.push('\n');
        }
    }
    out.push_str(&crate::tr("std.view.files.hint"));
    if let Ok(slot) = REMOTE_PREVIEW.lock()
        && let Some((path, body)) = slot.as_ref()
    {
        out.push_str("\n\n");
        out.push_str(&crate::tr("std.view.files.preview").replace("{path}", path));
        out.push('\n');
        out.push_str(body);
    }
    out
}

pub unsafe extern "C" fn remote_files_callback() -> safer_ffi::String {
    if let Ok(cache) = REMOTE_VIEW_CACHE.lock()
        && let Some(text) = cache.as_ref()
    {
        return text.clone().into();
    }
    let text = render_remote_files();
    if let Ok(mut cache) = REMOTE_VIEW_CACHE.lock() {
        *cache = Some(text.clone());
    }
    text.into()
}

/// Register the `main` View and the dynamic remote file viewer View.
pub fn register_views(lib: &Library) {
    cli_core_macros::load_core_symbols!(
        lib,
        register_view,
        attach_view,
        register_view_component_callback
    );
    let _ = register_view(&"main".into(), &"std.view.main".into());
    let _ = register_view(&"files".into(), &"std.view.files_title".into());
    let cb: cli_core_types::ui::ViewComponentFn = remote_files_callback;
    let _ = register_view_component_callback(&"remote-files".into(), &cb);
    // Later cli-standard registrations (menu/sidebar/status) belong to `main`.
    let _ = attach_view(&"main".into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_view_preview_is_bounded_and_cache_invalidates() {
        invalidate_remote_view();
        let big = "x".repeat(PREVIEW_MAX_BYTES * 2);
        set_remote_preview("/remote/big.txt", big.as_bytes());
        let stored = REMOTE_PREVIEW.lock().unwrap().clone().expect("preview stored");
        assert_eq!(stored.0, "/remote/big.txt");
        assert!(stored.1.len() <= PREVIEW_MAX_BYTES);
        invalidate_remote_view();
        assert!(REMOTE_VIEW_CACHE.lock().unwrap().is_none());
    }

    #[test]
    fn remote_view_callback_is_safe_without_core_library() {
        invalidate_remote_view();
        let text = unsafe { remote_files_callback() }.to_string();
        assert!(!text.is_empty());
    }
}
