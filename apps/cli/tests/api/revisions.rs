use serde_json::{Value, from_slice};

use crate::helpers::{
    Server, assert_revised_approval, assert_success, body, create_person_request,
    knowledge_context, parent_submission, person_request_json, prepare_outdated_proposal,
    request_key, require_seen_versions, show_person_request,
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

#[tokio::test]
async fn request_list_marks_only_outdated_proposals() {
    let (server, space) = knowledge_context().await;
    prepare_outdated_proposal(&server, &space).await;
    create_person_request(&server, &space, "Available", "Current", "Content").await;
    create_person_request(&server, &space, "Decided", "Withdrawn", "Content").await;
    person_request_json(&server, &["show", &request_key(3), "--space", &space]).await;
    person_request_json(
        &server,
        &[
            "decline",
            &request_key(3),
            "--space",
            &space,
            "--reason",
            "Withdrawn",
        ],
    )
    .await;
    let output = server.run(&["request", "list", "--space", &space]).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        text,
        format!(
            "Key\tStatus\tWaits on\tAsk\tProposals\nR-3\tresolved\tNobody\tcreate Decided\t{} K-3 Decided revision 1 rejected create Withdrawn\nR-2\tpending\t{}\tcreate Available\t{} K-2 Available revision 1 pending create Current\nR-1\tpending\t{}\tchange Guide\t{} K-1 Guide revision 1 pending change (needs redoing) \n",
            show_person_request(&server, &space, "R-3").await["proposals"][0]["id"]
                .as_str()
                .unwrap(),
            server.username,
            show_person_request(&server, &space, "R-2").await["proposals"][0]["id"]
                .as_str()
                .unwrap(),
            server.username,
            show_person_request(&server, &space, "R-1").await["proposals"][0]["id"]
                .as_str()
                .unwrap()
        )
    );
    let listed = person_request_json(&server, &["list", "--space", &space]).await;
    assert_eq!(listed[0]["waits_on"]["name"], server.username);
    assert_eq!(listed[1]["waits_on"]["name"], server.username);
    assert_eq!(listed[2]["waits_on"]["name"], server.username);
    assert!(listed[0]["proposals"][0].get("outdated").is_none());
    assert_eq!(listed[1]["proposals"][0]["outdated"], false);
    assert_eq!(listed[2]["proposals"][0]["outdated"], true);
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row.get("was_outdated").is_none())
    );
}
