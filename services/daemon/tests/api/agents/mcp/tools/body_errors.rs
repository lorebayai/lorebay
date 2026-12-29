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
