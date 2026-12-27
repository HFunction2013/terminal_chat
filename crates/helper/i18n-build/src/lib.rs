//! Build-time i18n dictionary generator.
//!
//! Parses the controlled-subset TOML dictionaries and emits a Rust source
//! module with a compiled-in lookup table, language detection (environment
//! variable, English fallback) and a `t(key)` lookup. std-only; intended to
//! be used as a build-dependency.
//!
//! Supported dictionary shape:
//!
//! ```toml
//! [menu.file]
//! en = "File"
//! zh = "文件"
//! zh-tw = "檔案"
//! ja = "ファイル"
//! ```
//!
//! Missing entries fall back per language:
//! `ja -> zh-tw -> zh-cn -> en`; `zh-tw -> zh-cn -> en`; `zh-cn -> en`.

struct Entry {
    key: String,
    en: String,
    zh: String,
    zh_tw: String,
    ja: String,
}

fn parse_quoted(s: &str) -> String {
    let Some(inner) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        panic!("i18n: value must be a double-quoted string: {s}");
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn unescape(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_multiline(
    lines: &mut std::iter::Peekable<std::str::Lines<'_>>,
    first_rest: &str,
    delim: &str,
    escapes: bool,
) -> String {
    let mut content = String::new();
    let mut cur = first_rest;
    let mut first = true;
    loop {
        if let Some(idx) = cur.find(delim) {
            content.push_str(&cur[..idx]);
            break;
        }
        if !(first && cur.is_empty()) {
            content.push_str(cur);
            content.push('\n');
        }
        first = false;
        cur = lines.next().unwrap_or("");
        if cur.is_empty() && lines.peek().is_none() {
            panic!("i18n: unterminated multiline string");
        }
    }
    if escapes { unescape(&content) } else { content }
}

fn parse(toml: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut cur: Option<Entry> = None;
    let mut lines = toml.lines().peekable();

    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(k) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if let Some(e) = cur.take() {
                entries.push(e);
            }
            cur = Some(Entry {
                key: k.trim().to_string(),
                en: String::new(),
                zh: String::new(),
                zh_tw: String::new(),
                ja: String::new(),
            });
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            panic!("i18n: malformed line: {line}");
        };
        let k = k.trim();
        let vraw = v.trim();
        // tc-config's TOML serializer emits multiline basic strings when a
        // translation contains newlines; accept single-line and multiline forms.
        let v = if let Some(rest) = vraw.strip_prefix("\"\"\"") {
            parse_multiline(&mut lines, rest, "\"\"\"", true)
        } else if let Some(rest) = vraw.strip_prefix("'''") {
            parse_multiline(&mut lines, rest, "'''", false)
        } else {
            parse_quoted(vraw)
        };
        let e = cur.as_mut().expect("i18n: value appears before its [key]");
        match k {
            "en" => e.en = v,
            "zh" => e.zh = v,
            "zh-tw" | "zh_tw" => e.zh_tw = v,
            "ja" => e.ja = v,
            other => panic!("i18n: unsupported language `{other}` (only en/zh/zh-tw/ja)"),
        }
    }
    if let Some(e) = cur {
        entries.push(e);
    }

    for e in &entries {
        if e.en.is_empty() {
            panic!("i18n: key `{}` is missing its `en` translation", e.key);
        }
    }
    // Reject duplicate keys so a typo cannot silently shadow an entry.
    for (i, a) in entries.iter().enumerate() {
        if let Some(b) = entries.iter().skip(i + 1).find(|b| b.key == a.key) {
            panic!("i18n: duplicate key `{}`", b.key);
        }
    }
    entries
}

/// Generate the Rust source module for the given dictionary TOML text.
pub fn generate(toml: &str) -> String {
    let entries = parse(toml);
    let mut out = String::new();

    out.push_str(
        "// Generated by i18n-build from the plugin-local translations.toml. Do not edit.\n\n",
    );
    out.push_str(
        "#[derive(Clone, Copy, PartialEq, Eq, Debug)]\npub enum Lang { En, ZhCn, ZhTw, Ja }\n\n",
    );

    out.push_str(
        r#"/// Detect the active language from the process environment (`LANGUAGE`, `LC_ALL`,
/// `LC_MESSAGES`, `LANG`); values may be a `:`-separated list, `_` is normalized
/// to `-`; empty values are skipped. Cached behind a `OnceLock`.
pub fn detect_lang_env() -> Lang {
    static LANG: std::sync::OnceLock<Lang> = std::sync::OnceLock::new();
    *LANG.get_or_init(|| {
        for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(var) {
                for item in v.split(':') {
                    let norm = item.trim().to_ascii_lowercase().replace('_', "-");
                    if norm.is_empty() {
                        continue;
                    }
                    return parse_locale(&norm);
                }
            }
        }
        Lang::En
    })
}

/// Normalize a locale token to a supported language; unknown tokens fall back to English.
fn parse_locale(norm: &str) -> Lang {
    let base = norm.split('.').next().unwrap_or(norm).split('@').next().unwrap_or(norm);
    if base == "ja" || base == "ja-jp" {
        Lang::Ja
    } else if base.starts_with("zh") {
        classify_zh(base)
    } else {
        Lang::En
    }
}

/// Split a `zh` tag into Simplified / Traditional: the script subtag (`hans` /
/// `hant`) wins, then a traditional region (`tw` / `hk` / `mo`), and anything
/// else is Simplified. Matching only the whole primary tag misses full
/// BCP-47 tags such as `zh-Hant-TW` (Windows UI languages arrive in that form).
fn classify_zh(base: &str) -> Lang {
    let mut hant = false;
    let mut hans = false;
    let mut traditional_region = false;
    for subtag in base.split('-').skip(1) {
        match subtag {
            "hant" => hant = true,
            "hans" => hans = true,
            "tw" | "hk" | "mo" => traditional_region = true,
            _ => {}
        }
    }
    if hant || (!hans && traditional_region) { Lang::ZhTw } else { Lang::ZhCn }
}
"#,
    );

    out.push_str("const TABLE: &[(&str, &str, &str, &str, &str)] = &[\n");
    for e in &entries {
        out.push_str(&format!(
            "    ({:?}, {:?}, {:?}, {:?}, {:?}),\n",
            e.key, e.en, e.zh, e.zh_tw, e.ja
        ));
    }
    out.push_str("];\n\n");

    out.push_str(
        r#"/// Compiled-in dictionary entries: `(key, en, zh-cn, zh-tw, ja)`. Hosts /
/// plugins report these to the core at init so the runtime registry can
/// translate by key.
#[allow(dead_code)]
pub fn entries() -> &'static [(&'static str, &'static str, &'static str, &'static str, &'static str)] {
    TABLE
}

/// First non-empty candidate, falling back to English.
fn pick<'a>(en: &'a str, candidates: &[&'a str]) -> &'a str {
    for c in candidates {
        if !c.is_empty() {
            return c;
        }
    }
    en
}

/// Look up a message for the active language. Unknown keys and fully empty
/// entries fall back to the generic text; partial entries fall back to English.
pub fn t(key: &str) -> &str {
    t_lang(detect_lang_env(), key)
}

/// Last-resort text when no usable message exists; the translation key is
/// never surfaced to the caller.
fn generic_fallback(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "(message unavailable)",
        Lang::ZhCn => "（消息不可用）",
        Lang::ZhTw => "（訊息無法使用）",
        Lang::Ja => "（メッセージが利用できません）",
    }
}

/// Look up a message for an explicit language (mainly for tests).
pub fn t_lang(lang: Lang, key: &str) -> &str {
    let Some((_, en, zh, zh_tw, ja)) = TABLE.iter().find(|(k, _, _, _, _)| *k == key) else {
        return generic_fallback(lang);
    };
    let text = match lang {
        Lang::En => en,
        Lang::ZhCn => pick(en, &[zh]),
        Lang::ZhTw => pick(en, &[zh_tw, zh]),
        Lang::Ja => pick(en, &[ja, zh_tw, zh]),
    };
    if text.is_empty() {
        generic_fallback(lang)
    } else {
        text
    }
}
"#,
    );

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entries_and_generates_lookup() {
        let src = "[menu.file]\nen = \"File\"\nzh = \"文件\"\nzh-tw = \"檔案\"\nja = \"ファイル\"\n\n[repl.bye]\nen = \"Bye\"\nzh = \"\"\n";
        let code = generate(src);
        assert!(code.contains("\"menu.file\""));
        assert!(code.contains("\"文件\""));
        assert!(code.contains("\"ファイル\""));
    }

    #[test]
    fn entries_accessor_emits_table_reference() {
        let src =
            "[menu.file]\nen = \"File\"\nzh = \"文件\"\nzh-tw = \"檔案\"\nja = \"ファイル\"\n";
        let code = generate(src);
        assert!(
            code.contains(
                "pub fn entries() -> &'static [(&'static str, &'static str, &'static str, &'static str, &'static str)]"
            )
        );
        assert!(code.contains("TABLE"));
        let parsed = parse(src);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].key, "menu.file");
        assert_eq!(parsed[0].en, "File");
        assert_eq!(parsed[0].zh, "文件");
        assert_eq!(parsed[0].zh_tw, "檔案");
        assert_eq!(parsed[0].ja, "ファイル");
    }

    #[test]
    fn unknown_key_falls_back_to_generic_text() {
        let src =
            "[menu.file]\nen = \"File\"\nzh = \"文件\"\nzh-tw = \"檔案\"\nja = \"ファイル\"\n";
        let code = generate(src);
        assert!(code.contains("(message unavailable)"));
        assert!(code.contains("return generic_fallback(lang);"));
    }

    #[test]
    fn decodes_escapes_in_values() {
        let src = r#"[x]
en = "line one\nline two \"quoted\""
zh = "甲\t乙"
zh-tw = "甲\t乙"
ja = "甲\t乙"
"#;
        let parsed = parse(src);
        assert_eq!(parsed[0].en, "line one\nline two \"quoted\"");
        assert_eq!(parsed[0].zh, "甲\t乙");
    }

    #[test]
    fn generated_parser_classifies_script_and_region_subtags() {
        let code = generate("[x]\nen = \"X\"\n");
        assert!(code.contains("fn classify_zh"));
        assert!(code.contains("\"hant\" => hant = true"));
        // `_` locales (LANG=zh_TW.UTF-8) are normalized before parsing.
        assert!(code.contains("replace('_', \"-\")"));
        // The generated helper is plain Rust over `base`; evaluate the same
        // branches in a tiny harness so a regression in the emitted code fails
        // here rather than only on a Traditional Chinese machine.
        let dir = std::env::temp_dir().join(format!("i18n-build-locale-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = format!(
            "{code}\nfn main() {{\n    let cases = [(\"zh-hant-tw\", Lang::ZhTw), (\"zh-hant-hk\", Lang::ZhTw), (\"zh-hant-mo\", Lang::ZhTw), (\"zh-tw\", Lang::ZhTw), (\"zh-hant\", Lang::ZhTw), (\"zh-hans-cn\", Lang::ZhCn), (\"zh-cn\", Lang::ZhCn), (\"zh\", Lang::ZhCn), (\"ja-jp\", Lang::Ja)];\n    for (tag, want) in cases {{\n        assert_eq!(parse_locale(tag), want, \"{{tag}}\");\n    }}\n}}\n"
        );
        let file = dir.join("probe.rs");
        std::fs::write(&file, &src).unwrap();
        let out = dir.join("probe_bin");
        let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
        let status = std::process::Command::new(rustc)
            .args(["--edition", "2021", "-A", "warnings", "-o"])
            .arg(&out)
            .arg(&file)
            .status()
            .expect("rustc must be available to test the generated parser");
        assert!(status.success(), "compiling the generated parser failed");
        let ran = std::process::Command::new(&out).status().unwrap();
        assert!(ran.success(), "generated parser misclassified a locale");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[should_panic(expected = "missing its `en`")]
    fn rejects_missing_english() {
        generate("[x]\nzh = \"甲\"\n");
    }

    #[test]
    #[should_panic(expected = "unsupported language")]
    fn rejects_other_language() {
        generate("[x]\nen = \"X\"\nde = \"X\"\n");
    }

    #[test]
    #[should_panic(expected = "duplicate key")]
    fn rejects_duplicate_key() {
        generate("[x]\nen = \"A\"\n\n[x]\nen = \"B\"\n");
    }

    #[test]
    fn parses_toml_serializer_multiline_strings() {
        let src = "[x]\nen = \"\"\"\nline1\nline2\n\"\"\"\nzh = \"甲\"\n";
        let code = generate(src);
        assert!(code.contains("line1\\nline2\\n"), "{code}");
    }
}
