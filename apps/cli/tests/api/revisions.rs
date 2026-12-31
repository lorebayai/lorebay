use serde_json::{Value, from_slice, json};
use uuid::Uuid;

use crate::helpers::{FakeServer, api, assert_success, assert_usage, body};

async fn mount_revised_request(fake: &FakeServer, space: &str) -> (String, String, String) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let req_id = Uuid::now_v7().to_string();
    let prop_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces/{space}/requests/{req_id}/revisions"),
        200,
        json!({"outcome": "done", "key": "R-1", "was_outdated": false, "proposals": [{"id": prop_id, "revision": 2}]}),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/requests/R-1"),
        200,
        json!({
            "id": req_id, "key": "R-1", "kind": "knowledge", "state": "pending",
            "proposals": [{"id": prop_id, "kind": "create", "revision": 2, "outdated": false, "hash": "hash-2"}],
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/requests/{req_id}/revisions"),
        200,
        json!({
            "items": [
                {"revision": 2, "current": true, "summary": "S2", "content": "Reconciled"},
                {"revision": 1, "current": false, "summary": "Summary", "content": "Original"},
            ],
            "next_cursor": null,
        }),
    )
    .await;
    (ns_path, req_id, prop_id)
}

#[tokio::test]
async fn request_revise_keeps_key_and_cli_requires_seen_revision_and_version() {
    let fake = FakeServer::start().await;
    let space = "team";
    let (ns_path, req_id, prop_id) = mount_revised_request(&fake, space).await;
    let output = fake
        .run(&[
            "request",
            "revise",
            &req_id,
            "--proposal-id",
            &prop_id,
            "--space",
            space,
            "--content",
            "Reconciled",
            "--json",
        ])
        .await;
    assert_success(&output);
    assert_eq!(body(&output)["proposals"][0]["revision"], 2);
    assert_eq!(body(&output)["key"], "R-1");
    assert_eq!(body(&output)["was_outdated"], false);

    let shown = fake
        .run(&["request", "show", "R-1", "--space", space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8(shown.stdout).unwrap();
    assert!(
        text.contains("Revision: 2\n")
            && text.contains("Outdated: false\n")
            && !text.contains("Was outdated:")
    );

    assert_revision_blocks(&fake, space, (&req_id, &prop_id)).await;
    require_seen_versions(&fake, space).await;
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces/{space}/knowledge/proposals/{prop_id}/approve"),
        409,
        json!({"code": "knowledge.proposal_changed", "status": 409, "exit_code": 1, "detail": "Proposal changed."}),
    )
    .await;
    let stale = fake
        .run(&[
            "knowledge",
            "approve",
            &prop_id,
            "--space",
            space,
            "--hash",
            "hash-1",
            "--json",
        ])
        .await;
    assert_eq!(stale.status.code(), Some(1));
    assert_eq!(
        from_slice::<Value>(&stale.stderr).unwrap()["code"],
        "knowledge.proposal_changed"
    );
}

async fn assert_revision_blocks(fake: &FakeServer, space: &str, (req_id, prop_id): (&str, &str)) {
    let output = fake
        .run(&[
            "request",
            "revisions",
            req_id,
            "--proposal-id",
            prop_id,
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

async fn require_seen_versions(fake: &FakeServer, space: &str) {
    for args in [
        vec!["knowledge", "approve", "R-1", "--space", space],
        vec![
            "knowledge",
            "decline",
            "R-1",
            "--space",
            space,
            "--text",
            "Read first",
        ],
        vec![
            "knowledge",
            "edit",
            "K-1",
            "--space",
            space,
            "--content",
            "Changed",
        ],
        vec!["knowledge", "remove", "K-1", "--space", space, "--yes"],
        vec!["knowledge", "restore", "K-1", "--space", space],
        vec![
            "request",
            "change",
            "K-1",
            "--space",
            space,
            "--content",
            "Changed",
        ],
        vec!["request", "delete", "K-1", "--space", space],
    ] {
        let mut args = args;
        args.push("--json");
        let output = fake.run(&args).await;
        assert_usage(&output);
        let flag = if args[0] == "knowledge" && matches!(args[1], "approve" | "decline") {
            "--hash"
        } else {
            "--version"
        };
        assert!(String::from_utf8(output.stderr).unwrap().contains(flag));
    }
}
