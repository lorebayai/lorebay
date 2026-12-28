use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, authorize_for, create_password_session_for, login, task_key,
    web_page,
};

use super::helpers::{SPACE, append, create, read, setup, space_member, tasks_path};

/// Bob joins the team, and Bob's agent works on a task Alice can read.
async fn work_by_bobs_agent() -> (Server, Value, Value) {
    let (server, alice, _) = setup().await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Claude Code").await;
    let task = create(&server, &agent, SPACE, "Shared work").await;
    append(&server, &agent, &task, "First step").await;
    let id = read(&server, &alice, &task_key(1)).await["person_id"].clone();
    (server, alice, json!({"id":id,"name":"bob"}))
}

#[tokio::test]
async fn hears_next_chat_is_omitted_for_another_person() {
    let (server, _, _) = work_by_bobs_agent().await;
    let web = create_password_session_for(&server, TEST_USERNAME, DEVICE_A).await;
    let task = web_page(
        &server,
        &web,
        &format!("{}/{}", tasks_path(), task_key(1)),
        &[],
    )
    .await;
    assert!(task.get("hears_next_chat").is_none(), "{task}");
    server.stop().await;
}
