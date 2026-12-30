use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, TEST_USERNAME, agents_path, assert_problem, decode_claims, list_response,
    namespace_path,
};

const AGENT_NAME: &str = "Build agent";
const CLI_CLIENT: &str = "lorebay-cli";

#[tokio::test]
async fn exchange_code_fails_when_code_is_expired() {
    let server = Server::start().await;
    let client = server.register_client("Example client").await;
    let code = server.approve_code(&client).await;
    server
        .expire_oauth_credential("oauth_code", "expires_at")
        .await;
    assert_oauth_error(server.exchange_code(&client, &code).await, "invalid_grant").await;
    let fresh_code = server.approve_code(&client).await;
    assert_tokens(server.exchange_code(&client, &fresh_code).await).await;
    server.stop().await;
}

#[tokio::test]
async fn exchange_code_refuses_changed_redirect_port() {
    let server = Server::start().await;
    let client = server.register_client("Example client").await;
    let code = server.approve_code(&client).await;

    let response = server
        .exchange_code_at(&client, &code, "http://127.0.0.1:46138/callback")
        .await;
    assert_oauth_error(response, "invalid_grant").await;
    server.stop().await;
}

async fn assert_tokens(response: Response) -> Value {
    let body = assert_token_fields(response).await;
    assert_eq!(body.as_object().unwrap().len(), 4);
    body
}

async fn assert_token_fields(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.headers()["pragma"], "no-cache");
    assert_eq!(response.headers()["content-type"], "application/json");
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["token_type"], "Bearer");
    assert!(body["expires_in"].as_u64().unwrap() > 0);
    assert_eq!(body["refresh_token"].as_str().unwrap().len(), 44);
    assert_eq!(body["access_token"].as_str().unwrap().split('.').count(), 3);
    body
}

pub(super) async fn assert_oauth_error(response: Response, expected: &str) {
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.headers()["pragma"], "no-cache");
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["error"], expected);
    assert!(
        body["error_description"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert_eq!(body.as_object().unwrap().len(), 2);
}

fn claims(tokens: &Value) -> Value {
    decode_claims(tokens["access_token"].as_str().unwrap())
}

#[tokio::test]
async fn exchange_code_ends_agent_sign_in_when_code_was_already_exchanged() {
    let server = Server::start().await;
    let client = server.register_client(AGENT_NAME).await;
    let code = server.approve_code(&client).await;
    let original = assert_tokens(server.exchange_code(&client, &code).await).await;
    let newest = refresh_twice(&server, &client, &original).await;
    assert_oauth_error(server.exchange_code(&client, &code).await, "invalid_grant").await;
    let refused = assert_problem(
        list_response(&agents_path(), &server, &original, &[]).await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    assert_eq!(
        refused["detail"],
        format!(
            "Lorebay disconnected this tool because its credentials were used again after being replaced. \
             Ask {TEST_USERNAME} to reconnect it; nothing you do is recorded in Lorebay until then."
        )
    );
    assert_oauth_error(
        server
            .refresh_oauth(&client, original["refresh_token"].as_str().unwrap())
            .await,
        "invalid_grant",
    )
    .await;
    assert_ended(&server, &client, &newest).await;
    let person = server.tokens().await;
    let sid = claims(&original)["sid"].as_str().unwrap().to_owned();
    let history = server
        .json(
            Method::GET,
            &namespace_path(&format!("/sign-ins/{sid}")),
            Value::Null,
            person["access_token"].as_str(),
        )
        .await;
    assert_eq!(history.status(), StatusCode::OK);
    assert_eq!(
        history.json::<Value>().await.unwrap()["ending"]["reason"],
        "code_replayed"
    );
    let fresh_code = server.approve_code(&client).await;
    let fresh = assert_tokens(server.exchange_code(&client, &fresh_code).await).await;
    assert_oauth_error(server.exchange_code(&client, &code).await, "invalid_grant").await;
    assert_live(&server, &client, &fresh, StatusCode::UNPROCESSABLE_ENTITY).await;
    server.stop().await;
}

async fn refresh_twice(server: &Server, client: &str, original: &Value) -> Value {
    let mut tokens = original.clone();
    for _ in 0..2 {
        tokens = assert_tokens(
            server
                .refresh_oauth(client, tokens["refresh_token"].as_str().unwrap())
                .await,
        )
        .await;
    }
    tokens
}

async fn assert_ended(server: &Server, client: &str, tokens: &Value) {
    let response = server
        .json(
            Method::GET,
            &agents_path(),
            Value::Null,
            tokens["access_token"].as_str(),
        )
        .await;
    if client == CLI_CLIENT {
        assert_cli_refresh_reused(response).await;
    } else {
        let body = assert_problem(response, StatusCode::UNAUTHORIZED, "agent_sign_in.ended").await;
        assert_eq!(body["exit_code"], 3);
        assert_eq!(
            body["detail"],
            format!(
                "Lorebay disconnected this tool because its credentials were used again after being replaced. \
                 Ask {TEST_USERNAME} to reconnect it; nothing you do is recorded in Lorebay until then."
            )
        );
    }
    assert_oauth_error(
        server
            .refresh_oauth(client, tokens["refresh_token"].as_str().unwrap())
            .await,
        "invalid_grant",
    )
    .await;
}

async fn assert_cli_refresh_reused(response: Response) {
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["code"], "cli_sign_in.ended");
    assert_eq!(body["exit_code"], 3);
    assert!(
        body["detail"]
            .as_str()
            .unwrap()
            .contains("ended because its refresh token was reused")
    );
}

async fn assert_live(server: &Server, client: &str, tokens: &Value, expected: StatusCode) {
    assert_eq!(
        server
            .json(
                Method::GET,
                &agents_path(),
                Value::Null,
                tokens["access_token"].as_str()
            )
            .await
            .status(),
        expected
    );
    assert_tokens(
        server
            .refresh_oauth(client, tokens["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
}

#[tokio::test]
async fn exchange_code_spends_code_terminally_when_live_cap_reached() {
    let server = Server::configured(|config| {
        config["agents"]["sign_ins_per_person"] = json!(1);
        config["agents"]["advanced"]["sign_in_starts_per_hour"] = json!(10);
    })
    .await;
    let ca = server.register_client("CapTokA").await;
    let cb = server.register_client("CapTokB").await;
    let code_a = server.approve_code(&ca).await;
    let code_b = server.approve_code(&cb).await;
    let tok_a = assert_tokens(server.exchange_code(&ca, &code_a).await).await;
    let cap_err = server.exchange_code(&cb, &code_b).await;
    assert_eq!(cap_err.status(), StatusCode::BAD_REQUEST);
    let cap_body = cap_err.json::<Value>().await.unwrap();
    assert_eq!(cap_body["error"], "invalid_grant");
    let cap_desc = cap_body["error_description"].as_str().unwrap().to_owned();
    assert!(cap_desc.contains("1 connected tool in Team"), "{cap_body}");
    let cli = server.tokens().await;
    let sid_a = claims(&tok_a)["sid"].as_str().unwrap().to_owned();
    let dc = server
        .json(
            Method::POST,
            &namespace_path(&format!("/sign-ins/{sid_a}/disconnect")),
            json!({"confirm": true}),
            cli["access_token"].as_str(),
        )
        .await;
    assert_eq!(dc.status(), StatusCode::OK);
    let retry_spent = server.exchange_code(&cb, &code_b).await;
    assert_eq!(retry_spent.status(), StatusCode::BAD_REQUEST);
    let retry_body = retry_spent.json::<Value>().await.unwrap();
    assert_eq!(retry_body["error"], "invalid_grant");
    assert_ne!(retry_body["error_description"].as_str().unwrap(), cap_desc);
    let fresh = server.approve_code(&cb).await;
    assert_tokens(server.exchange_code(&cb, &fresh).await).await;
    server.stop().await;
}
