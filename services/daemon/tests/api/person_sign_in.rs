use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::helpers::{Server, Settings, TEST_PASSWORD, TEST_USERNAME, namespace_path, two_people};

#[tokio::test]
async fn log_in_returns_access_and_refresh_tokens_when_password_matches() {
    let server = Server::start().await;
    let response = server.log_in(TEST_USERNAME, TEST_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["meta"], json!({}));
    let tokens = &body["data"];
    server.assert_token_issuer(tokens).await;
    let access = tokens["access_token"].as_str().unwrap();
    assert_eq!(access.split('.').count(), 3);
    assert_eq!(tokens["refresh_token"].as_str().unwrap().len(), 44);
    assert_eq!(tokens["token_type"], "Bearer");
    assert_eq!(tokens["expires_in"], 900);
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    let response = server.log_out(Some(access)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"data": null, "meta": {}})
    );
    server.stop().await;
}

#[tokio::test]
async fn log_in_fails_when_password_is_wrong() {
    let server = Server::start().await;
    let wrong = server.log_in(TEST_USERNAME, "wrong password").await;
    let unknown = server.log_in("unknown", TEST_PASSWORD).await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.headers()["content-type"], "application/problem+json");
    let body: Value = wrong.json().await.unwrap();
    assert_eq!(body, unknown.json::<Value>().await.unwrap());
    assert_eq!(
        body,
        json!({"type": "about:blank", "title": "Unauthorized", "status": 401, "code": "auth.unauthorized", "errors": []})
    );
    assert_eq!(
        server.log_in(TEST_USERNAME, TEST_PASSWORD).await.status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn refresh_person_sign_in_returns_new_tokens() {
    let server = Server::configured(|config| {
        config["bases"]["web"] = json!("https://lorebay.test:8443/".to_owned());
    })
    .await;
    let mut tokens = server.tokens().await;
    for _ in 0..2 {
        let response = server
            .refresh(tokens["refresh_token"].as_str().unwrap())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["meta"], json!({}));
        let new = &body["data"];
        server.assert_token_issuer(new).await;
        assert_ne!(new["access_token"], tokens["access_token"]);
        assert_ne!(new["refresh_token"], tokens["refresh_token"]);
        tokens = new.clone();
    }
    let response = server
        .refresh(tokens["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    let new = &body["data"];
    assert_eq!(
        server.log_out(new["access_token"].as_str()).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        server
            .refresh(new["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.stop().await;
}

#[tokio::test]
async fn refresh_person_sign_in_ends_person_sign_in_when_refresh_token_was_already_exchanged() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    let independent = server.tokens().await;
    let response = server
        .refresh(tokens["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let refreshed = response.json::<Value>().await.unwrap()["data"].clone();
    let unknown = server.refresh("unknown-refresh-token").await;
    let replay = server
        .refresh(tokens["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(replay.status(), unknown.status());
    assert_eq!(
        replay.headers()["content-type"],
        unknown.headers()["content-type"]
    );
    assert_eq!(
        replay.json::<Value>().await.unwrap(),
        unknown.json::<Value>().await.unwrap()
    );
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    assert_eq!(
        server
            .log_out(refreshed["access_token"].as_str())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .refresh(refreshed["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .log_out(independent["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    let signed_in = server.tokens().await;
    assert_eq!(
        server
            .log_out(signed_in["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn refresh_person_sign_in_fails_when_person_sign_in_is_expired() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    server.expire_person_sign_ins().await;
    assert_eq!(
        server
            .refresh(tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .log_out(tokens["access_token"].as_str())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.stop().await;
}

#[tokio::test]
async fn log_out_ends_person_sign_in() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    assert_eq!(tokens["expires_in"], 900);
    let access = tokens["access_token"].as_str();
    assert_eq!(server.log_out(access).await.status(), StatusCode::OK);
    assert_eq!(
        server.log_out(access).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .refresh(tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.stop().await;
}

#[tokio::test]
async fn call_web_api_fails_when_access_token_signature_is_invalid() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    let access = tokens["access_token"].as_str().unwrap();
    let (header_and_claims, signature) = access.rsplit_once('.').unwrap();
    let first = if signature.starts_with('A') { "B" } else { "A" };
    let forged = format!("{header_and_claims}.{first}{}", &signature[1..]);
    for token in [None, Some("not-a-jwt"), Some(forged.as_str())] {
        let response = server.log_out(token).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
    }
    assert_eq!(server.log_out(Some(access)).await.status(), StatusCode::OK);
    server.stop().await;
}

#[tokio::test]
async fn log_in_fails_when_account_was_removed_from_users_file() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("survivor", TEST_PASSWORD)]).await;
    assert_eq!(
        server.log_in(TEST_USERNAME, TEST_PASSWORD).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .log_out(tokens["access_token"].as_str())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .refresh(tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.stop().await;
}

#[tokio::test]
async fn log_in_succeeds_when_removed_account_is_added_back() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("survivor", TEST_PASSWORD)]).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[(TEST_USERNAME, "new password")]).await;
    assert_eq!(
        server.log_in(TEST_USERNAME, "new password").await.status(),
        StatusCode::OK
    );
    assert_eq!(
        server.log_in(TEST_USERNAME, TEST_PASSWORD).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .log_out(tokens["access_token"].as_str())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .refresh(tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.stop().await;
}

#[tokio::test]
async fn log_in_waits_after_failures_by_address_and_username() {
    let server = two_people().await;
    assert_password_base_waits(&server).await;
    assert_password_reset_keeps_username_count(&server).await;
    assert_password_username_across_addresses(&server).await;
    assert_password_later_wait_and_username_cap(&server).await;
    server.stop().await;
}

async fn assert_password_base_waits(server: &Server) {
    let unauthorized = json!({
        "type": "about:blank",
        "title": "Unauthorized",
        "status": 401,
        "code": "auth.unauthorized",
        "errors": []
    });
    for _ in 0..5 {
        let response = server.log_in(TEST_USERNAME, "wrong password").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.json::<Value>().await.unwrap(), unauthorized);
    }
    assert_rate_limited(server.log_in(TEST_USERNAME, TEST_PASSWORD).await, None).await;
    assert_rate_limited(server.log_in("unknown", "wrong password").await, None).await;
    sleep(Duration::from_millis(1100)).await;
    assert_eq!(
        server
            .log_in(TEST_USERNAME, "wrong password")
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_rate_limited(server.log_in(TEST_USERNAME, TEST_PASSWORD).await, Some(2)).await;
    sleep(Duration::from_millis(2100)).await;
    let response = server.log_in(TEST_USERNAME, TEST_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let tokens = response.json::<Value>().await.unwrap()["data"].clone();
    assert_eq!(
        server
            .refresh(tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
}

async fn assert_password_reset_keeps_username_count(server: &Server) {
    for _ in 0..4 {
        assert_eq!(
            server
                .log_in(TEST_USERNAME, "wrong password")
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert_rate_limited(server.log_in(TEST_USERNAME, TEST_PASSWORD).await, Some(1)).await;
}

async fn assert_password_username_across_addresses(server: &Server) {
    for (address, count) in [("192.0.2.1", 4), ("192.0.2.2", 4), ("192.0.2.3", 2)] {
        for _ in 0..count {
            assert_eq!(
                internal_log_in(server, address, "bob", "wrong password")
                    .await
                    .status(),
                StatusCode::UNAUTHORIZED
            );
        }
    }
    assert_rate_limited(
        internal_log_in(server, "192.0.2.4", "bob", TEST_PASSWORD).await,
        Some(1),
    )
    .await;
    sleep(Duration::from_millis(1100)).await;
    let response = internal_log_in(server, "192.0.2.4", TEST_USERNAME, TEST_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.json::<Value>().await.unwrap()["data"]["refresh_token"].is_string());
}

async fn assert_password_later_wait_and_username_cap(server: &Server) {
    assert_eq!(
        internal_log_in(server, "192.0.2.1", "bob", "wrong password")
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_rate_limited(
        internal_log_in(server, "192.0.2.1", "bob", TEST_PASSWORD).await,
        Some(2),
    )
    .await;
    for (wait_ms, address) in [
        (2100, "192.0.2.5"),
        (4100, "192.0.2.6"),
        (8100, "192.0.2.7"),
        (16100, "192.0.2.8"),
        (32100, "192.0.2.9"),
    ] {
        sleep(Duration::from_millis(wait_ms)).await;
        assert_eq!(
            internal_log_in(server, address, "bob", "wrong password")
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert_rate_limited(
        internal_log_in(server, "192.0.2.10", "bob", TEST_PASSWORD).await,
        Some(60),
    )
    .await;
}

async fn internal_log_in(
    server: &Server,
    address: &str,
    username: &str,
    password: &str,
) -> Response {
    server
        .internal(Method::POST, "/v1/sign-in", address)
        .json(&json!({"username": username, "password": password}))
        .send()
        .await
        .unwrap()
}

async fn assert_rate_limited(response: Response, expected_wait: Option<u64>) {
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let wait = response.headers()["retry-after"]
        .to_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    if let Some(expected) = expected_wait {
        assert_eq!(wait, expected);
    } else {
        assert!(wait >= 1);
    }
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "type": "about:blank",
            "title": "Too Many Requests",
            "status": 429,
            "code": "auth.rate_limited",
            "errors": []
        })
    );
}

#[tokio::test]
async fn call_web_api_fails_when_access_token_has_expired() {
    let server =
        Server::start_with_settings(Settings::builder().access_seconds(1_u64).build()).await;
    let tokens = server.tokens().await;
    // Refreshed tokens need the default lifetime to stay valid for the final call on slow runners.
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    sleep(Duration::from_secs(2)).await;
    assert_eq!(
        server
            .log_out(tokens["access_token"].as_str())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let response = server
        .refresh(tokens["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let new: Value = response.json().await.unwrap();
    assert_eq!(
        server
            .log_out(new["data"]["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn log_in_returns_same_error_for_unknown_username_when_hash_uses_nondefault_parameters() {
    let server = Server::start_with_nondefault_hash().await;
    let response = server.log_in(TEST_USERNAME, "incorrect password").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    let body: Value = response.json().await.unwrap();
    assert_eq!(
        body,
        json!({"type": "about:blank", "title": "Unauthorized", "status": 401, "code": "auth.unauthorized", "errors": []})
    );
    for password in ["incorrect password", TEST_PASSWORD] {
        let response = server.log_in("unknown", password).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.headers()["content-type"],
            "application/problem+json"
        );
        assert_eq!(response.json::<Value>().await.unwrap(), body);
    }
    let response = server.log_in(TEST_USERNAME, TEST_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let tokens: Value = response.json().await.unwrap();
    let response = server
        .log_out(tokens["data"]["access_token"].as_str())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"data": null, "meta": {}})
    );
    server.stop().await;
}

#[tokio::test]
async fn refresh_person_sign_in_ends_person_sign_in_when_older_replaced_refresh_token_is_presented()
{
    let server = Server::start().await;
    let original = server.tokens().await;
    let independent = server.tokens().await;
    let mut tokens = original.clone();
    for _ in 0..2 {
        let response = server
            .refresh(tokens["refresh_token"].as_str().unwrap())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        tokens = response.json::<Value>().await.unwrap()["data"].clone();
    }
    let replay = server
        .refresh(original["refresh_token"].as_str().unwrap())
        .await;
    let unknown = server.refresh("unknown-token").await;
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        replay.json::<Value>().await.unwrap(),
        unknown.json::<Value>().await.unwrap()
    );
    assert_eq!(
        server
            .log_out(tokens["access_token"].as_str())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .refresh(tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .log_out(independent["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    let fresh = server.tokens().await;
    assert_eq!(
        server
            .log_out(fresh["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn web_api_refuses_a_missing_malformed_or_forged_token() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    let access = tokens["access_token"].as_str().unwrap();
    let (header_and_claims, signature) = access.rsplit_once('.').unwrap();
    let first = if signature.starts_with('A') { "B" } else { "A" };
    let forged = format!("{header_and_claims}.{first}{}", &signature[1..]);
    let path = namespace_path("/spaces");
    assert_eq!(
        server
            .json(Method::GET, &path, Value::Null, Some(access))
            .await
            .status(),
        StatusCode::OK
    );
    for token in [None, Some("not-a-jwt"), Some(forged.as_str())] {
        let response = server.json(Method::GET, &path, Value::Null, token).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
        assert_eq!(
            response.headers()["content-type"],
            "application/problem+json"
        );
        assert_eq!(
            response.json::<Value>().await.unwrap()["code"],
            "auth.unauthorized"
        );
    }
    server.stop().await;
}
