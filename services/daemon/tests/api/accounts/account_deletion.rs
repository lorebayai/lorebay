use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::database_accounts::{join_ren, restart_on_database_accounts, sign_in_ren};
use crate::helpers::{DEVICE_A, Server, TEST_USERNAME, assert_problem};

const DEVICE_B: &str = "Dw4NDAsKCQgHBgUEAwIBAAECAwQFBgcICQoLDA0ODxA";
const REN_PASSWORD: &str = "password for the fixture";
const REN_NEW_PASSWORD: &str = "a brand new password for ren";

#[tokio::test]
async fn password_change_through_daemon_ends_other_browsers_and_replays() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let (ren_a, _) = join_ren(&server).await;
    let token_a = ren_a["access_token"].as_str().unwrap();
    let ren_b = sign_in_ren_json(&server, DEVICE_B, REN_PASSWORD).await;
    let token_b = ren_b["access_token"].as_str().unwrap();

    let key = Uuid::now_v7().to_string();
    let challenge =
        fresh_challenge(patch_password(&server, token_a, &key, REN_NEW_PASSWORD).await).await;
    assert_eq!(
        sign_in_ren_on(&server, DEVICE_A, REN_PASSWORD)
            .await
            .status(),
        StatusCode::CREATED
    );
    let fresh = sign_in_ren_with_challenge(&server, challenge).await;
    let fresh_token = fresh["access_token"].as_str().unwrap();
    let changed = patch_password(&server, fresh_token, &key, REN_NEW_PASSWORD).await;
    assert_eq!(changed.status(), StatusCode::OK);
    let done: Value = changed.json().await.unwrap();
    assert_eq!(done["outcome"], "done");
    assert!(done["ended"]["browsers"].as_u64().unwrap() >= 1);

    let ren_c = sign_in_ren_json(&server, DEVICE_B, REN_NEW_PASSWORD).await;
    let token_c = ren_c["access_token"].as_str().unwrap();
    let replay = patch_password(&server, fresh_token, &key, REN_NEW_PASSWORD).await;
    assert_eq!(replay.status(), StatusCode::OK);
    assert_eq!(replay.json::<Value>().await.unwrap(), done);

    assert_problem(
        profile(&server, token_b).await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
    assert_eq!(profile(&server, token_c).await.status(), StatusCode::OK);
    assert_eq!(
        profile(&server, alice["access_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn delete_own_account_previews_refuses_mismatch_deletes_and_stops_browsers() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let (ren, _) = join_ren(&server).await;
    let ren_tok = ren["access_token"].as_str().unwrap();

    assert_delete_preview_and_mismatch(&server, ren_tok).await;
    let key = Uuid::now_v7().to_string();
    let challenge =
        fresh_challenge(delete_account(&server, ren_tok, &key, "ren@example.com").await).await;
    let fresh = sign_in_ren_with_challenge(&server, challenge).await;
    let fresh_tok = fresh["access_token"].as_str().unwrap();

    let deleted = delete_account(&server, fresh_tok, &key, "ren@example.com").await;
    assert_eq!(deleted.status(), StatusCode::OK);
    let body: Value = deleted.json().await.unwrap();
    assert_eq!(body["outcome"], "done");
    assert!(body["deletion_started_at"].is_string());

    assert_deleted_refusals(&server, ren_tok, fresh_tok, &key).await;
    assert_eq!(
        profile(&server, alice["access_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn disabled_account_deletion_checks_bearer_then_answers_501() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["account_deletion"] = json!(false);
    })
    .await;
    let bad = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth("bad")
        .body("{")
        .send()
        .await
        .unwrap();
    assert_problem(bad, StatusCode::UNAUTHORIZED, "auth.unauthorized").await;

    for token in [None, alice["access_token"].as_str()] {
        let mut req = server
            .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
            .header("Idempotency-Key", "not-a-key")
            .body("{");
        if let Some(bearer) = token {
            req = req.bearer_auth(bearer);
        }
        assert_problem(
            req.send().await.unwrap(),
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await;
    }
    server.stop().await;
}

async fn assert_delete_preview_and_mismatch(server: &Server, token: &str) {
    let preview = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    let preview = assert_problem(
        preview,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let items = preview["preview"].as_array().unwrap();
    assert!(items.iter().any(|item| item["kind"] == "namespace"));
    assert!(items.iter().any(|item| item["kind"] == "org"));
    assert_eq!(profile(server, token).await.status(), StatusCode::OK);

    let key = Uuid::now_v7().to_string();
    let mismatch = delete_account(server, token, &key, "wrong@example.com").await;
    let body = assert_problem(
        mismatch,
        StatusCode::UNPROCESSABLE_ENTITY,
        "account.confirm_mismatch",
    )
    .await;
    assert_eq!(body["address"], "ren@example.com");
    assert_eq!(profile(server, token).await.status(), StatusCode::OK);
}

async fn assert_deleted_refusals(server: &Server, old_tok: &str, fresh_tok: &str, key: &str) {
    assert_problem(
        profile(server, old_tok).await,
        StatusCode::UNAUTHORIZED,
        "caller.account_deleted",
    )
    .await;
    let replay = delete_account(server, fresh_tok, key, "ren@example.com").await;
    assert_problem(replay, StatusCode::UNAUTHORIZED, "caller.account_deleted").await;
    assert_eq!(sign_in_ren(server).await.status(), StatusCode::UNAUTHORIZED);
}

async fn fresh_challenge(response: reqwest::Response) -> String {
    let body = assert_problem(
        response,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await;
    body["challenge"].as_str().unwrap().to_owned()
}

async fn sign_in_ren_on(server: &Server, device: &str, password: &str) -> reqwest::Response {
    server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", device)
        .json(&json!({
            "method": "password",
            "login": "ren",
            "password": password,
        }))
        .send()
        .await
        .unwrap()
}

async fn sign_in_ren_json(server: &Server, device: &str, password: &str) -> Value {
    sign_in_ren_on(server, device, password)
        .await
        .json()
        .await
        .unwrap()
}

async fn sign_in_ren_with_challenge(server: &Server, challenge: String) -> Value {
    server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", DEVICE_A)
        .json(&json!({
            "method": "password",
            "login": "ren",
            "password": REN_PASSWORD,
            "fresh_challenge": challenge,
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn patch_password(
    server: &Server,
    token: &str,
    key: &str,
    password: &str,
) -> reqwest::Response {
    server
        .internal(Method::PATCH, "/v1/me/password", "127.0.0.1")
        .bearer_auth(token)
        .header("Idempotency-Key", key)
        .json(&json!({"password": password}))
        .send()
        .await
        .unwrap()
}

async fn delete_account(
    server: &Server,
    token: &str,
    key: &str,
    confirm: &str,
) -> reqwest::Response {
    server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(token)
        .header("Idempotency-Key", key)
        .json(&json!({"confirm": confirm}))
        .send()
        .await
        .unwrap()
}

async fn profile(server: &Server, token: &str) -> reqwest::Response {
    server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
}
