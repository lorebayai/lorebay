use std::process::Output;

use chrono::{DateTime, Utc};
use reqwest::Method;
use serde_json::{Value, json};

use super::{PASSWORD, Server, assert_success, body, create, create_entry, space_path};

pub fn assert_decision_receipt(output: &Output, request: &Value, verb: &str, reason: &str) {
    assert_success(output);
    assert!(output.stderr.is_empty());
    let resolution = &request["resolution"];
    let (name, time, channel) = if resolution.is_object() {
        (
            resolution["by"]["name"].as_str().unwrap(),
            resolution["resolved_at"].as_str().unwrap(),
            format!(" · {}", resolution["channel"].as_str().unwrap()),
        )
    } else {
        (
            request["decided_by"].as_str().unwrap(),
            request["decided_at"].as_str().unwrap(),
            String::new(),
        )
    };
    let key = request["key"].as_str().unwrap();
    let clock = DateTime::parse_from_rfc3339(time)
        .unwrap()
        .with_timezone(&Utc)
        .format("%-I:%M %p UTC");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{key} {verb} by {name}{channel} · {clock}{reason}\n")
    );
}

/// A default server, and an agent's Rule changes in one request.
pub async fn rule_request(names: &[&str]) -> (Server, String, Value) {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("Juno").await;
    let task = server
        .json(
            Method::POST,
            &format!("{}/tasks", space_path(&space)),
            json!({"title": "Set rules"}),
            agent["access_token"].as_str(),
        )
        .await;
    let mut proposals = Vec::new();
    for name in names {
        let entry = create_entry(&server, &space, name, "Rule", "Body").await;
        proposals.push(json!({
            "action": "change",
            "target_key": entry["key"],
            "version": 1,
            "rule": true,
            "rationale": "Make it binding"
        }));
    }
    let submitted = server
        .json(
            Method::POST,
            &format!("{}/knowledge/propose", space_path(&space)),
            json!({"task_id": task["task_id"], "proposals": proposals}),
            agent["access_token"].as_str(),
        )
        .await;
    let key = submitted["requests"][0]["key"].as_str().unwrap();
    let shown = server
        .run(&["request", "show", key, "--space", &space, "--json"])
        .await;
    assert_success(&shown);
    (server, space, body(&shown))
}

/// Gives the step-up for one change and approves it, as the step-up page does.
pub async fn approve_on_step_up_page(
    server: &Server,
    space: &str,
    request: &Value,
    change: &Value,
) {
    let session = server.web_session(&server.username).await;
    server
        .internal_json(
            Method::POST,
            "/v1/namespaces/team/step-ups",
            json!({
                "request": request["id"],
                "decision": "approve",
                "proposal": change["id"],
                "hash": change["hash"],
                "password": PASSWORD
            }),
            Some(&session),
        )
        .await;
    let id = change["id"].as_str().unwrap();
    server
        .internal_json(
            Method::POST,
            &format!("/v1/namespaces/team/spaces/{space}/knowledge/proposals/{id}/approve"),
            json!({"hash": change["hash"]}),
            Some(&session),
        )
        .await;
}

pub fn step_up_line(request: &Value) -> String {
    format!(
        "{} changes a Rule, so it steps up. Approve it on the step-up page: {}\n",
        request["key"].as_str().unwrap(),
        request["short_link"].as_str().unwrap()
    )
}
