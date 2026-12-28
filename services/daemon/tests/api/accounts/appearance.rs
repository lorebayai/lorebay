use reqwest::{Method, Response, StatusCode};

use serde_json::{Value, json};

use crate::helpers::{Server, assert_problem};

async fn patch_appearance(server: &Server, tokens: &Value, body: Value) -> Response {
    server
        .internal(Method::PATCH, "/v1/me/appearance", "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn change_appearance_refuses_cli_caller() {
    let server = Server::start().await;
    let cli = server.tokens().await;
    let problem = assert_problem(
        patch_appearance(&server, &cli, json!({"theme": "dark"})).await,
        StatusCode::FORBIDDEN,
        "caller.browser_only",
    )
    .await;
    assert!(problem.get("exit_code").is_none());
    server.stop().await;
}
