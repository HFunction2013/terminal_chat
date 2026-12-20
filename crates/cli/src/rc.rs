//! Startup rc-file parser: comments, `#If` boolean expressions, and brace scoping.
//!
//! - A `#If <expr>` line gates the next logical command (a single line or a
//!   brace block). Expressions combine `mode=<value>` atoms with the
//!   case-insensitive operators `Not`, `And`, `Xor`, `Or` and parentheses.
//!   Precedence, tightest first: `Not` > `And` > `Xor` > `Or`; the binary
//!   operators are left-associative, as in mainstream languages.
//! - `mode=repl` matches the REPL, `mode=tui` matches the TUI and the GUI (the
//!   GUI mirrors the TUI layout), and `mode=gui` matches only the GUI.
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
    let mode = mode.to_ascii_lowercase();
    match value.to_ascii_lowercase().as_str() {
        "repl" => Ok(mode == "repl"),
        "tui" => Ok(mode == "tui" || mode == "gui"),
        "gui" => Ok(mode == "gui"),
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
            && word.eq_ignore_ascii_case(keyword)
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
        while self.eat_keyword("or") {
            let rhs = self.parse_xor()?;
            value = value || rhs;
        }
        Ok(value)
    }

    /// `xor_expr := and_expr ( Xor and_expr )*`
    fn parse_xor(&mut self) -> Result<bool, String> {
        let mut value = self.parse_and()?;
        while self.eat_keyword("xor") {
            let rhs = self.parse_and()?;
            value ^= rhs;
        }
        Ok(value)
    }

    /// `and_expr := not_expr ( And not_expr )*`
    fn parse_and(&mut self) -> Result<bool, String> {
        let mut value = self.parse_not()?;
        while self.eat_keyword("and") {
            let rhs = self.parse_not()?;
            value = value && rhs;
        }
        Ok(value)
    }

    /// `not_expr := Not not_expr | primary`
    fn parse_not(&mut self) -> Result<bool, String> {
        if self.eat_keyword("not") {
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
    fn mode_atoms_cover_repl_tui_and_gui() {
        assert!(eval_gate("mode=repl", "repl").unwrap());
        assert!(!eval_gate("mode=repl", "tui").unwrap());
        assert!(!eval_gate("mode=repl", "gui").unwrap());
        // The GUI mirrors the TUI layout, so both satisfy `mode=tui`.
        assert!(eval_gate("mode=tui", "tui").unwrap());
        assert!(eval_gate("mode=tui", "gui").unwrap());
        assert!(!eval_gate("mode=tui", "repl").unwrap());
        assert!(eval_gate("mode=gui", "gui").unwrap());
        assert!(!eval_gate("mode=gui", "tui").unwrap());
        assert!(!eval_gate("mode=gui", "repl").unwrap());
        // Case-insensitive keywords, mode value and free whitespace around `=`.
        assert!(eval_gate("mode = TUI and not mode=GUI", "tui").unwrap());
        assert!(!eval_gate("mode = TUI and not mode=GUI", "gui").unwrap());
        assert!(eval_gate("MODE=repl", "repl").is_err(), "condition keys are lowercase `mode`");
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
        // Or is loosest: mode=repl Or (mode=tui And mode=gui).
        assert!(eval_gate("mode=repl Or mode=tui And mode=gui", "gui").unwrap());
        assert!(!eval_gate("mode=repl Or mode=tui And mode=gui", "tui").unwrap());
        assert!(eval_gate("mode=repl Or mode=tui And mode=gui", "repl").unwrap());
        // And binds tighter than Xor: mode=repl Xor (mode=tui And mode=gui).
        assert!(eval_gate("mode=repl Xor mode=tui And mode=gui", "gui").unwrap());
        assert!(!eval_gate("mode=repl Xor mode=tui And mode=gui", "tui").unwrap());
        assert!(eval_gate("mode=repl Xor mode=tui And mode=gui", "repl").unwrap());
        // Xor binds tighter than Or: (mode=tui Xor mode=gui) Or mode=gui is
        // true in the GUI; `mode=tui Xor (mode=gui Or mode=gui)` would be false.
        assert!(eval_gate("mode=tui Xor mode=gui Or mode=gui", "gui").unwrap());
        // Xor is exclusive and left-associative.
        assert!(!eval_gate("mode=tui Xor mode=gui", "gui").unwrap());
        assert!(eval_gate("mode=tui Xor mode=gui", "tui").unwrap());
        assert!(eval_gate("mode=tui Xor mode=tui Xor mode=gui", "gui").unwrap());
    }

    #[test]
    fn parentheses_override_precedence() {
        assert!(eval_gate("(mode=repl Or mode=tui) And mode=gui", "gui").unwrap());
        assert!(!eval_gate("(mode=repl Or mode=tui) And mode=gui", "repl").unwrap());
        assert!(!eval_gate("(mode=repl Or mode=tui) And mode=gui", "tui").unwrap());
        assert!(eval_gate("((mode=tui))", "tui").unwrap());
    }

    #[test]
    fn boolean_gate_selects_commands_and_blocks() {
        let text = "\
#If mode=repl Or mode=gui
setg A 1
#If Not mode=repl And mode=tui
{
  setg B 2
}
#If (mode=tui Xor mode=gui) Or mode=repl
setg C 3
setg D 4
";
        let repl: Vec<String> = parse_commands(text, "repl").into_iter().map(|(_, l)| l).collect();
        let tui: Vec<String> = parse_commands(text, "tui").into_iter().map(|(_, l)| l).collect();
        let gui: Vec<String> = parse_commands(text, "gui").into_iter().map(|(_, l)| l).collect();
        assert_eq!(repl, vec!["setg A 1", "setg C 3", "setg D 4"]);
        assert_eq!(tui, vec!["setg B 2", "setg C 3", "setg D 4"]);
        // gui: A is true, B is true (Not repl And tui), C is false
        // (tui Xor gui), and D is ungated.
        assert_eq!(gui, vec!["setg A 1", "setg B 2", "setg D 4"]);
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
}
