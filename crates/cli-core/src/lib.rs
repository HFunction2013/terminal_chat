mod aliases;
mod cmd_state;
mod freq_state;
mod frontend;
mod global_settings;
mod i18n;
mod init;
mod macros;
mod network;
mod notifications;
mod plugins;
mod print_content;
mod push_queue;
mod registered_commands;
mod registered_options;
mod registered_ui;
mod restart;
mod run_commands;
mod saved_instances;
mod session_settings;
pub mod startup;
mod terminal_hooks;

/// Reserved internal prompt namespace (leading underscore convention).
pub const INTERNAL_NAMESPACE: &str = "_internal";
