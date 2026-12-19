//! Startup rc-file parser: comments, `#If mode=tui|repl`, and brace scoping.
//!
//! - A `#If mode=tui` / `#If mode=repl` line gates the next logical command
//!   (a single line or a brace block).
//! - A line wrapped as `{ cmd }` is unwrapped into `cmd`.
//! - A multi-line block must have `{` and `}` on their own lines; every
//!   non-empty line inside the block is emitted as its own command.
//!
//! Returned entries keep their 1-based source line number.

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModeGate {
    Any,
    Tui,
    Repl,
}

fn gate_for(line: &str) -> Option<Option<ModeGate>> {
    let rest = line.strip_prefix("#If")?;
    let rest = rest.trim();
    let mode = rest.strip_prefix("mode=")?.trim().to_ascii_lowercase();
    Some(match mode.as_str() {
        "tui" => Some(ModeGate::Tui),
        "repl" => Some(ModeGate::Repl),
        _ => Some(ModeGate::Any),
    })
}

/// Parse rc text for `mode` (`"tui"` or `"repl"`).
pub fn parse_commands(text: &str, mode: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut pending_gate: Option<ModeGate> = None;
    let mut in_block = false;
    let mut block_allowed = true;

    let allowed = |gate: ModeGate| match gate {
        ModeGate::Any => true,
        ModeGate::Tui => mode.eq_ignore_ascii_case("tui"),
        ModeGate::Repl => mode.eq_ignore_ascii_case("repl"),
    };

    for (idx, raw) in text.lines().enumerate() {
        let lineno = idx + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') && !line.starts_with("#If") {
            continue;
        }
        if let Some(gate) = gate_for(line) {
            if let Some(g) = gate {
                pending_gate = Some(g);
            } else {
                pending_gate = None;
            }
            continue;
        }
        if !in_block {
            let gate = pending_gate.take().unwrap_or(ModeGate::Any);
            if line == "{" {
                in_block = true;
                block_allowed = allowed(gate);
                continue;
            }
            if line.starts_with('{') && line.ends_with('}') && line.len() >= 2 {
                let inner = line[1..line.len() - 1].trim();
                if allowed(gate) && !inner.is_empty() {
                    out.push((lineno, inner.to_string()));
                }
                continue;
            }
            if allowed(gate) {
                out.push((lineno, line.to_string()));
            }
        } else if line == "}" {
            in_block = false;
        } else if block_allowed {
            let inner = line.trim_start_matches('{').trim_end_matches('}').trim();
            if !inner.is_empty() {
                out.push((lineno, inner.to_string()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_blank_lines_and_plain_commands() {
        let text = "\n# comment\nnamespace load std\n";
        assert_eq!(parse_commands(text, "repl"), vec![(3, "namespace load std".to_string())]);
    }

    #[test]
    fn mode_gate_applies_to_next_command_or_block() {
        let text = "#If mode=tui\nsetg QUIET on\n#If mode=repl\nsetg QUIET off\n";
        assert_eq!(parse_commands(text, "tui"), vec![(2, "setg QUIET on".to_string())]);
        assert_eq!(parse_commands(text, "repl"), vec![(4, "setg QUIET off".to_string())]);
    }

    #[test]
    fn single_line_braces_and_multiline_block() {
        let text = "{ setg A 1 }\n{\n setg B 2\n setg C 3\n}\n";
        let cmds = parse_commands(text, "tui");
        assert_eq!(
            cmds,
            vec![
                (1, "setg A 1".to_string()),
                (3, "setg B 2".to_string()),
                (4, "setg C 3".to_string()),
            ]
        );
    }

    #[test]
    fn gated_multiline_block_is_skipped_in_other_mode() {
        let text = "#If mode=tui\n{\n setg X 1\n}\nsetg Y 2\n";
        assert_eq!(parse_commands(text, "repl"), vec![(5, "setg Y 2".to_string())]);
    }
}
