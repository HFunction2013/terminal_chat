//! REPL-only build stub for the TUI front-end (#169).
//!
//! When the workspace `enable-tui` feature is off, no TUI code is compiled and
//! `--tui` reports that this build has no TUI support.

pub use crate::host_api::*;
pub use cli_core_types::init_fn_types::*;
pub use cli_core_types::plugin_fn_types::*;
pub use cli_core_types::{GetAllPluginsFn, IsConnectedFn, IsNamespaceActiveFn, SetCurrentFreqFn};

/// Placeholder so shared signatures stay type-checked without the TUI crate.
#[allow(clippy::too_many_arguments, unused_variables)]
pub fn run(
    run_command: &RunCommandFn,
    take_pushes: &PushDrainFn,
    get_option: &GetOptionFn,
    get_session: Option<&GetOptionFn>,
    set_tui_mode: &SetTuiModeFn,
    output_drain: &OutputDrainFn,
    remote_list_dir: Option<&ListRemoteDirFn>,
    is_connected: Option<&IsConnectedFn>,
    registered_options: Option<&GetRegisteredOptionsFn>,
    option_values: Option<&GetOptionValuesFn>,
    list_commands: Option<&ListCommandsFn>,
    list_subcommands: Option<&ListSubcommandsFn>,
    arg_spec: Option<&ArgSpecFn>,
    complete_arg: Option<&CompleteArgHostFn>,
    set_interrupted: Option<&SetInterruptedFn>,
    set_current_freq: Option<&SetCurrentFreqFn>,
    terminal_busy: Option<&TerminalBusyFn>,
    get_menu_items: Option<&GetMenuItemsFn>,
    get_form_spec: Option<&GetFormSpecFn>,
    get_bottom_fragments: Option<&GetBottomFragmentsFn>,
    get_side_sections: Option<&GetSideSectionsFn>,
    get_side_items: Option<&GetSideItemsFn>,
    get_all_plugins: Option<&GetAllPluginsFn>,
    is_namespace_active: Option<&IsNamespaceActiveFn>,
    auto_connect: bool,
) -> anyhow::Result<()> {
    let _ = auto_connect;
    anyhow::bail!("this build has no TUI support (compiled with `--no-default-features`)")
}
