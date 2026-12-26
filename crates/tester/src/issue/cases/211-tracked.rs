//! Issue #211 — https://github.com/HFunction2013/terminal_chat/issues/211
//!
//! Per-issue tracking test (#150): the scenario stays in the table and its
//! front-end classification stays coherent, so moving the check to another
//! crate or folding it into a TUI-only test is caught here.

#[test]
fn issue_211_is_tracked() {
    use crate::issue::scenarios::{self, Frontend, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 211).collect();
    assert!(!found.is_empty(), "issue #211 must keep its regression scenario in the table");

    for scenario in found {
        assert!(!scenario.title.trim().is_empty(), "issue #211 scenario needs a title");
        match &scenario.kind {
            Kind::Live(_) | Kind::Cli(_) => assert_eq!(
                scenario.frontend(),
                Frontend::Repl,
                "issue #211: live/cli checks belong to the REPL front-end"
            ),
            Kind::Unit { pkg, filter, .. } => {
                let expected = if pkg == "edit-tui" || filter.contains("tui::") {
                    Frontend::Tui
                } else {
                    Frontend::Both
                };
                assert_eq!(
                    scenario.frontend(),
                    expected,
                    "issue #211: unit `{pkg}/{filter}` is misclassified"
                );
            }
            Kind::Source { file, needle, .. } => {
                assert!(
                    !file.is_empty() && !needle.is_empty(),
                    "issue #211: source check needs a file and a needle"
                );
                assert_eq!(scenario.frontend(), Frontend::Both);
            }
        }
    }
}
