//! REPL-only build stub for the TUI front-end (#169).
//!
//! When the workspace `enable-tui` feature is off, no TUI code is compiled and
//! `--tui` reports that this build has no TUI support.

pub use crate::host_api::*;
// The REPL path still reaches these through `tui::…`; keep the re-exports even
// when no front-end feature uses them.
#[allow(unused_imports)]
pub use cli_core_types::init_fn_types::*;
#[allow(unused_imports)]
pub use cli_core_types::plugin_fn_types::*;
#[allow(unused_imports)]
pub use cli_core_types::{GetAllPluginsFn, IsConnectedFn, IsNamespaceActiveFn, SetCurrentFreqFn};

/// Placeholder symbol table: REPL-only builds have no TUI/GUI front-end, so the
/// shared `Wiring` type is just a marker that carries the same call signature.
pub struct Wiring;

impl Wiring {
    /// Useless in a REPL-only build: the front-end reports the missing feature
    /// from [`run`] instead, so this only needs to exist.
    pub fn load(_lib: &'static libloading::Library) -> Result<Self, String> {
        Ok(Wiring)
    }
}

/// Placeholder so shared signatures stay type-checked without the TUI crate.
#[allow(clippy::too_many_arguments, unused_variables)]
pub fn run(wiring: &Wiring, auto_connect: bool) -> anyhow::Result<()> {
    let _ = (wiring, auto_connect);
    // Release builds say it plainly and localized; debug keeps the hint (#212).
    anyhow::bail!("{}", crate::frontend_msg::disabled("tui"))
}
