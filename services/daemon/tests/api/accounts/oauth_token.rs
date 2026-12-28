use chrono::{TimeDelta, Utc};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    Server, TEST_USERNAME, agents_path, api, assert_problem, decode_claims, list_response,
    namespace_path,
};

const AGENT_NAME: &str = "Build agent";
const CLI_CLIENT: &str = "lorebay-cli";

#[tokio::test]
async fn exchange_code_returns_access_and_refresh_tokens() {
    let server = Server::start().await;
    let client = server.register_client("Example client").await;
    let code = server.approve_code(&client).await;
    let grant = server.exchange_code(&client, &code).await;
    assert_eq!(grant.headers()["cache-control"], "no-store");
    assert_eq!(grant.headers()["pragma"], "no-cache");
    let tokens = assert_tokens(grant).await;
    server.assert_token_issuer(&tokens).await;
    let claims = claims(&tokens);
    assert_eq!(claims["kind"], "agent_sign_in");
    let sub = claims["sub"].as_str().unwrap();
    let sid = claims["sid"].as_str().unwrap();
    assert_eq!(Uuid::parse_str(sub).unwrap().hyphenated().to_string(), sub);
    assert_eq!(Uuid::parse_str(sid).unwrap().hyphenated().to_string(), sid);
    assert_eq!(
        claims["exp"].as_u64().unwrap() - claims["iat"].as_u64().unwrap(),
        900
    );
    let cli_tokens = server.tokens().await;
    assert_eq!(claims["sub"], self::claims(&cli_tokens)["sub"]);
    let refreshed = assert_tokens(
        server
            .refresh_oauth(&client, tokens["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    let refreshed_claims = self::claims(&refreshed);
    assert_eq!(claims["sid"], refreshed_claims["sid"]);
    assert_eq!(claims["sub"], refreshed_claims["sub"]);
    server.stop().await;
}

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
async fn refresh_token_returns_new_tokens() {
    let server = Server::start().await;
    let agent = server.authorize_agent("Build agent").await;
    let oldest_refresh = agent.tokens["refresh_token"].as_str().unwrap().to_owned();
    let mut tokens = agent.tokens;
    let mut first_successor = Value::Null;
    for step in 0..2 {
        let deadline = (Utc::now() + TimeDelta::hours(1)).fixed_offset();
        server
            .set_timestamp_by_hash(
                ("agent_sign_in", "refresh_token_hash", "refresh_expires_at"),
                tokens["refresh_token"].as_str().unwrap(),
                deadline,
            )
            .await;
        let refreshed = assert_tokens(
            server
                .refresh_oauth(&agent.client_id, tokens["refresh_token"].as_str().unwrap())
                .await,
        )
        .await;
        assert_ne!(refreshed["refresh_token"], tokens["refresh_token"]);
        server.assert_token_issuer(&refreshed).await;
        assert_ne!(refreshed["access_token"], tokens["access_token"]);
        assert_eq!(claims(&refreshed)["sid"], claims(&tokens)["sid"]);
        assert_eq!(claims(&refreshed)["kind"], "agent_sign_in");
        // Only a sign-in the refresh renewed outlives its earlier deadline.
        server
            .lapse_through("agent_sign_in", "refresh_expires_at", deadline)
            .await;
        if step == 0 {
            first_successor = refreshed["refresh_token"].clone();
        }
        tokens = refreshed;
    }
    let grace = assert_tokens(
        server
            .refresh_oauth(&agent.client_id, &oldest_refresh)
            .await,
    )
    .await;
    assert_eq!(grace["refresh_token"], first_successor);
    assert_tokens(
        server
            .refresh_oauth(&agent.client_id, tokens["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn refresh_token_fails_when_agent_sign_in_is_expired() {
    let server = Server::start().await;
    let agent = server.authorize_agent("Build agent").await;
    server
        .expire_oauth_credential("agent_sign_in", "refresh_expires_at")
        .await;
    assert_oauth_error(
        server
            .refresh_oauth(
                &agent.client_id,
                agent.tokens["refresh_token"].as_str().unwrap(),
            )
            .await,
        "invalid_grant",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn refresh_token_fails_when_person_sign_in_is_expired() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    server.expire_person_sign_ins().await;
    assert_oauth_error(
        server
            .refresh_oauth(CLI_CLIENT, tokens["refresh_token"].as_str().unwrap())
            .await,
        "invalid_grant",
    )
    .await;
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

async fn assert_person(server: &Server, tokens: &Value) {
    let response = server
        .json(
            Method::GET,
            &api("/namespaces/team/people"),
            Value::Null,
            tokens["access_token"].as_str(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn refresh_token_ends_agent_sign_in_when_older_replaced_refresh_token_is_presented() {
    let server = Server::start().await;
    let agent = server.authorize_agent(AGENT_NAME).await;
    let independent = server.authorize_agent("Independent agent").await;
    let newest = refresh_twice(&server, &agent.client_id, &agent.tokens).await;
    let prior_refresh = agent.tokens["refresh_token"].as_str().unwrap();
    assert_oauth_error(
        server.refresh_oauth("unknown-client", prior_refresh).await,
        "invalid_grant",
    )
    .await;
    let newest = assert_tokens(
        server
            .refresh_oauth(&agent.client_id, newest["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    server.age_rotated_at(prior_refresh).await;
    assert_oauth_error(
        server.refresh_oauth("unknown-client", prior_refresh).await,
        "invalid_grant",
    )
    .await;
    assert_ended(&server, &agent.client_id, &newest).await;
    assert_live(
        &server,
        &independent.client_id,
        &independent.tokens,
        StatusCode::FORBIDDEN,
    )
    .await;
    let code = server.approve_code(&agent.client_id).await;
    assert_tokens(server.exchange_code(&agent.client_id, &code).await).await;
    server.stop().await;
}

#[tokio::test]
async fn refresh_token_ends_person_sign_in_when_older_replaced_cli_refresh_token_is_presented() {
    let server = Server::start().await;
    let original = server.tokens().await;
    let response = server
        .refresh_oauth(CLI_CLIENT, original["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let refreshed = response.json::<Value>().await.unwrap();
    let newest = assert_tokens(
        server
            .refresh_oauth(CLI_CLIENT, refreshed["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    let prior_refresh = original["refresh_token"].as_str().unwrap();
    assert_oauth_error(
        server.refresh_oauth("unknown-client", prior_refresh).await,
        "invalid_grant",
    )
    .await;
    let newest = assert_tokens(
        server
            .refresh_oauth(CLI_CLIENT, newest["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    server.age_rotated_at(prior_refresh).await;
    assert_oauth_error(
        server.refresh_oauth("unknown-client", prior_refresh).await,
        "invalid_grant",
    )
    .await;
    assert_ended(&server, CLI_CLIENT, &newest).await;
    let fresh = server.tokens().await;
    assert_person(&server, &fresh).await;
    server.stop().await;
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
