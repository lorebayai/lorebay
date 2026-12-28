use serde_json::json;

use crate::helpers::{
    REDIRECT_URI, call, call_error, create_space, exchange_client_with, join_agent_in_space,
    two_people,
};

const KEY: &str = "0f3b1c52-7a44-4d19-9d3e-2f6a0c1b8e01";

#[tokio::test]
async fn claim_task_rejects_reused_key_from_different_session_or_reconnect() {
    let server = two_people().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = server.authorize_agent("Harbor").await;
    let parent = call(
        &server,
        &agent.tokens,
        "start_task",
        json!({"space_id": server.space_id(), "title": "Parent"}),
    )
    .await;
    let task = call(
        &server,
        &agent.tokens,
        "create_task",
        json!({"space_id": server.space_id(), "title": "Claimable", "parent": parent["task_id"]}),
    )
    .await;
    let first = json!({"task_id": task["task_id"], "session_id": "sess-1", "idempotency_key": KEY});
    assert_eq!(
        call(&server, &agent.tokens, "claim_task", first.clone()).await["state"],
        "working"
    );
    assert_eq!(
        call(&server, &agent.tokens, "claim_task", first.clone()).await["state"],
        "working"
    );
    let different_session =
        json!({"task_id": task["task_id"], "session_id": "sess-2", "idempotency_key": KEY});
    assert_eq!(
        call_error(&server, &agent.tokens, "claim_task", different_session).await["code"],
        "idempotency.key_reused"
    );
    let reconnected = exchange_client_with(
        &server,
        &agent.client_id,
        &person,
        REDIRECT_URI,
        Some(false),
    )
    .await;
    join_agent_in_space(&server, &person, &reconnected, "team", "Harbor").await;
    assert_eq!(
        call_error(&server, &reconnected, "claim_task", first).await["code"],
        "idempotency.key_reused"
    );
    server.stop().await;
}
