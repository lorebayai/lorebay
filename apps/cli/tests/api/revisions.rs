use serde_json::{Value, from_slice};

use crate::helpers::{
    SECOND_USERNAME, Server, assert_outdated_approval, assert_revised_approval, assert_success,
    body, contributor, create_entry, create_person_request, knowledge_context, knowledge_json,
    knowledge_key, parent_submission, person_request_json, prepare_outdated_proposal, request_key,
    request_proposal_id, require_seen_versions, show_entry, show_person_request,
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
async fn request_list_shows_outdated_pending_and_empty_decided_marks() {
    let (server, space) = knowledge_context().await;
    prepare_outdated_proposal(&server, &space).await;
    create_person_request(&server, &space, "Available", "Current", "Content").await;
    create_person_request(&server, &space, "Decided", "Withdrawn", "Content").await;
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
            "Key\tStatus\tWaits on\tAsk\tProposals\nR-3\tresolved\t{}\tcreate Decided\t{} K-3 Decided revision 1 rejected create outdated  Withdrawn\nR-2\tpending\t{}\tcreate Available\t{} K-2 Available revision 1 pending create outdated false Current\nR-1\tpending\t{}\tchange Guide\t{} K-1 Guide revision 1 pending change outdated true \n",
            server.username,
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

#[tokio::test]
async fn request_approve_guides_reconciliation_and_revise_reports_prior_state() {
    let (server, space) = knowledge_context().await;
    create_entry(&server, &space, "Guide", "Original", "Old").await;
    person_request_json(
        &server,
        &[
            "change",
            &knowledge_key(1),
            "--version",
            "1",
            "--space",
            &space,
            "--content",
            "Proposal",
        ],
    )
    .await;
    knowledge_json(
        &server,
        &[
            "edit",
            &knowledge_key(1),
            "--space",
            &space,
            "--content",
            "Person's edit",
        ],
    )
    .await;
    let guidance = "Read the parent request and current entry. The original submitter can revise the proposal with --proposal-id and reconciled changes. Review the revision before approving it.";
    assert_outdated_approval(&server, &space, None, guidance).await;
    contributor(&server, &space).await;
    assert_outdated_approval(&server, &space, Some(SECOND_USERNAME), guidance).await;
    assert_revision_output(&server, &space, "true").await;
    assert_revision_output(&server, &space, "false").await;
    let revised =
        person_request_json(&server, &["revise", &request_key(1), "--space", &space]).await;
    assert_eq!(revised["was_outdated"], false);
    let shown = show_person_request(&server, &space, &request_key(1)).await;
    assert!(shown.get("was_outdated").is_none());
    assert_eq!(shown["proposals"][0]["outdated"], false);
    person_request_json(&server, &["approve", &request_key(1), "--space", &space]).await;
    assert_eq!(
        show_entry(&server, &space, &knowledge_key(1)).await["content"],
        "Person's edit with proposal"
    );
}

async fn assert_revision_output(server: &Server, space: &str, expected: &str) {
    let proposal = request_proposal_id(server, space, &request_key(1)).await;
    let output = server
        .run(&[
            "request",
            "revise",
            &request_key(1),
            "--proposal-id",
            &proposal,
            "--space",
            space,
            "--content",
            "Person's edit with proposal",
        ])
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains(&format!("Was outdated: {expected}\n")));
    assert!(text.contains("Outdated: false\n"));
}
