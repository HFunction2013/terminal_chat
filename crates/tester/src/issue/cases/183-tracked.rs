//! Issue #183 — https://github.com/HFunction2013/terminal_chat/issues/183
//!
//! Per-issue tracking test (#150). It pins the executable check for this issue:
//! the scenario must stay in the table (deleting it would silently drop the
//! regression) and its front-end classification must stay coherent, so a REPL
//! check is never mistaken for TUI coverage or the other way round.

#[test]
fn issue_183_is_tracked() {
    use crate::issue::scenarios::{self, Frontend, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 183).collect();
    assert!(!found.is_empty(), "issue #183 must keep its regression scenario in the table");

    for scenario in found {
        assert!(!scenario.title.trim().is_empty(), "issue #183 scenario needs a title");
        match &scenario.kind {
            // A process-level check always drives the REPL.
            Kind::Live(_) | Kind::Cli(_) => assert_eq!(
                scenario.frontend(),
                Frontend::Repl,
                "issue #183: live/cli checks belong to the REPL front-end"
            ),
            // A unit check is front-end agnostic unless it names TUI code.
            Kind::Unit { pkg, filter, .. } => {
                let expected = if pkg == "edit-tui" || filter.contains("tui::") {
                    Frontend::Tui
                } else {
                    Frontend::Both
                };
                assert_eq!(
                    scenario.frontend(),
                    expected,
                    "issue #183: unit `{pkg}/{filter}` is misclassified"
                );
            }
            // Source contracts hold for every build.
            Kind::Source { file, needle, .. } => {
                assert!(
                    !file.is_empty() && !needle.is_empty(),
                    "issue #183: source check needs a file and a needle"
                );
                assert_eq!(scenario.frontend(), Frontend::Both);
            }
        }
    }
}
