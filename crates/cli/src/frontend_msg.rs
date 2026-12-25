//! Text for a front-end that this binary was not compiled with (#212).
//!
//! End users of a release build only need to know that the front-end is missing,
//! in their own language. Debug builds keep the developer hint that names the
//! cargo feature to turn on.

/// Wording for a disabled front-end; `name` is `tui` or `gui`.
// Both front-ends compiled in means no caller reaches this helper.
#[cfg_attr(feature = "enable-gui", allow(dead_code))]
pub fn disabled(name: &str) -> String {
    #[cfg(debug_assertions)]
    {
        let feature = if name == "tui" { "enable-tui" } else { "enable-gui" };
        format!("{name} support is not compiled in; rebuild with `--features {feature}`")
    }
    #[cfg(not(debug_assertions))]
    {
        crate::tr("cli.frontend.disabled").replace("{frontend}", name)
    }
}

#[cfg(test)]
mod tests {
    use super::disabled;

    /// Debug builds must keep the actionable developer hint (#212).
    #[cfg(debug_assertions)]
    #[test]
    fn debug_builds_name_the_cargo_feature() {
        assert!(disabled("gui").contains("--features enable-gui"));
        assert!(disabled("tui").contains("--features enable-tui"));
    }

    /// Release builds only state that the front-end is off, localized (#212).
    #[cfg(not(debug_assertions))]
    #[test]
    fn release_builds_use_the_localized_plain_text() {
        let text = disabled("gui");
        assert!(!text.contains("--features"), "release text must not name a cargo flag");
        assert!(text.contains("gui"), "the front-end name stays in the message");
    }
}
