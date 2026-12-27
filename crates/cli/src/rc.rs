//! Startup rc-file parser: comments, `#If` boolean expressions, and brace scoping.
//!
//! - A `#If <expr>` line gates the next logical command (a single line or a
//!   brace block). Expressions combine `mode=<value>` atoms with the
//!   operators `Not`, `And`, `Xor`, `Or` and parentheses. Everything is
//!   case-sensitive: keys, values and operator names must match exactly.
//!   Precedence, tightest first: `Not` > `And` > `Xor` > `Or`; the binary
//!   operators are left-associative, as in mainstream languages.
//! - `mode=repl` matches the REPL, `mode=tui` only the TUI, `mode=gui` only
//!   the GUI, and `mode=ui` both the TUI and the GUI together.
//! - A malformed expression evaluates to false and is reported as a warning;
//!   the gated command is skipped rather than executed.
//! - A line wrapped as `{ cmd }` is unwrapped into `cmd`.
//! - A multi-line block must have `{` and `}` on their own lines; every
//!   non-empty line inside the block is emitted as its own command.
//!
//! Returned entries keep their 1-based source line number.

const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    LParen,
    RParen,
    Eq,
    Word(String),
}

fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut chars = src.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        match c {
            '(' => {
                chars.next();
                tokens.push(Token::LParen);
            }
            ')' => {
                chars.next();
                tokens.push(Token::RParen);
            }
            '=' => {
                chars.next();
                tokens.push(Token::Eq);
            }
            c if c.is_ascii_alphanumeric() || c == '_' || c == '-' => {
                let mut word = String::new();
                while let Some(&c) = chars.peek() {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        word.push(c);
                        chars.next();
                    } else {
                        break;
                    }
                }
                tokens.push(Token::Word(word));
            }
            other => return Err(format!("unexpected character `{other}`")),
        }
    }
    Ok(tokens)
}

fn eval_atom(key: &str, value: &str, mode: &str) -> Result<bool, String> {
    if key != "mode" {
        return Err(format!("unknown condition `{key}`"));
    }
    match value {
        "repl" => Ok(mode == "repl"),
        "tui" => Ok(mode == "tui"),
        "gui" => Ok(mode == "gui"),
        "ui" => Ok(mode == "tui" || mode == "gui"),
        other => Err(format!("unknown mode `{other}`")),
    }
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    mode: &'a str,
    depth: usize,
}

impl Parser<'_> {
    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).cloned();
        if token.is_some() {
            self.pos += 1;
        }
        token
    }

    fn eat_keyword(&mut self, keyword: &str) -> bool {
        if let Some(Token::Word(word)) = self.tokens.get(self.pos)
            && word == keyword
        {
            self.pos += 1;
            return true;
        }
        false
    }

    fn parse(&mut self) -> Result<bool, String> {
        let value = self.parse_or()?;
        if self.pos != self.tokens.len() {
            return Err("unexpected trailing tokens".to_string());
        }
        Ok(value)
    }

    /// `or_expr := xor_expr ( Or xor_expr )*`
    fn parse_or(&mut self) -> Result<bool, String> {
        let mut value = self.parse_xor()?;
        while self.eat_keyword("Or") {
            let rhs = self.parse_xor()?;
            value = value || rhs;
        }
        Ok(value)
    }

    /// `xor_expr := and_expr ( Xor and_expr )*`
    fn parse_xor(&mut self) -> Result<bool, String> {
        let mut value = self.parse_and()?;
        while self.eat_keyword("Xor") {
            let rhs = self.parse_and()?;
            value ^= rhs;
        }
        Ok(value)
    }

    /// `and_expr := not_expr ( And not_expr )*`
    fn parse_and(&mut self) -> Result<bool, String> {
        let mut value = self.parse_not()?;
        while self.eat_keyword("And") {
            let rhs = self.parse_not()?;
            value = value && rhs;
        }
        Ok(value)
    }

    /// `not_expr := Not not_expr | primary`
    fn parse_not(&mut self) -> Result<bool, String> {
        if self.eat_keyword("Not") {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return Err("expression nested too deeply".to_string());
            }
            let value = self.parse_not();
            self.depth -= 1;
            return Ok(!value?);
        }
        self.parse_primary()
    }

    /// `primary := '(' or_expr ')' | atom`
    fn parse_primary(&mut self) -> Result<bool, String> {
        match self.next() {
            Some(Token::LParen) => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err("expression nested too deeply".to_string());
                }
                let value = self.parse_or()?;
                self.depth -= 1;
                if self.next() != Some(Token::RParen) {
                    return Err("missing `)`".to_string());
                }
                Ok(value)
            }
            Some(Token::Word(key)) => {
                if self.next() != Some(Token::Eq) {
                    return Err(format!("expected `=` after `{key}`"));
                }
                match self.next() {
                    Some(Token::Word(value)) => eval_atom(&key, &value, self.mode),
                    _ => Err(format!("expected a value after `{key}=`")),
                }
            }
            Some(Token::RParen) => Err("unexpected `)`".to_string()),
            Some(Token::Eq) => Err("unexpected `=`".to_string()),
            None => Err("unexpected end of expression".to_string()),
        }
    }
}

/// Evaluate one `#If` expression against the active front end (`repl`, `tui`
/// or `gui`).
fn eval_gate(expr: &str, mode: &str) -> Result<bool, String> {
    let tokens = tokenize(expr)?;
    if tokens.is_empty() {
        return Err("empty expression".to_string());
    }
    Parser { tokens, pos: 0, mode, depth: 0 }.parse()
}

/// The expression of an `#If` directive, or `None` when `line` is an ordinary
/// comment. `#Ifx` / `#If: note` are comments, not directives.
fn gate_expr(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("#If")?;
    match rest.chars().next() {
        None => Some(""),
        Some(c) if c.is_whitespace() || c == '(' => Some(rest.trim()),
        _ => None,
    }
}

/// Commands selected for `mode`, plus `(line number, message)` warnings for
/// malformed `#If` expressions.
pub fn parse_commands_reporting(
    text: &str,
    mode: &str,
) -> (Vec<(usize, String)>, Vec<(usize, String)>) {
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    let mut pending_gate: Option<bool> = None;
    let mut in_block = false;
    let mut block_allowed = true;

    for (idx, raw) in text.lines().enumerate() {
        let lineno = idx + 1;
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(expr) = gate_expr(line) {
            if in_block {
                warnings.push((lineno, "nested #If inside a block is ignored".to_string()));
                continue;
            }
            match eval_gate(expr, mode) {
                Ok(allowed) => pending_gate = Some(allowed),
                Err(err) => {
                    warnings.push((lineno, format!("invalid #If expression: {err}")));
                    pending_gate = Some(false);
                }
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if !in_block {
            let allowed = pending_gate.take().unwrap_or(true);
            if line == "{" {
                in_block = true;
                block_allowed = allowed;
                continue;
            }
            if line.starts_with('{') && line.ends_with('}') && line.len() >= 2 {
                let inner = line[1..line.len() - 1].trim();
                if allowed && !inner.is_empty() {
                    out.push((lineno, inner.to_string()));
                }
                continue;
            }
            if allowed {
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
    (out, warnings)
}

/// Parse rc text for `mode` (`"tui"`, `"repl"` or `"gui"`).
#[cfg_attr(not(test), allow(dead_code))]
pub fn parse_commands(text: &str, mode: &str) -> Vec<(usize, String)> {
    parse_commands_reporting(text, mode).0
}

/// Lowest-priority startup defaults declared as comment directives in rc files.
/// Both directives are order-independent and may appear anywhere in a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RcDefaults {
    /// `# default mode = REPL|TUI|GUI`, normalized to lower case.
    pub mode: Option<String>,
    /// `# Initial plugin = <plugin-name>` (e.g. `cli-standard`).
    pub initial_plugin: Option<String>,
}

/// Parse directive-shaped comment lines. Returns `Some((key, value))` for the
/// two recognized directives, `None` for ordinary comments.
fn directive_parts(line: &str) -> Option<(String, String)> {
    let body = line.trim().strip_prefix('#')?.trim();
    let (key, value) = body.split_once('=')?;
    let key = key.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    if matches!(key.as_str(), "default mode" | "initial plugin") {
        Some((key, value.trim().to_string()))
    } else {
        None
    }
}

/// Extract `# default mode` / `# Initial plugin` directives from rc text.
/// Unknown or invalid directives stay comments, produce a warning, and never
/// become executable commands. A later valid directive overwrites an earlier one.
pub fn parse_directives_reporting(text: &str) -> (RcDefaults, Vec<(usize, String)>) {
    let mut out = RcDefaults::default();
    let mut warnings = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let lineno = idx + 1;
        let Some((key, value)) = directive_parts(raw) else { continue };
        match key.as_str() {
            "default mode" => match value.to_ascii_lowercase().as_str() {
                "repl" => out.mode = Some("repl".to_string()),
                "tui" => out.mode = Some("tui".to_string()),
                "gui" => out.mode = Some("gui".to_string()),
                _ => warnings.push((
                    lineno,
                    format!("invalid default mode `{value}` (expected REPL, TUI or GUI)"),
                )),
            },
            "initial plugin" => {
                if value.is_empty() {
                    warnings.push((lineno, "invalid Initial plugin: plugin name is empty".into()));
                } else {
                    out.initial_plugin = Some(value);
                }
            }
            _ => {}
        }
    }
    (out, warnings)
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

    #[test]
    fn mode_atoms_cover_repl_tui_gui_and_ui() {
        assert!(eval_gate("mode=repl", "repl").unwrap());
        assert!(!eval_gate("mode=repl", "tui").unwrap());
        assert!(!eval_gate("mode=repl", "gui").unwrap());
        // `mode=tui` is the TUI only; the GUI is not matched.
        assert!(eval_gate("mode=tui", "tui").unwrap());
        assert!(!eval_gate("mode=tui", "gui").unwrap());
        assert!(!eval_gate("mode=tui", "repl").unwrap());
        assert!(eval_gate("mode=gui", "gui").unwrap());
        assert!(!eval_gate("mode=gui", "tui").unwrap());
        assert!(!eval_gate("mode=gui", "repl").unwrap());
        // `mode=ui` matches both windowed front ends together.
        assert!(eval_gate("mode=ui", "tui").unwrap());
        assert!(eval_gate("mode=ui", "gui").unwrap());
        assert!(!eval_gate("mode=ui", "repl").unwrap());
        // Free whitespace around `=` is allowed.
        assert!(eval_gate("mode = tui", "tui").unwrap());
    }

    #[test]
    fn expressions_are_case_sensitive() {
        for expr in [
            "mode=TUI",
            "MODE=tui",
            "mode=Repl",
            "mode=UI",
            "mode=tui and mode=tui",
            "mode=tui AND mode=tui",
            "mode=tui or mode=gui",
            "mode=tui xor mode=gui",
            "mode=tui And NOT mode=gui",
            "not mode=tui",
        ] {
            assert!(eval_gate(expr, "tui").is_err(), "{expr} should be rejected");
        }
        assert!(eval_gate("Not mode=repl And mode=tui", "tui").unwrap());
    }

    #[test]
    fn not_binds_tighter_than_and() {
        // Not mode=repl And mode=tui == (Not mode=repl) And mode=tui.
        assert!(eval_gate("Not mode=repl And mode=tui", "tui").unwrap());
        assert!(!eval_gate("Not mode=repl And mode=tui", "repl").unwrap());
        // Double negation and `Not` over a parenthesised group.
        assert!(eval_gate("Not Not mode=repl", "repl").unwrap());
        assert!(eval_gate("Not (mode=repl Or mode=gui)", "tui").unwrap());
        assert!(!eval_gate("Not (mode=repl Or mode=gui)", "gui").unwrap());
    }

    #[test]
    fn and_binds_tighter_than_xor_and_xor_than_or() {
        // Or is loosest: mode=repl Or (mode=ui And mode=tui).
        assert!(!eval_gate("mode=repl Or mode=ui And mode=tui", "gui").unwrap());
        assert!(eval_gate("mode=repl Or mode=ui And mode=tui", "tui").unwrap());
        assert!(eval_gate("mode=repl Or mode=ui And mode=tui", "repl").unwrap());
        // And binds tighter than Xor: mode=repl Xor (mode=ui And mode=gui).
        assert!(eval_gate("mode=repl Xor mode=ui And mode=gui", "gui").unwrap());
        assert!(!eval_gate("mode=repl Xor mode=ui And mode=gui", "tui").unwrap());
        assert!(eval_gate("mode=repl Xor mode=ui And mode=gui", "repl").unwrap());
        // Xor binds tighter than Or: (mode=ui Xor mode=tui) Or mode=tui is
        // true in the TUI; `mode=ui Xor (mode=tui Or mode=tui)` would be false.
        assert!(eval_gate("mode=ui Xor mode=tui Or mode=tui", "tui").unwrap());
        // Xor is exclusive.
        assert!(!eval_gate("mode=ui Xor mode=gui", "gui").unwrap());
        assert!(eval_gate("mode=ui Xor mode=gui", "tui").unwrap());
        assert!(!eval_gate("mode=ui Xor mode=gui", "repl").unwrap());
    }

    #[test]
    fn parentheses_override_precedence() {
        assert!(!eval_gate("(mode=repl Or mode=tui) And mode=ui", "gui").unwrap());
        assert!(!eval_gate("(mode=repl Or mode=tui) And mode=ui", "repl").unwrap());
        assert!(eval_gate("(mode=repl Or mode=tui) And mode=ui", "tui").unwrap());
        assert!(eval_gate("((mode=ui))", "tui").unwrap());
        assert!(eval_gate("((mode=ui))", "gui").unwrap());
    }

    #[test]
    fn boolean_gate_selects_commands_and_blocks() {
        let text = "\
#If mode=repl Or mode=ui
setg A 1
#If Not mode=repl And mode=tui
{
  setg B 2
}
#If (mode=ui Xor mode=gui) Or mode=repl
setg C 3
setg D 4
";
        let repl: Vec<String> = parse_commands(text, "repl").into_iter().map(|(_, l)| l).collect();
        let tui: Vec<String> = parse_commands(text, "tui").into_iter().map(|(_, l)| l).collect();
        let gui: Vec<String> = parse_commands(text, "gui").into_iter().map(|(_, l)| l).collect();
        assert_eq!(repl, vec!["setg A 1", "setg C 3", "setg D 4"]);
        assert_eq!(tui, vec!["setg A 1", "setg B 2", "setg C 3", "setg D 4"]);
        // gui: A is true (ui), B is false (Not repl And tui), C is false
        // (ui Xor gui), and D is ungated.
        assert_eq!(gui, vec!["setg A 1", "setg D 4"]);
    }

    #[test]
    fn malformed_expressions_warn_and_skip_the_gated_command() {
        let text = "\
#If mode=tui And
setg A 1
#If mode=web
setg B 2
#If
setg C 3
#If mode=tui Or (mode=repl
setg D 4
setg E 5
";
        let (cmds, warnings) = parse_commands_reporting(text, "tui");
        assert_eq!(cmds, vec![(9, "setg E 5".to_string())]);
        let lines: Vec<usize> = warnings.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, vec![1, 3, 5, 7]);
        assert!(warnings.iter().all(|(_, msg)| msg.contains("invalid #If expression")));
    }

    #[test]
    fn malformed_or_comment_like_lines_are_never_executed() {
        let text = "#Ifx\n#If: note\n#If mode=tui\nsetg A 1\n";
        let (cmds, warnings) = parse_commands_reporting(text, "tui");
        assert_eq!(cmds, vec![(4, "setg A 1".to_string())]);
        assert!(warnings.is_empty(), "#Ifx and #If: are plain comments: {warnings:?}");
    }

    #[test]
    fn startup_directives_are_order_independent_and_last_wins() {
        let a = "# default mode = TUI\n# Initial plugin = cli-standard\nnamespace load std\n";
        let b = "# Initial plugin = cli-standard\n# default mode = TUI\nnamespace load std\n";
        let (da, wa) = parse_directives_reporting(a);
        let (db, wb) = parse_directives_reporting(b);
        assert!(wa.is_empty() && wb.is_empty());
        assert_eq!(da, db);
        assert_eq!(da.mode.as_deref(), Some("tui"));
        assert_eq!(da.initial_plugin.as_deref(), Some("cli-standard"));
        // Directive comments never leak into the executed command list.
        assert_eq!(
            parse_commands(a, "tui"),
            vec![(3, "namespace load std".to_string())]
        );

        let (last, warnings) = parse_directives_reporting(
            "# default mode = REPL\n# default mode = GUI\n# Initial plugin = one\n# Initial plugin = two\n",
        );
        assert!(warnings.is_empty());
        assert_eq!(last.mode.as_deref(), Some("gui"));
        assert_eq!(last.initial_plugin.as_deref(), Some("two"));
    }

    #[test]
    fn startup_directives_accept_spacing_case_and_warn_on_invalid_values() {
        let (d, w) = parse_directives_reporting(
            "  #Default   Mode = RePl\n#initial plugin=My-Plugin\n",
        );
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(d.mode.as_deref(), Some("repl"));
        assert_eq!(d.initial_plugin.as_deref(), Some("My-Plugin"));

        let (d, warnings) = parse_directives_reporting(
            "# default mode = WEB\n# Initial plugin =   \n# ordinary comment\n",
        );
        assert_eq!(d, RcDefaults::default());
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].1.contains("invalid default mode"), "{warnings:?}");
        assert!(warnings[1].1.contains("Initial plugin"), "{warnings:?}");
    }
}
