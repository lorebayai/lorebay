use lorebay_core::PERSONAL_CONTEXT_DISCLOSURE;
use reqwest::header::{CACHE_CONTROL, HeaderMap};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{ACCEPT_TYPES, NEWEST_VERSION, Server, VERSION_HEADER, request_body};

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
