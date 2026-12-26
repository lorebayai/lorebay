use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::accounts::device_sign_in::{codes, exchange};
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, assert_problem, authorize_for, create_password_session_ok,
    create_space, inject_legacy_personal_context_text, knowledge_key, list_page, login,
    namespace_path, namespace_space_path, request,
};
use crate::personal_context::{assert_private, pc_path};
use crate::requests::person_requests::helpers::proposal_path;
use crate::tasks::helpers::space_member;

fn propose_path() -> String {
    format!("{}/propose", pc_path())
}

async fn send_pc(server: &Server, tokens: &Value, method: Method, body: Value) -> Response {
    let req = server
        .internal(method, &pc_path(), "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    assert_private(req.send().await.unwrap())
}

async fn propose_internal(
    server: &Server,
    tokens: &Value,
    headers: &[(&str, &str)],
    body: Value,
) -> Response {
    let mut req = server
        .internal(Method::POST, &propose_path(), "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    assert_private(req.send().await.unwrap())
}

async fn send_public(
    server: &Server,
    tokens: &Value,
    path: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> Response {
    let mut req = server
        .client
        .post(format!("{}{path}", server.api_base()))
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    assert_private(req.send().await.unwrap())
}

async fn save_pc(server: &Server, tokens: &Value, text: &str) -> String {
    let init: Value = send_pc(server, tokens, Method::GET, Value::Null)
        .await
        .json()
        .await
        .unwrap();
    let saved: Value = send_pc(
        server,
        tokens,
        Method::POST,
        json!({"revision": init["revision"], "text": text}),
    )
    .await
    .json()
    .await
    .unwrap();
    saved["revision"].as_str().unwrap().to_owned()
}

async fn cli_token(server: &Server) -> Value {
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let pending = codes(server).await;
    let code = pending["user_code"].as_str().unwrap();
    let ok = server
        .internal(
            Method::POST,
            &format!("/v1/me/device-requests/{code}"),
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({"decision": "confirm", "namespace": "team"}))
        .send()
        .await
        .unwrap();
    assert!(ok.status().is_success());
    exchange(server, "lorebay-cli", &pending)
        .await
        .json()
        .await
        .unwrap()
}

async fn approve_first(server: &Server, approver: &Value, submitted: &Value) -> Value {
    let p = &submitted["requests"][0]["proposals"][0];
    let resp = request(
        server,
        approver,
        Method::POST,
        &format!(
            "{}/approve",
            proposal_path(server, p["id"].as_str().unwrap()).await
        ),
        json!({"hash": p["hash"]}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    resp.json().await.unwrap()
}

#[tokio::test]
async fn propose_personal_context_preview_on_public_and_internal() {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let cli = cli_token(&server).await;
    let rev = save_pc(&server, &owner, "Line 1\nLine 2").await;
    let body = json!({
        "revision": rev, "first_line": 1, "last_line": 2,
        "path": "guides/team-notes", "summary": "Share <!-- h -->notes", "confirm": false
    });
    for resp in [
        propose_internal(&server, &owner, &[], body.clone()).await,
        send_public(&server, &cli, &propose_path(), &[], body).await,
    ] {
        let p = assert_problem(resp, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
        assert!(p.get("removed").is_none());
        assert_eq!(p["preview"][0]["body"], "Line 1\nLine 2");
        assert_eq!(p["preview"][0]["name"], "Team notes");
        assert_eq!(p["preview"][0]["summary"], "Share notes");
        assert_eq!(p["preview"][0]["removed"][0]["field"], "summary");
        assert_eq!(
            p["preview"][0]["audience"],
            "Your party and people who can decide the change can review it when you send it. Everyone in Team can read it after approval."
        );
    }
}

#[tokio::test]
async fn propose_personal_context_confirm_and_approve_contributor_and_owner() {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let bob_rev = save_pc(&server, &bob, "  Bob verbatim  ").await;
    let owner_rev = save_pc(&server, &owner, "Owner verbatim").await;
    let b_resp = propose_internal(&server, &bob, &[], json!({
        "revision": bob_rev, "first_line": 1, "last_line": 1, "path": "notes/bob", "summary": "Bob", "confirm": true
    })).await;
    let o_resp = propose_internal(&server, &owner, &[], json!({
        "revision": owner_rev, "first_line": 1, "last_line": 1, "path": "notes/owner", "summary": "Owner <!-- h -->", "confirm": true
    })).await;
    assert_eq!(b_resp.status(), StatusCode::CREATED);
    assert_eq!(o_resp.status(), StatusCode::CREATED);
    let b_sub: Value = b_resp.json().await.unwrap();
    let o_sub: Value = o_resp.json().await.unwrap();
    assert_eq!(b_sub["requests"][0]["status"], "pending");
    assert_eq!(o_sub["requests"][0]["status"], "pending");
    assert_eq!(
        o_sub["requests"][0]["removed"],
        json!(["1 hidden character removed from the summary."])
    );
    approve_first(&server, &owner, &b_sub).await;
    let o_app = approve_first(&server, &owner, &o_sub).await;
    assert_eq!(
        o_app["proposals"][0]["approval_mark"],
        "alice's own proposal"
    );
    let k1 = list_page(
        &server,
        &owner,
        &format!(
            "{}/knowledge/{}",
            namespace_space_path("team"),
            knowledge_key(1)
        ),
        &[],
    )
    .await;
    assert_eq!(k1["content"], "  Bob verbatim  ");
}

#[tokio::test]
async fn propose_personal_context_refuses_secrets_and_hidden_text() {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let rev = save_pc(&server, &owner, "Line 1\nPlaceholder 2\nPlaceholder 3").await;
    let people = list_page(&server, &owner, &namespace_path("/people"), &[]).await;
    let alice_id = people["items"][0]["id"].as_str().unwrap();
    let legacy = format!(
        "Line 1\nsk-{}\nhid\u{200b}\u{200c}e",
        "abcdefghijklmnop1234"
    );
    inject_legacy_personal_context_text(&server, alice_id, &legacy).await;
    let resp = propose_internal(&server, &owner, &[], json!({
        "revision": rev, "first_line": 2, "last_line": 3, "path": "notes/sec", "summary": "Sec", "confirm": true
    })).await;
    let p = assert_problem(resp, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
    assert!(p.get("preview").is_none());
    assert_eq!(p["removed"][0]["field"], "body");
    assert_eq!(p["removed"][0]["line"], 2);
    assert_eq!(p["removed"][1]["line"], 3);
    assert_eq!(
        p["detail"],
        "These lines need editing before you can share them. 1 secret detected on line 2. Rotate it. 2 hidden characters detected on line 3."
    );
    let after: Value = send_pc(&server, &owner, Method::GET, Value::Null)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(after["text"], legacy);
}

#[tokio::test]
async fn propose_personal_context_refuses_range_blank_and_path() {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let k_path = format!("{}/knowledge", namespace_space_path("team"));
    assert_eq!(
        request(
            &server,
            &owner,
            Method::POST,
            &k_path,
            json!({"path":"docs/live","summary":"S","content":"B"})
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        request(
            &server,
            &owner,
            Method::POST,
            &k_path,
            json!({"path":"docs/dead","summary":"S","content":"B"})
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        request(
            &server,
            &owner,
            Method::DELETE,
            &format!("{k_path}/{}?version=1", knowledge_key(2)),
            Value::Null
        )
        .await
        .status(),
        StatusCode::OK
    );
    let rev = save_pc(&server, &owner, "First\n   \nLast\n").await;
    let err1 = propose_internal(&server, &owner, &[], json!({"revision": rev, "first_line": 1, "last_line": 4, "path": "docs/new", "summary": "S"})).await;
    assert_eq!(
        assert_problem(err1, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await["detail"],
        "Choose consecutive lines from 1 to 3."
    );
    let err2 = propose_internal(&server, &owner, &[], json!({"revision": rev, "first_line": 2, "last_line": 2, "path": "docs/new", "summary": "S"})).await;
    assert_eq!(
        assert_problem(err2, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await["detail"],
        "Choose at least one line with text."
    );
    for taken in ["docs/live", "docs/dead"] {
        let err = propose_internal(&server, &owner, &[], json!({"revision": rev, "first_line": 1, "last_line": 1, "path": taken, "summary": "S"})).await;
        assert_problem(err, StatusCode::CONFLICT, "knowledge.path_taken").await;
    }
}

async fn assert_validation_table(server: &Server, owner: &Value, rev: &str) {
    for (payload, expected) in [
        (
            json!({"revision": rev, "first_line": 1, "last_line": 1, "summary": "S"}),
            "Choose a valid folder and page name outside existing pages.",
        ),
        (
            json!({"revision": rev, "first_line": 1, "last_line": 1, "path": "docs/a"}),
            "Give a one-line summary of 1 to 120 characters.",
        ),
        (
            json!({"revision": rev, "first_line": 1, "last_line": 1, "path": "docs/a", "summary": "S", "space": "team"}),
            "Choose a space. Personal context always belongs to you.",
        ),
        (
            json!({"revision": rev, "first_line": 1, "last_line": 1, "path": "docs/a", "summary": "S", "content": "x"}),
            "This field is not accepted.",
        ),
        (
            json!({"revision": rev, "first_line": 1, "last_line": 1, "path": "docs/a", "summary": "S", "extra_future": 99}),
            "Review who will see these lines before sending.",
        ),
    ] {
        let p = assert_problem(
            propose_internal(server, owner, &[], payload).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(p["detail"], expected);
    }
}

#[tokio::test]
async fn propose_personal_context_orders_access_before_field_errors() {
    let server = Server::restart_with_users(
        tempfile::TempDir::new().unwrap(),
        &[
            ("alice", TEST_PASSWORD),
            ("bob", TEST_PASSWORD),
            ("carol", TEST_PASSWORD),
        ],
    )
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "viewer").await;
    let bob = login(&server, "bob").await;
    let carol = login(&server, "carol").await;
    let agent = authorize_for(&server, &owner, "Writer").await;
    let rev = save_pc(&server, &owner, "Line 1").await;
    for (caller, status, code) in [
        (&carol, StatusCode::NOT_FOUND, "not_found.generic"),
        (&agent, StatusCode::FORBIDDEN, "caller.person_only"),
        (&bob, StatusCode::FORBIDDEN, "access.role_not_allowed"),
    ] {
        let resp = send_public(
            &server,
            caller,
            &propose_path(),
            &[],
            json!({"first_line": "2"}),
        )
        .await;
        assert_problem(resp, status, code).await;
    }
    let bad_type = propose_internal(&server, &owner, &[], json!({"first_line": "2"})).await;
    assert_eq!(
        assert_problem(bad_type, StatusCode::BAD_REQUEST, "validation.malformed").await["detail"],
        "Lorebay couldn't read this call."
    );
    assert_validation_table(&server, &owner, &rev).await;
}

#[tokio::test]
async fn propose_personal_context_replays_by_argument_digest() {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let rev = save_pc(&server, &owner, "Shared line").await;
    let key = Uuid::now_v7().to_string();
    let preview = propose_internal(&server, &owner, &[("Idempotency-Key", &key)], json!({
        "revision": rev, "first_line": 1, "last_line": 1, "path": "notes/idem", "summary": "Idem", "confirm": false
    })).await;
    assert_eq!(preview.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let first = propose_internal(&server, &owner, &[("Idempotency-Key", &key)], json!({
        "revision": rev, "first_line": 1, "last_line": 1, "path": "notes/idem", "summary": "Idem", "confirm": true, "extra": 1
    })).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let first_body: Value = first.json().await.unwrap();
    save_pc(&server, &owner, "Modified after share").await;
    let replay = propose_internal(&server, &owner, &[("Idempotency-Key", &key)], json!({
        "revision": rev, "first_line": 1, "last_line": 1, "path": "notes/idem", "summary": "Idem", "confirm": true, "extra": 2
    })).await;
    assert_eq!(replay.status(), StatusCode::CREATED);
    assert_eq!(replay.json::<Value>().await.unwrap(), first_body);
    let reused = propose_internal(&server, &owner, &[("Idempotency-Key", &key)], json!({
        "revision": rev, "first_line": 1, "last_line": 1, "path": "notes/idem", "summary": "Changed", "confirm": true
    })).await;
    assert_problem(
        reused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
}

#[tokio::test]
async fn propose_personal_context_replay_rechecks_caller_access() {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob, "Bob writer").await;
    let rev = save_pc(&server, &bob, "Bob shared").await;
    let key = Uuid::now_v7().to_string();
    let payload = json!({
        "revision": rev, "first_line": 1, "last_line": 1, "path": "notes/bob-idem", "summary": "Bob", "confirm": true
    });
    let ok = propose_internal(&server, &bob, &[("Idempotency-Key", &key)], payload.clone()).await;
    assert_eq!(ok.status(), StatusCode::CREATED);
    let agent_replay = send_public(
        &server,
        &bob_agent,
        &propose_path(),
        &[("Idempotency-Key", &key)],
        payload.clone(),
    )
    .await;
    assert_problem(agent_replay, StatusCode::FORBIDDEN, "caller.person_only").await;
    space_member(&server, &owner, Method::PATCH, "viewer").await;
    let viewer_replay =
        propose_internal(&server, &bob, &[("Idempotency-Key", &key)], payload).await;
    assert_problem(
        viewer_replay,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
}

#[tokio::test]
async fn propose_personal_context_replay_preserves_summary_removed_warnings() {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let rev = save_pc(&server, &owner, "Line 1").await;
    let key = Uuid::now_v7().to_string();
    let body = json!({
        "revision": rev,
        "first_line": 1,
        "last_line": 1,
        "path": "notes/warn-idem",
        "summary": format!("Owner <!-- h --> sk-{}", "abcdefghijklmnop1234"),
        "confirm": true
    });
    let first = propose_internal(&server, &owner, &[("Idempotency-Key", &key)], body.clone()).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let first_body: Value = first.json().await.unwrap();
    assert_eq!(
        first_body["requests"][0]["removed"],
        json!([
            "1 hidden character removed from the summary.",
            "1 secret removed from the summary. Rotate it."
        ])
    );
    let replay = propose_internal(&server, &owner, &[("Idempotency-Key", &key)], body).await;
    assert_eq!(replay.status(), StatusCode::CREATED);
    let replay_body: Value = replay.json().await.unwrap();
    assert_eq!(
        replay_body["requests"][0]["removed"],
        first_body["requests"][0]["removed"]
    );
}

#[tokio::test]
async fn propose_personal_context_replay_rejects_forbidden_selectors() {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let rev = save_pc(&server, &owner, "Shared line").await;
    let key = Uuid::now_v7().to_string();
    let payload = |extra: Option<(&str, &str)>| {
        let mut obj = json!({
            "revision": rev, "first_line": 1, "last_line": 1,
            "path": "notes/sel-idem", "summary": "Idem", "confirm": true
        });
        if let Some((k, v)) = extra {
            obj[k] = json!(v);
        }
        obj
    };
    let first =
        propose_internal(&server, &owner, &[("Idempotency-Key", &key)], payload(None)).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let first_body: Value = first.json().await.unwrap();
    for (extra_key, extra_val) in [("person_id", "p1"), ("space", "team"), ("body", "x")] {
        let bad = propose_internal(
            &server,
            &owner,
            &[("Idempotency-Key", &key)],
            payload(Some((extra_key, extra_val))),
        )
        .await;
        assert_problem(bad, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
    }
    let ok = propose_internal(
        &server,
        &owner,
        &[("Idempotency-Key", &key)],
        payload(Some(("benign_extra", "1"))),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::CREATED);
    assert_eq!(ok.json::<Value>().await.unwrap(), first_body);
}
