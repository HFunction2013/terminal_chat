//! Issue #218 — https://github.com/HFunction2013/terminal_chat/issues/218
//!
//! Release workflow can rebuild or supplement an existing release tag without moving it.

#[test]
fn release_workflow_can_backfill_existing_tag() {
    let workflow = include_str!("../../../../../.github/workflows/release.yml");
    assert!(workflow.contains("workflow_dispatch:"));
    assert!(workflow.contains("tag:"));
    assert!(workflow.contains("ref: ${{ inputs.tag || github.ref }}"));
    assert!(workflow.contains("tag_name: ${{ inputs.tag || github.ref_name }}"));
    assert!(
        workflow.contains("body_path: docs/release-notes/${{ inputs.tag || github.ref_name }}.md")
    );
    assert!(workflow.contains("overwrite_files: true"));
    assert!(workflow.contains("Create or update pre-release"));

    let docs = include_str!("../../../../../docs/client/contributor/workflow.md");
    assert!(docs.contains("workflow_dispatch"));
    assert!(docs.contains("supplement"));
}
