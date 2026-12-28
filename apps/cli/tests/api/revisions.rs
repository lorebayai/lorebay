use serde_json::{Value, from_slice};

use crate::helpers::{
    Server, assert_revised_approval, assert_success, body, create_person_request,
    knowledge_context, parent_submission, request_key, require_seen_versions,
};

#[tokio::test]
async fn request_revise_keeps_key_and_cli_requires_seen_revision_and_version() {
    let key = request_key(1);
    let (server, space) = knowledge_context().await;
    let first = create_person_request(&server, &space, "Guide", "Summary", "Original").await;
    assert_eq!(first["proposals"][0]["revision"], 1);
    let output = server
        .run(&[
            "request",
            "revise",
            first["id"].as_str().unwrap(),
            "--proposal-id",
            first["proposals"][0]["id"].as_str().unwrap(),
            "--space",
            &space,
            "--content",
            "Reconciled",
            "--json",
        ])
        .await;
    assert_success(&output);
    assert_eq!(
        parent_submission(body(&output))["proposals"][0]["revision"],
        2
    );
    assert_eq!(parent_submission(body(&output))["key"], first["key"]);
    assert_eq!(parent_submission(body(&output))["was_outdated"], false);
    let shown = server
        .run(&["request", "show", &key, "--space", &space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8(shown.stdout).unwrap();
    assert!(text.contains("Revision: 2\n"));
    assert!(text.contains("Outdated: false\n"));
    assert!(!text.contains("Was outdated:"));
    assert_revision_blocks(&server, &space, &first).await;
    require_seen_versions(&server, &space).await;
    let stale = server
        .run(&[
            "knowledge",
            "approve",
            first["proposals"][0]["id"].as_str().unwrap(),
            "--space",
            &space,
            "--hash",
            first["proposals"][0]["hash"].as_str().unwrap(),
            "--json",
        ])
        .await;
    assert_eq!(stale.status.code(), Some(1));
    assert_eq!(
        from_slice::<Value>(&stale.stderr).unwrap()["code"],
        "knowledge.proposal_changed"
    );
    assert_revised_approval(&server, &space, &key).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions fail fast on a missing field"
)]
async fn assert_revision_blocks(server: &Server, space: &str, first: &Value) {
    let output = server
        .run(&[
            "request",
            "revisions",
            first["id"].as_str().unwrap(),
            "--proposal-id",
            first["proposals"][0]["id"].as_str().unwrap(),
            "--space",
            space,
        ])
        .await;
    assert_success(&output);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.starts_with("Revision: 2 (current)\n"), "{text}");
    assert!(text.contains("\n\nRevision: 1\n"), "{text}");
    for absent in ["Agent:", "Proposed rule:", "Rationale:"] {
        assert!(!text.contains(absent), "{text}");
    }
    let hints = String::from_utf8(output.stderr).unwrap();
    assert!(!hints.contains("Next page"), "{hints}");
}
