use lorebay_core::PERSONAL_CONTEXT_DISCLOSURE;
use reqwest::header::{CACHE_CONTROL, HeaderMap};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::comments::server_with_comments;
use crate::helpers::{
    ACCEPT_TYPES, NEWEST_VERSION, REDIRECT_URI, Server, VERSION_HEADER, assert_problem,
    authorize_for, authorize_for_client_with, create_space, login, namespace_space_path, request,
    request_body,
};
use crate::space_members::helpers::add as add_member;
use crate::tasks::helpers as tasks;

async fn call_pc(server: &Server, tokens: &Value, name: &str, args: Value) -> (HeaderMap, Value) {
    let mut body = request_body("tools/call", NEWEST_VERSION);
    body["params"]["name"] = json!(name);
    body["params"]["arguments"] = args;
    let resp = server
        .client
        .post(format!(
            "http://{}{}",
            server.address,
            server.mcp_path().await
        ))
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, NEWEST_VERSION)
        .header("mcp-method", "tools/call")
        .header("mcp-name", name)
        .json(&body)
        .send()
        .await
        .unwrap();
    let headers = resp.headers().clone();
    let payload: Value = resp.json().await.unwrap();
    assert!(payload.get("error").is_none(), "{payload}");
    (headers, payload["result"].clone())
}

async fn pc_ok(server: &Server, tokens: &Value, name: &str, args: Value) -> (String, Value) {
    let (headers, result) = call_pc(server, tokens, name, args).await;
    assert_eq!(headers[CACHE_CONTROL], "private, no-store");
    assert_eq!(result["isError"], false, "{result}");
    let text = result["content"][0]["text"].as_str().unwrap().to_owned();
    (text, result["structuredContent"].clone())
}

async fn pc_err(server: &Server, tokens: &Value, name: &str, args: Value) -> Value {
    let (headers, result) = call_pc(server, tokens, name, args).await;
    assert_eq!(headers[CACHE_CONTROL], "private, no-store");
    assert_eq!(result["isError"], true, "{result}");
    assert!(result["structuredContent"].get("exit_code").is_none());
    result["structuredContent"].clone()
}

#[tokio::test]
async fn get_personal_context_returns_empty_and_saved_with_custom_escaping() {
    let (server, _person, agent) = tasks::setup().await;
    let sid = server.space_id();
    let (text, empty) = pc_ok(
        &server,
        &agent,
        "get_personal_context",
        json!({"space_id": sid}),
    )
    .await;
    assert!(empty["text"].is_null() && empty.get("proposals").is_none());
    let rev = empty["revision"].as_str().unwrap();
    assert_eq!(
        text,
        format!(
            "Space: Team\nRevision: {rev}\nNo Personal context in this space.\n{PERSONAL_CONTEXT_DISCLOSURE}"
        )
    );
    let raw = "Use <tag> & > `cmd` \"q\" \\s\u{2028}a\u{2029}b";
    let key = Uuid::now_v7().to_string();
    let (_, saved) = pc_ok(
        &server,
        &agent,
        "set_personal_context",
        json!({"space_id": sid, "revision": rev, "text": raw, "idempotency_key": key}),
    )
    .await;
    let (saved_text, read) = pc_ok(
        &server,
        &agent,
        "get_personal_context",
        json!({"space_id": sid}),
    )
    .await;
    assert_eq!(read["text"], raw);
    assert!(read.get("proposals").is_none());
    assert!(!saved_text.contains("<tag>") && !saved_text.contains("`cmd`"));
    let expected_lit =
        "\"Use \\u003ctag\\u003e & \\u003e \\u0060cmd\\u0060 \\\"q\\\" \\\\s\\u2028a\\u2029b\"";
    assert_eq!(
        saved_text,
        format!(
            "Space: Team\nRevision: {}\n{expected_lit}\n{PERSONAL_CONTEXT_DISCLOSURE}",
            saved["revision"].as_str().unwrap()
        )
    );
    server.stop().await;
}

#[tokio::test]
async fn set_personal_context_saves_noops_and_warns_on_removed_content() {
    let (server, _person, agent) = tasks::setup().await;
    let sid = server.space_id();
    let (_, empty) = pc_ok(
        &server,
        &agent,
        "get_personal_context",
        json!({"space_id": sid}),
    )
    .await;
    let rev0 = empty["revision"].as_str().unwrap();
    let (t1, s1) = pc_ok(&server, &agent, "set_personal_context", json!({
        "space_id": sid, "revision": rev0, "text": "Line 1\nLine 2", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    let rev1 = s1["revision"].as_str().unwrap();
    assert!(s1["changed"] == true && s1["removed"] == json!([]));
    assert_eq!(
        t1,
        format!("Saved\nTeam · revision {rev1}\n\nSay\nPersonal context saved in Team.")
    );
    let (t2, s2) = pc_ok(&server, &agent, "set_personal_context", json!({
        "space_id": sid, "revision": rev1, "text": "Line 1\r\nLine 2", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    assert!(s2["changed"] == false && s2["revision"] == rev1);
    assert_eq!(
        t2,
        format!("Saved\nTeam · revision {rev1}\n\nSay\nPersonal context unchanged in Team.")
    );
    let (t3, s3) = pc_ok(&server, &agent, "set_personal_context", json!({
        "space_id": sid, "revision": rev1, "text": "Keep\u{200B}\nAKIAIOSFODNN7EXAMPLE", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    assert!(!s3["removed"].as_array().unwrap().is_empty());
    assert!(
        t3.contains("1 hidden character removed on line 1.")
            && t3.contains("1 secret removed from Personal context on line 2. Rotate it.")
    );
    assert!(!t3.contains("AKIAIOSFODNN7EXAMPLE"));
    let rev2 = s3["revision"].as_str().unwrap();
    let err = pc_err(&server, &agent, "set_personal_context", json!({
        "space_id": sid, "revision": rev2, "text": "\u{200B}", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    assert_eq!(err["code"], "validation.failed");
    assert!(!err["removed"].as_array().unwrap().is_empty());
    server.stop().await;
}

#[tokio::test]
async fn set_personal_context_chat_agreement_requires_exact_proposal_text() {
    let (server, _person, agent) = tasks::setup().await;
    let sid = server.space_id();
    let (_, empty) = pc_ok(
        &server,
        &agent,
        "get_personal_context",
        json!({"space_id": sid}),
    )
    .await;
    let rev0 = empty["revision"].as_str().unwrap();
    let (_, prop) = pc_ok(&server, &agent, "propose_personal_context", json!({
        "space_id": sid, "revision": rev0, "text": "Prefer concise answers.", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    let pid = prop["proposal"]["id"].as_str().unwrap();
    let mismatch = pc_err(&server, &agent, "set_personal_context", json!({
        "space_id": sid, "revision": rev0, "proposal_id": pid, "text": "Changed.", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    assert_eq!(mismatch["code"], "validation.failed");
    assert_eq!(
        mismatch["detail"],
        "Save the exact suggestion you showed alice."
    );
    let (_, saved) = pc_ok(&server, &agent, "set_personal_context", json!({
        "space_id": sid, "revision": rev0, "proposal_id": pid, "text": "Prefer concise answers.", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    assert_eq!(saved["changed"], true);
    let stale = pc_err(&server, &agent, "set_personal_context", json!({
        "space_id": sid, "revision": rev0, "text": "Another.", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    assert_eq!(stale["code"], "knowledge.context_changed");
    server.stop().await;
}

#[tokio::test]
async fn propose_personal_context_renders_both_texts_and_refuses_second_pending() {
    let (server, person) = server_with_comments().await;
    let agent = authorize_for(&server, &person, "Research agent").await;
    let sid = server.space_id();
    let (_, empty) = pc_ok(
        &server,
        &agent,
        "get_personal_context",
        json!({"space_id": sid}),
    )
    .await;
    let rev0 = empty["revision"].as_str().unwrap();
    let (text, prop) = pc_ok(&server, &agent, "propose_personal_context", json!({
        "space_id": sid, "revision": rev0, "text": "Use <metric> `units`.", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    assert!(prop["outcome"] == "done" && prop["current_text"].is_null());
    assert_eq!(prop["proposal"]["text"], "Use <metric> `units`.");
    let id = prop["proposal"]["id"].as_str().unwrap();
    let path = format!(
        "{}/knowledge/proposals/{id}/comments",
        namespace_space_path("team")
    );
    assert_problem(
        request(&server, &person, Method::GET, &path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let expected = format!(
        "Saved\nTeam · revision {rev0}\n\nSay\nResearch agent suggests this Personal context in Team. Nothing has been saved.\n\nCurrent: \"\"\nProposed: \"Use \\u003cmetric\\u003e \\u0060units\\u0060.\"\n\n{PERSONAL_CONTEXT_DISCLOSURE}"
    );
    assert_eq!(text, expected);
    let second = pc_err(&server, &agent, "propose_personal_context", json!({
        "space_id": sid, "revision": rev0, "text": "Second.", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    assert_eq!(second["code"], "knowledge.context_proposal_pending");
    server.stop().await;
}

#[tokio::test]
async fn set_personal_context_secret_body_retry_and_key_reused() {
    let (server, person, agent) = tasks::setup().await;
    let sid = server.space_id();
    let other = create_space(&server, &person, "Other").await;
    let (_, empty) = pc_ok(
        &server,
        &agent,
        "get_personal_context",
        json!({"space_id": sid}),
    )
    .await;
    let rev0 = empty["revision"].as_str().unwrap();
    let (_, prop) = pc_ok(&server, &agent, "propose_personal_context", json!({
        "space_id": sid, "revision": rev0, "text": "Agreed text", "idempotency_key": Uuid::now_v7().to_string()
    })).await;
    let pid = prop["proposal"]["id"].as_str().unwrap();
    let key = Uuid::now_v7().to_string();
    pc_ok(&server, &agent, "set_personal_context", json!({
        "space_id": sid, "revision": rev0, "proposal_id": pid, "text": "Agreed text", "idempotency_key": key
    })).await;
    let (headers, retry) = call_pc(&server, &agent, "set_personal_context", json!({
        "space_id": sid, "revision": rev0, "proposal_id": pid, "text": "Different secret body", "idempotency_key": key, "session_id": "fresh-replay-sess"
    })).await;
    assert_eq!(headers[CACHE_CONTROL], "private, no-store");
    assert_eq!(
        retry["content"],
        json!([{"type": "text", "text": "Already recorded. Read Personal context again."}])
    );
    assert_eq!(
        retry["structuredContent"],
        json!({"outcome": "done", "replayed": true})
    );
    for args in [
        json!({"space_id": sid, "revision": rev0, "text": "Agreed text", "idempotency_key": key}),
        json!({"space_id": sid, "revision": rev0, "proposal_id": Uuid::now_v7().to_string(), "text": "Agreed text", "idempotency_key": key}),
        json!({"space_id": other["id"], "revision": rev0, "proposal_id": pid, "text": "Agreed text", "idempotency_key": key}),
    ] {
        assert_eq!(
            pc_err(&server, &agent, "set_personal_context", args).await["code"],
            "idempotency.key_reused"
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn propose_personal_context_secret_body_retry_and_key_reused() {
    let (server, person, agent) = tasks::setup().await;
    let sid = server.space_id();
    let other = create_space(&server, &person, "Other").await;
    let (_, empty) = pc_ok(
        &server,
        &agent,
        "get_personal_context",
        json!({"space_id": sid}),
    )
    .await;
    let rev0 = empty["revision"].as_str().unwrap();
    let key = Uuid::now_v7().to_string();
    pc_ok(
        &server,
        &agent,
        "propose_personal_context",
        json!({
            "space_id": sid, "revision": rev0, "text": "First proposal", "idempotency_key": key
        }),
    )
    .await;
    let (headers, retry) = call_pc(&server, &agent, "propose_personal_context", json!({
        "space_id": sid, "revision": rev0, "text": "Different secret proposal", "idempotency_key": key, "session_id": "fresh-propose-replay"
    })).await;
    assert_eq!(headers[CACHE_CONTROL], "private, no-store");
    assert_eq!(
        retry["content"],
        json!([{"type": "text", "text": "Already recorded. Read Personal context again."}])
    );
    assert_eq!(
        retry["structuredContent"],
        json!({"outcome": "done", "replayed": true})
    );
    let reused = pc_err(&server, &agent, "propose_personal_context", json!({
        "space_id": other["id"], "revision": rev0, "text": "First proposal", "idempotency_key": key
    })).await;
    assert_eq!(reused["code"], "idempotency.key_reused");
    server.stop().await;
}

#[tokio::test]
async fn personal_context_refuses_shared_channel_viewer_and_invalid_arguments() {
    let (server, person, agent) = tasks::setup().await;
    let sid = server.space_id();
    let shared_client = server.register_client("Shared bot").await;
    let shared =
        authorize_for_client_with(&server, &shared_client, &person, REDIRECT_URI, Some(true)).await;
    let shared_err = pc_err(
        &server,
        &shared.tokens,
        "get_personal_context",
        json!({"space_id": sid, "person_id": Uuid::now_v7().to_string()}),
    )
    .await;
    assert_eq!(shared_err["code"], "agent_sign_in.audience_not_allowed");
    add_member(&server, &person, "bob", "viewer").await;
    let bob = login(&server, "bob").await;
    let viewer = authorize_for(&server, &bob, "Viewer bot").await;
    pc_ok(
        &server,
        &viewer,
        "get_personal_context",
        json!({"space_id": sid}),
    )
    .await;
    for tool in ["set_personal_context", "propose_personal_context"] {
        let err = pc_err(
            &server,
            &viewer,
            tool,
            json!({
                "space_id": sid, "text": "x", "idempotency_key": Uuid::now_v7().to_string()
            }),
        )
        .await;
        assert_eq!(err["code"], "access.role_not_allowed");
    }
    let sel = pc_err(
        &server,
        &agent,
        "get_personal_context",
        json!({"space_id": sid, "person_id": Uuid::now_v7().to_string()}),
    )
    .await;
    assert_eq!(
        sel["detail"],
        "Choose a space. Personal context always belongs to you."
    );
    let missing_rev = pc_err(
        &server,
        &agent,
        "set_personal_context",
        json!({
            "space_id": sid, "text": "x", "idempotency_key": Uuid::now_v7().to_string()
        }),
    )
    .await;
    assert_eq!(missing_rev["detail"], "Read your Personal context first.");
    server.stop().await;
}
