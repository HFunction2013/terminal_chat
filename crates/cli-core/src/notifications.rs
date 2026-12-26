//! Core notification system (#206): static stack + dynamic entries.
//!
//! Static notifications are `!!`-prefixed lines owned by core; in every front
//! end they are emitted through the push queue, and in UI mode the host also
//! renders the core stack (count badge, right-side bar, expansion state).
//! Dynamic notifications live only in core until they finish: their final form
//! is converted into a static notification and printed once.

use ::safer_ffi::prelude::*;
use cli_core_types::Result;
use hook_macro::register_hook;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticNotification {
    pub id: u64,
    pub text: String,
    pub expanded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicNotification {
    pub id: String,
    pub text: String,
}

static STACK: LazyLock<Mutex<Vec<StaticNotification>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static DYNAMIC: LazyLock<Mutex<Vec<DynamicNotification>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Add the leading `!!` marker unless the text already carries it.
pub(crate) fn with_marker(text: &str) -> String {
    let trimmed = text.trim_end();
    if trimmed.starts_with("!!") { trimmed.to_string() } else { format!("!! {trimmed}") }
}

/// Display line for a static notification (also used by savedInstance #208).
pub(crate) fn static_line(text: &str) -> String {
    with_marker(text)
}

/// Record a static notification and print it via the push queue.
pub(crate) fn push_static(text: &str) -> u64 {
    let display = static_line(text);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    STACK.lock().unwrap().push(StaticNotification { id, text: display.clone(), expanded: false });
    crate::push_queue::tc_cli_push_enqueue(&display.into());
    id
}

/// Finish a dynamic notification: drop the dynamic entry, then emit the final
/// form as a normal static notification (empty final text just cancels it).
pub(crate) fn finish_dynamic(id: &str, final_text: &str) -> bool {
    let before = DYNAMIC.lock().unwrap().len();
    DYNAMIC.lock().unwrap().retain(|d| d.id != id);
    let removed = DYNAMIC.lock().unwrap().len() != before;
    if !final_text.trim().is_empty() {
        push_static(final_text);
    }
    removed
}

#[register_hook]
pub fn notify_static(text: &safer_ffi::String) -> Result {
    let text = text.to_string();
    if !text.trim().is_empty() {
        push_static(&text);
    }
    Result::success()
}

#[register_hook]
pub fn notify_dynamic(id: &safer_ffi::String, text: &safer_ffi::String) -> Result {
    let (id, text) = (id.to_string(), text.to_string());
    let mut list = DYNAMIC.lock().unwrap();
    if let Some(item) = list.iter_mut().find(|d| d.id == id) {
        item.text = text;
    } else {
        list.push(DynamicNotification { id, text });
    }
    Result::success()
}

#[register_hook]
pub fn notify_finish(id: &safer_ffi::String, final_text: &safer_ffi::String) -> Result {
    finish_dynamic(&id.to_string(), &final_text.to_string());
    Result::success()
}

/// Rows `id|expanded|text` in stack order (oldest first).
#[register_hook]
pub fn get_notifications(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let rows: Vec<safer_ffi::String> = STACK
        .lock()
        .unwrap()
        .iter()
        .map(|n| format!("{}|{}|{}", n.id, i32::from(n.expanded), n.text).into())
        .collect();
    out.write(rows.into());
    Result::success()
}

/// Rows `id|text` for the currently dynamic notifications.
#[register_hook]
pub fn get_dynamic_notifications(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let rows: Vec<safer_ffi::String> =
        DYNAMIC.lock().unwrap().iter().map(|d| format!("{}|{}", d.id, d.text).into()).collect();
    out.write(rows.into());
    Result::success()
}

#[register_hook]
pub fn remove_notification(id: &safer_ffi::String) -> Result {
    let id: u64 = id.parse().unwrap_or(0);
    STACK.lock().unwrap().retain(|n| n.id != id);
    Result::success()
}

#[register_hook]
pub fn toggle_notification_expand(id: &safer_ffi::String) -> Result {
    let id: u64 = id.parse().unwrap_or(0);
    for n in STACK.lock().unwrap().iter_mut() {
        if n.id == id {
            n.expanded = !n.expanded;
            break;
        }
    }
    Result::success()
}

#[register_hook]
pub fn clear_notifications() -> Result {
    STACK.lock().unwrap().clear();
    DYNAMIC.lock().unwrap().clear();
    Result::success()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::push_queue::{TEST_LOCK, tc_cli_push_drain};

    fn rows() -> Vec<String> {
        let mut buf: std::mem::ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            std::mem::ManuallyDrop::new(Vec::new().into());
        unsafe {
            let _ = get_notifications(Out::from(&mut buf));
        }
        let v: Vec<safer_ffi::String> = std::mem::ManuallyDrop::into_inner(buf).into();
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn static_stack_push_toggle_remove_and_dynamic_finish() {
        let _guard = TEST_LOCK.lock().unwrap();
        let _ = tc_cli_push_drain();
        unsafe {
            clear_notifications();
            notify_static(&"hello".into());
            notify_static(&"!! already".into());
            let r = rows();
            assert_eq!(r.len(), 2);
            assert!(r[0].ends_with("|!! hello"), "{r:?}");
            assert!(r[1].ends_with("|!! already"), "{r:?}");
            let first_id = r[0].split('|').next().unwrap().to_string();
            toggle_notification_expand(&first_id.clone().into());
            assert!(rows()[0].contains("|1|"), "expanded flag flips: {:?}", rows());
            remove_notification(&first_id.clone().into());
            assert_eq!(rows().len(), 1);

            notify_dynamic(&"job".into(), &"Downloading... (10%)".into());
            notify_dynamic(&"job".into(), &"Downloading... (92.3%)".into());
            assert_eq!(rows().len(), 1, "dynamic entries are not on the static stack");
            let pushed: Vec<String> =
                tc_cli_push_drain().into_iter().map(|s| s.to_string()).collect();
            assert_eq!(pushed, vec!["!! hello".to_string(), "!! already".to_string()]);
            notify_finish(&"job".into(), &"Downloaded".into());
            assert_eq!(rows().len(), 2, "finish converts to a static notification");
            let pushed: Vec<String> =
                tc_cli_push_drain().into_iter().map(|s| s.to_string()).collect();
            assert_eq!(pushed, vec!["!! Downloaded".to_string()]);
            clear_notifications();
        }
    }
}
