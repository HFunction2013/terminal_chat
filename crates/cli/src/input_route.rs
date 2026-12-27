//! Command-line input routing shared by the REPL, TUI and GUI hosts (#209).
//!
//! Two concerns live here:
//! - `PREFER_NAKED_COMMANDS`: decides whether a submitted line is a command or
//!   a literal chat message; `/` always marks a command.
//! - Inline `option=value` prefixes: the host only needs the *effective* argv
//!   for its own checks (builtins, forms, confirmations); the actual temporary
//!   option override is applied and restored in cli-core's `run_command`.

/// What a submitted input line means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Routed {
    /// A command line (without the leading `/` marker).
    Command(String),
    /// Literal chat message text to send to the current frequency.
    Message(String),
}

/// Decide whether `line` is a command or a literal message.
///
/// * A leading `/` always starts a command (the slash is stripped).
/// * `prefer_naked` (`PREFER_NAKED_COMMANDS` on): bare input is a command;
///   a leading `-` marks the literal message (the dash is stripped).
/// * off (default): bare input is a literal message.
///
/// An empty remainder is returned as `None`.
pub(crate) fn route_input(line: &str, prefer_naked: bool) -> Option<Routed> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('/') {
        let cmd = rest.trim();
        return if cmd.is_empty() { None } else { Some(Routed::Command(cmd.to_string())) };
    }
    if prefer_naked {
        if let Some(rest) = trimmed.strip_prefix('-') {
            let text = rest.trim();
            return if text.is_empty() { None } else { Some(Routed::Message(text.to_string())) };
        }
        return Some(Routed::Command(trimmed.to_string()));
    }
    Some(Routed::Message(trimmed.to_string()))
}

/// argv that sends `text` as a literal message via the initial plugin's
/// default action (cli-standard `msg`: whole current frequency).
pub(crate) fn message_argv(text: String) -> Vec<String> {
    vec!["msg".to_string(), text]
}

/// Is `token` a valid `KEY=value` inner-option token? Returns the upper-cased
/// key.
#[cfg_attr(not(feature = "enable-tui"), allow(dead_code))]
fn inline_option_key(token: &str) -> Option<String> {
    let (key, _) = token.split_once('=')?;
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return None,
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some(key.to_ascii_uppercase())
}

/// Split leading `option=value` tokens off a command argv.
/// Returns `(overrides, effective_argv)`; the overrides stay in the argv handed
/// to cli-core, this is only the host's view of "which command is this".
#[cfg_attr(not(feature = "enable-tui"), allow(dead_code))]
pub(crate) fn split_inline_options(argv: &[String]) -> (Vec<(String, String)>, Vec<String>) {
    let mut overrides = Vec::new();
    let mut rest = 0;
    for (i, tok) in argv.iter().enumerate() {
        let Some(key) = inline_option_key(tok) else { break };
        let value = tok.split_once('=').map(|(_, v)| v.to_string()).unwrap_or_default();
        overrides.push((key, value));
        rest = i + 1;
    }
    (overrides, argv[rest..].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn plain_input_is_a_command_when_naked_commands_are_preferred() {
        assert_eq!(route_input("msg hi", true), Some(Routed::Command("msg hi".into())));
        assert_eq!(route_input("-hello world", true), Some(Routed::Message("hello world".into())));
        assert_eq!(route_input("/connect", true), Some(Routed::Command("connect".into())));
    }

    #[test]
    fn plain_input_is_a_message_when_naked_commands_are_off() {
        assert_eq!(route_input("hello world", false), Some(Routed::Message("hello world".into())));
        assert_eq!(route_input("/msg hi", false), Some(Routed::Command("msg hi".into())));
        assert_eq!(route_input("-hello", false), Some(Routed::Message("-hello".into())));
    }

    #[test]
    fn empty_and_marker_only_input_is_ignored() {
        assert_eq!(route_input("   ", false), None);
        assert_eq!(route_input("/", false), None);
        assert_eq!(route_input(" / ", true), None);
        assert_eq!(route_input(" - ", true), None);
    }

    #[test]
    fn multiple_inline_options_are_split_off() {
        let argv = v(&["EDITOR=notepad", "QUIET=no", "editor", "a.txt"]);
        let (overrides, argv) = split_inline_options(&argv);
        assert_eq!(
            overrides,
            vec![
                ("EDITOR".to_string(), "notepad".to_string()),
                ("QUIET".to_string(), "no".to_string())
            ]
        );
        assert_eq!(argv, v(&["editor", "a.txt"]));
    }

    #[test]
    fn non_option_tokens_stay_in_the_command() {
        let argv = v(&["msg", "A=B", "x"]);
        let (overrides, argv) = split_inline_options(&argv);
        assert!(overrides.is_empty());
        assert_eq!(argv, v(&["msg", "A=B", "x"]));
    }

    #[test]
    fn invalid_key_shapes_are_not_options() {
        let argv = v(&["1AB=x", "msg"]);
        let (overrides, _) = split_inline_options(&argv);
        assert!(overrides.is_empty());
        let argv = v(&["A-B=x", "msg"]);
        let (overrides, _) = split_inline_options(&argv);
        assert!(overrides.is_empty());
    }

    #[test]
    fn literal_message_routes_to_msg_argv() {
        assert_eq!(message_argv("hi".into()), v(&["msg", "hi"]));
    }
}
