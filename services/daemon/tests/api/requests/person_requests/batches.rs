use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{Server, authorize_for, login, request};
use crate::tasks::helpers::space_member;

use super::helpers::{read, setup, submit_path};

#[tokio::test]
async fn entry_removal_settles_only_parents_with_no_pending_proposals() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let decider = login(&server, "bob").await;
    let first = super::helpers::seed(&server, &owner, "Removed").await;
    let second = super::helpers::seed(&server, &owner, "Surviving").await;
    let mut parents = Vec::new();
    for mode in ["stale", "resolved", "pending"] {
        let parent = submit_stale_parent(&server, &agent, (&first, &second), mode).await;
        if mode == "resolved" {
            let child = &parent["proposals"][1];
            super::decline_code(
                &server,
                &decider,
                child,
                json!({"hash":child["hash"],"reason":"not_needed"}),
            )
            .await;
        }
        parents.push((mode, parent));
    }
    super::helpers::delete_entry(&server, &owner, first["key"].as_str().unwrap()).await;
    let mut statuses = Vec::new();
    for (mode, parent) in parents {
        let result = read(&server, &owner, parent["key"].as_str().unwrap()).await;
        statuses.push((
            json!(mode),
            result["status"].clone(),
            result["proposals"][0]["status"].clone(),
            result["decided_by"].clone(),
        ));
    }
    assert_eq!(
        statuses,
        vec![
            (json!("stale"), json!("stale"), json!("stale"), Value::Null),
            (
                json!("resolved"),
                json!("resolved"),
                json!("stale"),
                json!("bob")
            ),
            (
                json!("pending"),
                json!("pending"),
                json!("stale"),
                Value::Null
            ),
        ]
    );
}

async fn submit_stale_parent(
    server: &Server,
    agent: &Value,
    (first, second): (&Value, &Value),
    mode: &str,
) -> Value {
    let mut proposals = vec![
        json!({"action":"change","version":1,"target_key":first["key"],"content":"Proposed","rationale":"Improve the guide"}),
    ];
    if mode != "stale" {
        proposals.push(json!({"action":"change","version":1,"target_key":second["key"],"content":"Sibling","rationale":"Improve the guide"}));
    }
    let batch = request(
        server,
        agent,
        Method::POST,
        &submit_path(),
        json!({"proposals":proposals}),
    )
    .await;
    assert_eq!(batch.status(), StatusCode::CREATED);
    let batch = batch.json::<Value>().await.unwrap();
    batch["requests"][0].clone()
}
