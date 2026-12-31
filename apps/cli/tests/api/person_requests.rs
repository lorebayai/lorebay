use std::fs;
use std::process::Stdio;

use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{body_json, body_partial_json, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    FakeServer, WAIT, api, approve_on_step_up_page, assert_decision_receipt, assert_success, body,
    rule_request, step_up_line,
};

#[cfg(target_os = "linux")]
#[tokio::test]
async fn request_approve_requires_a_delivered_review() {
    let fake = FakeServer::start().await;
    let space = "team";
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let req_id = Uuid::now_v7().to_string();
    let prop_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/requests/R-1"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "kind": "proposal",
            "status": "pending",
            "approval_version": "av-1",
            "proposals": [{
                "id": prop_id,
                "hash": "hash-1",
                "action": "create",
                "revision": 1,
                "status": "pending",
                "decisions": [{"operation": "approve_knowledge"}],
            }],
        }),
    )
    .await;

    let full = || {
        fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .map(Stdio::from)
            .unwrap()
    };
    let failed_show = fake
        .cli(&["request", "show", "R-1", "--space", space])
        .stdout(full())
        .status()
        .await
        .unwrap();
    assert!(!failed_show.success());
    let failed_preview = fake
        .cli(&["request", "approve", "R-1", "--space", space, "--json"])
        .stderr(full())
        .status()
        .await
        .unwrap();
    assert!(!failed_preview.success());

    let refused = fake
        .run(&["request", "approve", "R-1", "--space", space, "--json"])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(problem["preview"]["status"], "pending");
}

#[tokio::test]
async fn request_approve_edits_require_an_explicit_review() {
    let fake = FakeServer::start().await;
    let space = "team";
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let req_id = Uuid::now_v7().to_string();
    let prop_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/requests/R-1"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "kind": "proposal",
            "status": "pending",
            "approval_version": "av-1",
            "proposals": [{
                "id": prop_id,
                "hash": "hash-1",
                "action": "create",
                "revision": 1,
                "status": "pending",
                "decisions": [{"operation": "approve_knowledge"}],
            }],
        }),
    )
    .await;

    assert_success(
        &fake
            .run(&["request", "show", "R-1", "--space", space])
            .await,
    );
    let refused = fake
        .run(&[
            "request",
            "approve",
            "R-1",
            "--space",
            space,
            "--summary",
            "Release guide",
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("requires --version or --hash"));
}

#[tokio::test]
async fn request_approve_hash_by_key_requires_a_review_of_that_request() {
    let fake = FakeServer::start().await;
    let space = "team";
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let req_id = Uuid::now_v7().to_string();
    let prop_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/requests/R-1"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "kind": "proposal",
            "status": "pending",
            "proposals": [{
                "id": prop_id,
                "hash": "hash-1",
                "action": "create",
                "revision": 1,
                "status": "pending",
                "decisions": [{"operation": "approve_knowledge"}],
            }],
        }),
    )
    .await;

    let refused = fake
        .run(&[
            "request", "approve", "R-1", "--space", space, "--hash", "hash-1", "--json",
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(problem["preview"]["id"], req_id);
    assert_eq!(problem["preview"]["status"], "pending");
}

#[tokio::test]
async fn request_approve_rejects_batch_edits_before_reading_the_file() {
    let fake = FakeServer::start().await;
    let space = "team";
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let req_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/requests/R-1"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "kind": "knowledge",
            "status": "pending",
            "proposals": [
                {"id": Uuid::now_v7(), "hash": "h1", "kind": "change", "status": "pending"},
                {"id": Uuid::now_v7(), "hash": "h2", "kind": "change", "status": "pending"},
            ],
        }),
    )
    .await;

    let refused = fake
        .run(&[
            "request",
            "approve",
            "R-1",
            "--space",
            space,
            "--hash",
            "h1",
            "--body-file",
            fake.home.home().join("absent.md").to_str().unwrap(),
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("a single Knowledge creation or change")
    );
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn request_approve_waits_for_the_step_up() {
    let (server, space, request) = rule_request(&["first.md", "second.md"]).await;
    let key = request["key"].as_str().unwrap();
    let proposal = &request["proposals"][1];
    let (opener, marker) = server.browser_opener();
    let child = server
        .cli(&[
            "knowledge",
            "approve",
            proposal["id"].as_str().unwrap(),
            "--space",
            &space,
            "--hash",
            proposal["hash"].as_str().unwrap(),
        ])
        .env("BROWSER", &opener)
        .spawn()
        .unwrap();
    assert_eq!(
        server.wait_for_browser_url(&marker).await,
        request["short_link"].as_str().unwrap()
    );
    approve_on_step_up_page(&server, &space, &request, proposal).await;
    let output = child.wait_with_output().await.unwrap();
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        step_up_line(&request)
    );
    let receipt = format!(
        "{key} approved · Knowledge {} revision 1 by {} on the step-up page · ",
        proposal["target"]["key"].as_str().unwrap(),
        server.username
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with(&receipt), "{stdout}");
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn request_approve_preserves_edit_removals_after_step_up() {
    let fake = FakeServer::start().await;
    let short_link = mount_step_up_edit_request(&fake, "team").await;
    assert_success(
        &fake
            .run(&["request", "show", "R-1", "--space", "team"])
            .await,
    );

    let (opener, marker) = fake.home.browser_opener();
    let child = fake
        .cli(&[
            "request",
            "approve",
            "R-1",
            "--space",
            "team",
            "--hash",
            "hash-1",
            "--summary",
            "Release\u{202e} rules",
            "--json",
        ])
        .env("BROWSER", &opener)
        .spawn()
        .unwrap();
    assert_eq!(fake.home.wait_for_browser_url(&marker).await, short_link);
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_success(&output);
    assert!(
        body(&output)["removed"][0]
            .as_str()
            .unwrap()
            .starts_with("Hidden text removed")
    );
}

async fn mount_step_up_edit_request(fake: &FakeServer, space: &str) -> String {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let (req_id, prop_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let short_link = format!("{}/r/stepup1", fake.url);
    fake.mount_json("GET", &format!("{ns_path}/spaces/{space}/requests/R-1"), 200, json!({
        "id": req_id, "key": "R-1", "kind": "proposal", "status": "pending", "short_link": short_link,
        "proposals": [{"id": prop_id, "hash": "hash-1", "action": "change", "revision": 1, "status": "pending", "decisions": [{"operation": "approve_knowledge"}]}],
    })).await;
    fake.mount_json("POST", &format!("{ns_path}/spaces/{space}/knowledge/proposals/{prop_id}/approve"), 202, json!({
        "outcome": "waiting", "request_id": req_id, "destination": short_link,
        "detail": format!("R-1 changes a Rule, so it steps up. Approve it on the step-up page: {short_link}"),
        "removed": ["Hidden text removed from the summary."],
    })).await;
    fake.mount_json("GET", &format!("{ns_path}/requests/{req_id}"), 200, json!({
        "id": req_id, "key": "R-1", "status": "resolved",
        "proposals": [{"id": prop_id, "status": "approved", "target": {"key": "K-1"}, "revision": 1}],
        "decided_by": fake.username, "decided_at": "2026-12-01T12:00:00Z",
    })).await;
    short_link
}

#[tokio::test]
async fn request_approve_gives_link_and_approves_nothing_when_request_is_approval() {
    let fake = FakeServer::start().await;
    let space = "team";
    let (req_id, address, short_link, resolved) = mount_approval_request_flow(&fake, space).await;
    let output = fake
        .run(&["request", "approve", "--json", "R-1", "--space", space])
        .await;
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(body(&output)["outcome"], "waiting");
    assert_eq!(body(&output)["destination"], address);
    assert_decision_receipt(
        &fake
            .run(&["request", "approve", "R-1", "--space", space])
            .await,
        &resolved,
        "approved",
        "",
    );

    let output = fake
        .run(&["request", "approve", "--json", &short_link])
        .await;
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(body(&output)["short_link"], short_link);

    mount_resolved_approval_reads(&fake, space, (&req_id, &resolved)).await;
    assert_success(&fake.run(&["request", "approve", &short_link]).await);
    let by_key = fake
        .run(&["request", "show", "R-1", "--space", space])
        .await;
    assert_success(&by_key);
    for link in [
        &address,
        &format!("{}/team/{space}/tasks/T-1?request=R-1", fake.url),
    ] {
        let shown = fake.run(&["request", "show", link]).await;
        assert_success(&shown);
        assert_eq!(shown.stdout, by_key.stdout);
    }
}

async fn mount_approval_request_flow(
    fake: &FakeServer,
    space: &str,
) -> (String, String, String, Value) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let (req_id, space_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let address = format!("{}/team/{space}/requests/R-1", fake.url);
    let short_link = format!("{}/r/appr1234", fake.url);
    let waiting = json!({"outcome": "waiting", "destination": address, "short_link": short_link});
    let resolved = json!({"id": req_id, "key": "R-1", "kind": "approval", "status": "resolved", "resolution": {"decision": "approve_request", "by": {"name": fake.username}, "channel": "on the web", "resolved_at": "2026-12-01T12:00:00Z"}});
    let team_ns = format!("/api{}", api("/namespaces/team"));
    for (ns, req_status, body_val, post_status, post_val) in [
        (
            &ns_path,
            200,
            json!({"id": req_id, "key": "R-1", "kind": "approval", "status": "pending", "short_link": short_link}),
            202,
            waiting.clone(),
        ),
        (&ns_path, 200, resolved.clone(), 200, resolved.clone()),
        (
            &team_ns,
            200,
            json!({"id": req_id, "key": "R-1", "kind": "approval", "status": "pending", "short_link": short_link}),
            202,
            waiting.clone(),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("{ns}/spaces/{space}/requests/R-1")))
            .respond_with(ResponseTemplate::new(req_status).set_body_json(body_val))
            .up_to_n_times(1)
            .mount(&fake.server)
            .await;
        Mock::given(method("POST"))
            .and(path(format!(
                "{ns}/spaces/{space}/requests/{req_id}/approve"
            )))
            .respond_with(ResponseTemplate::new(post_status).set_body_json(post_val))
            .up_to_n_times(1)
            .mount(&fake.server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path(format!(
            "{ns_path}/spaces/{space}/requests/{req_id}/approve"
        )))
        .respond_with(ResponseTemplate::new(202).set_body_json(waiting))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    fake.mount_json("GET", &format!("{ns_path}/links/appr1234"), 200, json!({"kind": "request", "id": req_id, "key": "R-1", "address": address, "space": {"id": space_id, "slug": space}, "namespace": {"id": fake.namespace_id, "slug": "team"}})).await;
    (req_id, address, short_link, resolved)
}

async fn mount_resolved_approval_reads(
    fake: &FakeServer,
    space: &str,
    (req_id, resolved): (&str, &Value),
) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let team_ns = format!("/api{}", api("/namespaces/team"));
    for ns in [&ns_path, &team_ns] {
        fake.mount_json(
            "GET",
            &format!("{ns}/spaces/{space}/requests/{req_id}"),
            200,
            resolved.clone(),
        )
        .await;
        fake.mount_json(
            "POST",
            &format!("{ns}/spaces/{space}/requests/{req_id}/approve"),
            200,
            resolved.clone(),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("{ns}/spaces/{space}/requests/R-1"),
            200,
            resolved.clone(),
        )
        .await;
    }
}

async fn mount_duplicate_short_link(fake: &FakeServer) -> (String, String) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let (space_id, entry_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let short_link = format!("{}/k/abcd1234", fake.url);
    fake.mount_namespace_reads().await;
    for ns_ref in ["team", fake.namespace_id.as_str()] {
        fake.mount_json(
            "GET",
            &format!("/api{}/spaces/team", api(&format!("/namespaces/{ns_ref}"))),
            200,
            json!({
                "id": space_id, "slug": "team", "name": "Team",
                "role": "admin", "namespace": {"id": fake.namespace_id},
            }),
        )
        .await;
    }
    fake.mount_json(
        "GET",
        &format!("{ns_path}/links/abcd1234"),
        200,
        json!({
            "kind": "knowledge", "id": entry_id, "key": "K-1",
            "address": format!("{}/team/team/knowledge/K-1", fake.url),
            "space": {"id": space_id, "slug": "team"},
            "namespace": {"id": fake.namespace_id, "slug": "team"},
        }),
    )
    .await;
    (ns_path, short_link)
}

#[tokio::test]
async fn decline_accepts_duplicate_short_link() {
    let fake = FakeServer::start().await;
    let (ns_path, short_link) = mount_duplicate_short_link(&fake).await;

    for (target, expected_dup) in [
        (short_link.as_str(), "K-1"),
        ("docs.old/setup.md", "docs.old/setup.md"),
        ("guides/c#-style.md", "guides/c#-style.md"),
    ] {
        let prop_id = Uuid::now_v7().to_string();
        let hash = format!("hash-{prop_id}");
        Mock::given(method("POST"))
            .and(path(format!(
                "{ns_path}/spaces/team/knowledge/proposals/{prop_id}/decline"
            )))
            .and(body_partial_json(
                json!({"hash": hash, "reason": "duplicate", "duplicate_of": expected_dup}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "outcome": "done",
                "proposals": [{"decline_duplicate_of": {"key": "K-1"}}],
            })))
            .expect(1)
            .mount(&fake.server)
            .await;

        let declined = fake
            .run(&[
                "knowledge",
                "decline",
                &prop_id,
                "--space",
                "team",
                "--hash",
                &hash,
                "--reason",
                "duplicate",
                "--duplicate-of",
                target,
                "--json",
            ])
            .await;
        assert_success(&declined);
        assert_eq!(
            body(&declined)["proposals"][0]["decline_duplicate_of"]["key"],
            "K-1"
        );
    }
}

#[tokio::test]
async fn request_answer_replaces_the_observed_browser_hold() {
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let (req_id, hold_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/requests/R-1"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "kind": "question",
            "status": "pending",
            "hold": {"kind": "pick", "state": "held", "id": hold_id},
        }),
    )
    .await;
    Mock::given(method("POST"))
        .and(path(format!(
            "{ns_path}/spaces/team/requests/{req_id}/answer"
        )))
        .and(body_json(json!({"text": "Next release", "held": hold_id})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "key": "R-1",
            "status": "resolved",
            "resolution": {
                "decision": "answer_request",
                "outcome": "Next release",
                "by": {"name": fake.username},
                "channel": "CLI",
                "resolved_at": "2026-12-01T12:00:00Z",
            },
            "hold": {"id": hold_id, "state": "beaten"},
        })))
        .expect(1)
        .mount(&fake.server)
        .await;

    let output = fake
        .run(&[
            "request",
            "answer",
            "R-1",
            "Next release",
            "--space",
            "team",
            "--json",
        ])
        .await;
    assert_success(&output);
    assert_eq!(body(&output)["hold"]["id"], hold_id);
    assert_eq!(body(&output)["hold"]["state"], "beaten");
}
