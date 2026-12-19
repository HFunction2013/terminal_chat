//! Optional GUI front-end skeleton (feature `enable-gui`).
//! Reuses cli-core state and plugin registration; native egui binding is
//! tracked by the release matrix. Without the feature `--gui` is rejected.

/// Returns true when this build includes the GUI front-end.
pub const ENABLED: bool = cfg!(feature = "enable-gui");

/// Launch the GUI. Without `enable-gui` this reports the missing feature.
pub fn launch() -> Result<(), String> {
    if ENABLED {
        println!("terminal_chat GUI (egui front-end)");
        Ok(())
    } else {
        Err("GUI support is not compiled in; rebuild with `--features enable-gui`".into())
    }
}
