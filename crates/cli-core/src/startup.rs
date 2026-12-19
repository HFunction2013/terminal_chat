//! Startup progress state exposed to plugins (#172).
use cli_core_types::Result;
use hook_macro::register_hook;
use safer_ffi::prelude::*;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static STARTUP: AtomicBool = AtomicBool::new(false);
static LABEL: Mutex<String> = Mutex::new(String::new());

/// Returns whether startup command/rc execution is still in progress.
#[register_hook]
pub fn is_startup() -> i32 {
    STARTUP.load(Ordering::SeqCst) as i32
}

/// Update the startup progress-bar label during startup.
#[register_hook]
pub fn modify_pb_label(label: &safer_ffi::String) -> Result {
    if STARTUP.load(Ordering::SeqCst) {
        *LABEL.lock().unwrap() = label.to_string();
    }
    Result::success()
}

/// Host hook to mark startup begin/end (#172).
#[register_hook]
pub fn set_startup_state(on: &i32) -> Result {
    set_startup(*on != 0);
    Result::success()
}

/// Host-side mark startup begin/end and read current label.
pub fn set_startup(on: bool) {
    STARTUP.store(on, Ordering::SeqCst);
}
pub fn pb_label() -> String {
    LABEL.lock().unwrap().clone()
}
