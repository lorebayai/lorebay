use crate::helpers::{escaped_notes, full_failed_finish};
use crate::tasks::helpers as tasks;
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::helpers::{
    ACCEPT_TYPES, NEWEST_VERSION, Server, VERSION_HEADER, assert_problem, authorize_for,
    create_space, request_body,
};

#[tokio::test]
async fn mcp_refuses_more_json_values_than_valid_call_holds() {
    let (server, _, agent) = setup().await;
    let mut body = request_body("tools/list", NEWEST_VERSION);
    body["params"]["values"] = json!(vec![0; 100_000]);
    let response = server
        .client
        .post(format!(
            "http://{}{}",
            server.address,
            server.mcp_path().await
        ))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, NEWEST_VERSION)
        .header("mcp-method", "tools/list")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_problem(response, StatusCode::BAD_REQUEST, "validation.malformed").await;
    server.stop().await;
}

async fn setup() -> (Server, Value, Value) {
    let server = Server::executable().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = authorize_for(&server, &person, "Research agent").await;
    (server, person, agent)
}

#[tokio::test]
async fn mcp_missing_task_finish_admits_eight_default_escaped_notes() {
    let server = Server::executable().await;
    let (server, _, agent) = tasks::setup_on(server).await;
    let mut args = full_failed_finish();
    args["task_id"] = json!("00000000-0000-0000-0000-000000000001");
    let mut body = request_body("tools/call", NEWEST_VERSION);
    body["params"]["name"] = json!("finish_task");
    body["params"]["arguments"] = args;
    let response = server
        .client
        .post(format!(
            "http://{}{}",
            server.address,
            server.mcp_path().await
        ))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, NEWEST_VERSION)
        .header("content-type", "application/json")
        .header("mcp-method", "tools/call")
        .header("mcp-name", "finish_task")
        .body(escaped_notes(&body))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["result"]["isError"], true, "{body}");
    assert_eq!(
        body["result"]["structuredContent"]["code"],
        "not_found.generic",
        "{body}"
    );
    server.stop().await;
}
