use crate::device_sign_in;
use crate::helpers as api_helpers;
use crate::idempotency;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, TimeDelta, Utc};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::sleep;
use uuid::Uuid;

use crate::authorization::assert_permission_set;
use crate::oauth_token::assert_oauth_error;
use api_helpers::{
    DEVICE_A, Server, Settings, TEST_PASSWORD, TEST_USERNAME, assert_problem,
    create_password_session_ok, decode_claims, list, login, namespace_path, password_session,
    two_people,
};
use device_sign_in::{codes, decide, exchange};

const REMOVED_REFRESH_PATH: &str = "/v1/sign-in/refresh";

#[tokio::test]
async fn log_in_returns_access_and_refresh_tokens_when_password_matches() {
    let server = Server::start().await;
    let discovery = server.get("/v1/discovery").await;
    assert_eq!(discovery.status(), StatusCode::OK);
    let discovery: Value = discovery.json().await.unwrap();
    assert_eq!(
        discovery["capabilities"]["sign_in_methods"],
        json!({"password": true, "oidc": [], "email_link": false, "device_code": true})
    );
    assert_eq!(discovery["capabilities"]["sign_up"], Value::Null);
    assert_eq!(discovery["capabilities"]["account"], json!(["password"]));
    assert_eq!(
        discovery["capabilities"]["flow_modes"],
        json!({
            "sign_up": null,
            "recovery": null,
            "email_change": null,
            "social_sign_in": null,
            "session_token": null
        })
    );
    assert_password_issuer_absent(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    assert_eq!(
        decode_claims(browser["access_token"].as_str().unwrap())["kind"],
        "browser_session"
    );
    let device = codes(&server).await;
    assert_eq!(
        decide(&server, &device, &browser, "confirm", Some("team"))
            .await
            .status(),
        StatusCode::OK
    );
    let response = exchange(&server, "lorebay-cli", &device).await;
    assert_eq!(response.status(), StatusCode::OK);
    let tokens: Value = response.json().await.unwrap();
    let repeated = exchange(&server, "lorebay-cli", &device).await;
    assert_eq!(repeated.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        repeated.json::<Value>().await.unwrap()["error"],
        "invalid_grant"
    );
    assert_eq!(tokens["namespace"], "team");
    server.assert_token_issuer(&tokens).await;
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
        json!({"outcome": "done"})
    );
    assert_keyed_browser_writes(&server).await;
    server.stop().await;
}

async fn assert_password_issuer_absent(server: &Server) {
    for internal in [false, true] {
        let response = if internal {
            server
                .internal(Method::POST, "/v1/sign-in", "127.0.0.1")
                .json(&json!({"username": TEST_USERNAME, "password": TEST_PASSWORD}))
                .send()
                .await
                .unwrap()
        } else {
            server
                .json(
                    Method::POST,
                    "/api/v1/sign-in",
                    json!({"username": TEST_USERNAME, "password": TEST_PASSWORD}),
                    None,
                )
                .await
        };
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let body: Value = response.json().await.unwrap();
        assert!(body.get("access_token").is_none());
        assert!(body.get("refresh_token").is_none());
    }
}

#[tokio::test]
async fn log_in_fails_when_password_is_wrong() {
    let server = Server::start().await;
    let wrong = password_attempt(&server, TEST_USERNAME, "wrong password").await;
    let unknown = password_attempt(&server, "unknown", TEST_PASSWORD).await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.headers()["www-authenticate"], "Bearer");
    assert_eq!(wrong.headers()["content-type"], "application/problem+json");
    let body: Value = wrong.json().await.unwrap();
    assert_eq!(body, unknown.json::<Value>().await.unwrap());
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Sign-in failed",
            "status": 401,
            "code": "sign_in.failed",
            "detail": "That username and password don't match."
        })
    );
    assert_eq!(
        password_attempt(&server, TEST_USERNAME, TEST_PASSWORD)
            .await
            .status(),
        StatusCode::CREATED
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
            .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let new: Value = response.json().await.unwrap();
        server.assert_token_issuer(&new).await;
        assert_ne!(new["access_token"], tokens["access_token"]);
        assert_ne!(new["refresh_token"], tokens["refresh_token"]);
        tokens = new;
    }
    let response = server
        .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let new: Value = response.json().await.unwrap();
    assert_eq!(
        server.log_out(new["access_token"].as_str()).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        server
            .refresh_oauth("lorebay-cli", new["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    server.stop().await;
}

#[tokio::test]
async fn refresh_person_sign_in_ends_person_sign_in_when_refresh_token_was_already_exchanged() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    let independent = server.tokens().await;
    let response = server
        .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let refreshed = response.json::<Value>().await.unwrap();
    let prior_refresh = tokens["refresh_token"].as_str().unwrap();
    let unknown = server
        .refresh_oauth("lorebay-cli", "unknown-refresh-token")
        .await;
    assert_grace_refresh(
        &server,
        prior_refresh,
        refreshed["refresh_token"].as_str().unwrap(),
    )
    .await;
    server.age_rotated_at(prior_refresh).await;
    let replay = server.refresh_oauth("lorebay-cli", prior_refresh).await;
    assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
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
    assert_cli_reused_ended(server.log_out(refreshed["access_token"].as_str()).await).await;
    assert_oauth_error(
        server
            .refresh_oauth("lorebay-cli", refreshed["refresh_token"].as_str().unwrap())
            .await,
        "invalid_grant",
    )
    .await;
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
    assert_idle_cli_sign_in_s9(&server).await;

    let tokens = server.tokens().await;
    server.expire_person_sign_ins().await;
    assert_eq!(
        server
            .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::BAD_REQUEST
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

async fn assert_idle_cli_sign_in_s9(server: &Server) {
    let idle = server.tokens().await;
    let access = idle["access_token"].as_str().unwrap();
    let refresh = idle["refresh_token"].as_str().unwrap();
    let now = Utc::now();
    for path in [namespace_path("/people"), namespace_path("")] {
        let eighty_nine = (now - TimeDelta::days(89)).fixed_offset();
        server
            .set_timestamp_by_hash(
                ("person_sign_in", "refresh_token_hash", "last_used_at"),
                refresh,
                eighty_nine,
            )
            .await;
        let response = server
            .json(Method::GET, &path, Value::Null, Some(access))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let ninety = (now - TimeDelta::days(90)).fixed_offset();
    server
        .set_timestamp_by_hash(
            ("person_sign_in", "refresh_token_hash", "last_used_at"),
            refresh,
            ninety,
        )
        .await;
    for path in [namespace_path("/people"), namespace_path("")] {
        let response = server
            .json(Method::GET, &path, Value::Null, Some(access))
            .await;
        assert_problem(response, StatusCode::UNAUTHORIZED, "cli_sign_in.ended").await;
    }
    let oauth = server.refresh_oauth("lorebay-cli", refresh).await;
    assert_eq!(oauth.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        oauth.json::<Value>().await.unwrap()["error"],
        "invalid_grant"
    );
    let recheck = server
        .json(
            Method::GET,
            &namespace_path("/people"),
            Value::Null,
            Some(access),
        )
        .await;
    assert_problem(recheck, StatusCode::UNAUTHORIZED, "cli_sign_in.ended").await;
    assert_idle_cli_refresh_first_s9(server).await;
}

async fn assert_cli_reused_ended(response: Response) {
    let ended = assert_problem(response, StatusCode::UNAUTHORIZED, "cli_sign_in.ended").await;
    assert_eq!(ended["exit_code"], 3);
    assert!(
        ended["detail"]
            .as_str()
            .unwrap()
            .contains("ended because its refresh token was reused")
    );
}

async fn assert_idle_cli_refresh_first_s9(server: &Server) {
    let now = Utc::now();
    let ninety = (now - TimeDelta::days(90)).fixed_offset();
    let refresh_first = server.tokens().await;
    let refresh_first_access = refresh_first["access_token"].as_str().unwrap();
    let refresh_first_token = refresh_first["refresh_token"].as_str().unwrap();
    server
        .set_timestamp_by_hash(
            ("person_sign_in", "refresh_token_hash", "last_used_at"),
            refresh_first_token,
            ninety,
        )
        .await;
    assert_oauth_error(
        server
            .refresh_oauth("lorebay-cli", refresh_first_token)
            .await,
        "invalid_grant",
    )
    .await;
    server
        .set_timestamp_by_hash(
            ("person_sign_in", "refresh_token_hash", "last_used_at"),
            refresh_first_token,
            now.fixed_offset(),
        )
        .await;
    let persisted = assert_problem(
        server
            .json(
                Method::GET,
                &namespace_path("/people"),
                Value::Null,
                Some(refresh_first_access),
            )
            .await,
        StatusCode::UNAUTHORIZED,
        "cli_sign_in.ended",
    )
    .await;
    assert!(
        persisted["detail"]
            .as_str()
            .unwrap()
            .contains("ended after 90 days unused")
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn log_out_ends_person_sign_in() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    let second = server.tokens().await;
    assert_eq!(tokens["expires_in"], 900);
    let access = tokens["access_token"].as_str();
    let key = uuid::Uuid::now_v7().to_string();
    assert_eq!(
        idempotency::send(
            &server,
            &tokens,
            (Method::DELETE, "/v1/sign-in", &key),
            Value::Null
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_problem(
        idempotency::send(
            &server,
            &second,
            (Method::DELETE, "/v1/sign-in", &key),
            Value::Null,
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    let ended = assert_problem(
        server.log_out(access).await,
        StatusCode::UNAUTHORIZED,
        "cli_sign_in.ended",
    )
    .await;
    assert_eq!(ended["exit_code"], 3);
    assert!(
        ended["detail"]
            .as_str()
            .unwrap()
            .contains("Lorebay CLI was signed out.")
    );
    assert_oauth_error(
        server
            .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
            .await,
        "invalid_grant",
    )
    .await;
    assert_eq!(
        server
            .refresh_oauth("lorebay-cli", second["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    let fresh = server.tokens().await;
    assert_eq!(
        server
            .refresh_oauth("lorebay-cli", fresh["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    assert_oauth_error(
        server
            .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
            .await,
        "invalid_grant",
    )
    .await;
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
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("survivor", TEST_PASSWORD)]).await;
    assert_eq!(
        password_attempt(&server, TEST_USERNAME, TEST_PASSWORD)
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
    assert_eq!(
        server
            .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let survivor = login(&server, "survivor").await;
    let people = list(&server, &survivor, &namespace_path("/people")).await;
    assert_eq!(people.as_array().unwrap().len(), 1);
    assert_eq!(people[0]["username"], "survivor");
    refresh_session_ok(
        &server,
        session["refresh_token"].as_str().unwrap(),
        session["session"]["id"].as_str().unwrap(),
    )
    .await;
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
        password_attempt(&server, TEST_USERNAME, "new password")
            .await
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        password_attempt(&server, TEST_USERNAME, TEST_PASSWORD)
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
    assert_eq!(
        server
            .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::BAD_REQUEST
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
    let failed = json!({
        "type": "about:blank",
        "title": "Sign-in failed",
        "status": 401,
        "code": "sign_in.failed",
        "detail": "That username and password don't match."
    });
    for _ in 0..5 {
        let response = password_attempt(server, TEST_USERNAME, "wrong password").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
        assert_eq!(response.json::<Value>().await.unwrap(), failed);
    }
    assert_rate_limited(
        password_attempt(server, TEST_USERNAME, TEST_PASSWORD).await,
        None,
    )
    .await;
    assert_rate_limited(
        password_attempt(server, "unknown", "wrong password").await,
        None,
    )
    .await;
    sleep(Duration::from_millis(1100)).await;
    assert_eq!(
        password_attempt(server, TEST_USERNAME, "wrong password")
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_rate_limited(
        password_attempt(server, TEST_USERNAME, TEST_PASSWORD).await,
        Some(2),
    )
    .await;
    sleep(Duration::from_millis(2100)).await;
    let response = password_attempt(server, TEST_USERNAME, TEST_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let tokens = response.json::<Value>().await.unwrap();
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
            password_attempt(server, TEST_USERNAME, "wrong password")
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert_rate_limited(
        password_attempt(server, TEST_USERNAME, TEST_PASSWORD).await,
        Some(1),
    )
    .await;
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
    assert_eq!(response.status(), StatusCode::CREATED);
    assert!(response.json::<Value>().await.unwrap()["refresh_token"].is_string());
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
        .create_session(
            address,
            Some(DEVICE_A),
            None,
            password_session(username, password),
        )
        .await
}

async fn password_attempt(server: &Server, username: &str, password: &str) -> Response {
    internal_log_in(server, "127.0.0.1", username, password).await
}

async fn assert_rate_limited(response: Response, expected_wait: Option<u64>) {
    assert_session_locked(response, expected_wait).await;
}

#[tokio::test]
async fn call_web_api_takes_access_token_within_expiry_leeway() {
    let server =
        Server::start_with_settings(Settings::builder().access_seconds(1_u64).build()).await;
    let tokens = server.tokens().await;
    // Refreshed tokens need the default lifetime to stay valid for the final call on slow runners.
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    sleep(Duration::from_secs(2)).await;
    assert_eq!(
        server
            .json(
                Method::GET,
                &namespace_path("/people"),
                Value::Null,
                tokens["access_token"].as_str(),
            )
            .await
            .status(),
        StatusCode::OK
    );
    let response = server
        .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let new: Value = response.json().await.unwrap();
    assert_eq!(
        server.log_out(new["access_token"].as_str()).await.status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn log_in_returns_same_error_for_unknown_username_when_hash_uses_nondefault_parameters() {
    let server = Server::start_with_nondefault_hash().await;
    let response = password_attempt(&server, TEST_USERNAME, "incorrect password").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    let body: Value = response.json().await.unwrap();
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Sign-in failed",
            "status": 401,
            "code": "sign_in.failed",
            "detail": "That username and password don't match."
        })
    );
    for password in ["incorrect password", TEST_PASSWORD] {
        let response = password_attempt(&server, "unknown", password).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.headers()["content-type"],
            "application/problem+json"
        );
        assert_eq!(response.json::<Value>().await.unwrap(), body);
    }
    let response = password_attempt(&server, TEST_USERNAME, TEST_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let tokens: Value = response.json().await.unwrap();
    let response = server
        .internal(Method::DELETE, "/v1/sign-in", "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"outcome": "done"})
    );
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config.as_object_mut().unwrap().remove("users_file");
        config["org"]["bootstrap"] = json!(true);
    })
    .await;
    let response = password_attempt(&server, TEST_USERNAME, TEST_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.json::<Value>().await.unwrap(), body);
    server.stop().await;
}

#[tokio::test]
async fn refresh_person_sign_in_ends_person_sign_in_when_older_replaced_refresh_token_is_presented()
{
    let server = Server::start().await;
    let original = server.tokens().await;
    let independent = server.tokens().await;
    let mut tokens = original.clone();
    let mut first_successor = String::new();
    for step in 0..2 {
        let response = server
            .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        tokens = response.json::<Value>().await.unwrap();
        if step == 0 {
            first_successor = tokens["refresh_token"].as_str().unwrap().to_owned();
        }
    }
    let prior_refresh = original["refresh_token"].as_str().unwrap();
    assert_grace_refresh(&server, prior_refresh, &first_successor).await;
    server.age_rotated_at(prior_refresh).await;
    let replay = server.refresh_oauth("lorebay-cli", prior_refresh).await;
    let unknown = server.refresh_oauth("lorebay-cli", "unknown-token").await;
    assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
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
            .refresh_oauth("lorebay-cli", tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::BAD_REQUEST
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
    let unauthenticated_people = server
        .json(Method::GET, &namespace_path("/people"), Value::Null, None)
        .await;
    let body = assert_problem(
        unauthenticated_people,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Unauthorized",
            "status": 401,
            "code": "auth.unauthorized",
            "detail": "Sign in to continue.",
            "exit_code": 3
        })
    );
    server.stop().await;
}

const CHROME_MAC_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const DEVICE_B: &str = "Dw4NDAsKCQgHBgUEAwIBAAECAwQFBgcICQoLDA0ODxA";

#[tokio::test]
async fn one_account_table_set_and_one_session_table() {
    let server = Server::start().await;
    let first = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            Some(CHROME_MAC_AGENT),
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    assert_eq!(
        first.json::<Value>().await.unwrap()["session"]["new_device"],
        true
    );
    let _cli = server.tokens().await;
    let second = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_eq!(second.status(), StatusCode::CREATED);
    assert_eq!(
        second.json::<Value>().await.unwrap()["session"]["new_device"],
        false
    );
    server.stop().await;
}

#[tokio::test]
async fn create_session_returns_browser_session() {
    let server = Server::configured(|config| {
        config["http"]["trusted_proxies"] = json!(["127.0.0.1/32"]);
    })
    .await;
    let first = assert_first_browser_session(&server).await;
    assert_unknown_agent_device(&server).await;
    assert_device_reuse_s3(&server, &first).await;
    assert_browser_token_refused(&server, &first).await;
    let third = assert_browser_refresh_s2(&server, &first).await;
    assert_browser_sign_out(&server, &third).await;
    assert_refresh_route_visibility(&server).await;
    assert_refresh_openapi(&server).await;
    assert_session_input_refusals(&server).await;
    assert_public_refusal_s5(&server).await;
    server.stop().await;
    assert_sign_in_gate_refusal_s5().await;
}

async fn assert_first_browser_session(server: &Server) -> Value {
    let response = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            Some(CHROME_MAC_AGENT),
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["outcome"], "done");
    let session = &body["session"];
    let session_id = Uuid::parse_str(session["id"].as_str().unwrap()).unwrap();
    assert_eq!(session_id.get_version_num(), 7);
    assert_eq!(session["method"], "password");
    assert_eq!(session["new_device"], true);
    let _signed_in_at = parse_utc_millis(session["signed_in_at"].as_str().unwrap());
    let expires_at = parse_utc_millis(body["expires_at"].as_str().unwrap());
    let claims = decode_claims(body["access_token"].as_str().unwrap());
    assert_eq!(claims["kind"], "browser_session");
    assert_eq!(claims["sid"], session_id.to_string());
    let sub = claims["sub"].as_str().unwrap();
    assert_eq!(Uuid::parse_str(sub).unwrap().hyphenated().to_string(), sub);
    assert_eq!(claims["iss"], server.api_issuer);
    assert_eq!(claims["aud"], json!([server.api_issuer]));
    assert!(claims.get("tenant_id").is_none());
    assert_eq!(claims["exp"].as_i64().unwrap() * 1000, expires_at);
    assert_eq!(body["refresh_token"].as_str().unwrap().len(), 44);
    body
}

async fn assert_unknown_agent_device(server: &Server) {
    let body = password_session(TEST_USERNAME, TEST_PASSWORD);
    let created = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_B),
            Some("UnknownAgent/1.0"),
            body.clone(),
        )
        .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(
        created.json::<Value>().await.unwrap()["session"]["new_device"],
        true
    );
    let reused = server
        .create_session("127.0.0.1", Some(DEVICE_B), Some("UnknownAgent/1.0"), body)
        .await;
    assert_eq!(reused.status(), StatusCode::CREATED);
    assert_eq!(
        reused.json::<Value>().await.unwrap()["session"]["new_device"],
        false
    );
}

async fn assert_device_reuse_s3(server: &Server, first: &Value) {
    let response = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let reused: Value = response.json().await.unwrap();
    assert_eq!(reused["session"]["new_device"], false);
    assert_ne!(reused["session"]["id"], first["session"]["id"]);
}

async fn assert_browser_token_refused(server: &Server, session_body: &Value) {
    let access = session_body["access_token"].as_str().unwrap();
    let people = server
        .internal(Method::GET, "/v1/namespaces/team/people", "127.0.0.1")
        .bearer_auth(access)
        .send()
        .await
        .unwrap();
    assert_eq!(people.status(), StatusCode::OK);
    let people_body = people.json::<Value>().await.unwrap();
    assert!(
        people_body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|person| person["username"] == TEST_USERNAME)
    );
    let team_id = assert_browser_namespace(server, access).await;
    assert_browser_namespaces(server, access, &team_id).await;
    let profile = server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(access)
        .send()
        .await
        .unwrap();
    assert_eq!(profile.status(), StatusCode::OK);
    for path in [
        "/api/v1/namespaces".to_owned(),
        "/api/v1/me/profile".to_owned(),
        "/api/v1/namespaces/team/people".to_owned(),
        "/api/v1/namespaces/team".to_owned(),
        namespace_path("/spaces"),
    ] {
        let response = server
            .json(Method::GET, &path, Value::Null, Some(access))
            .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
        assert_eq!(
            response.json::<Value>().await.unwrap()["code"],
            "auth.unauthorized"
        );
    }
}

async fn refresh_session_ok(server: &Server, refresh_token: &str, session_id: &str) -> Value {
    let response = server.refresh(refresh_token).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.headers()["pragma"], "no-cache");
    let data = response.json::<Value>().await.unwrap();
    assert_eq!(data["outcome"], "done");
    assert_eq!(data["token_type"], "Bearer");
    assert_eq!(data["expires_in"], 900);
    let claims = decode_claims(data["access_token"].as_str().unwrap());
    assert_eq!(claims["kind"], "browser_session");
    assert_eq!(claims["sid"], session_id);
    assert_ne!(data["refresh_token"].as_str().unwrap(), refresh_token);
    data
}

async fn assert_grace_refresh(server: &Server, prior_refresh: &str, expected_successor: &str) {
    let grace = server.refresh_oauth("lorebay-cli", prior_refresh).await;
    assert_eq!(grace.status(), StatusCode::OK);
    assert_eq!(
        grace.json::<Value>().await.unwrap()["refresh_token"],
        expected_successor
    );
}

async fn assert_browser_refresh_refusals(server: &Server) {
    let unknown = assert_problem(
        server.refresh("unknown").await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    assert!(unknown.get("exit_code").is_none());
    assert_eq!(unknown["detail"], "Sign in to continue.");
    let cli = server.tokens().await;
    let agent = server.authorize_agent("Browser refresh refusal").await;
    for (client, tokens) in [
        ("lorebay-cli", &cli),
        (agent.client_id.as_str(), &agent.tokens),
    ] {
        let token = tokens["refresh_token"].as_str().unwrap();
        let response = server.refresh(token).await;
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
        let refused = assert_problem(response, StatusCode::UNAUTHORIZED, "auth.unauthorized").await;
        assert_eq!(refused, unknown);
        assert_eq!(
            server.refresh_oauth(client, token).await.status(),
            StatusCode::OK
        );
    }
    for (body, status, code) in [
        ("{", StatusCode::BAD_REQUEST, "validation.malformed"),
        (
            r#"{"refresh_token":""}"#,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
    ] {
        let response = server
            .internal(Method::POST, "/v1/me/sessions/refresh", "127.0.0.1")
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await
            .unwrap();
        let refused = assert_problem(response, status, code).await;
        assert!(refused.get("exit_code").is_none());
    }
}

async fn assert_refresh_route_visibility(server: &Server) {
    let cli = server.tokens().await;
    for (internal, path) in [
        (false, "/v1/me/sessions/refresh"),
        (false, REMOVED_REFRESH_PATH),
        (true, REMOVED_REFRESH_PATH),
    ] {
        let request = if internal {
            server.internal(Method::POST, path, "127.0.0.1")
        } else {
            server.client.post(format!("{}{path}", server.api_base()))
        };
        assert_problem(
            request
                .json(&json!({"refresh_token":cli["refresh_token"]}))
                .send()
                .await
                .unwrap(),
            if !internal && path == "/v1/me/sessions/refresh" {
                StatusCode::METHOD_NOT_ALLOWED
            } else {
                StatusCode::NOT_FOUND
            },
            if !internal && path == "/v1/me/sessions/refresh" {
                "validation.method_not_allowed"
            } else {
                "not_found.generic"
            },
        )
        .await;
    }
}

async fn assert_refresh_openapi(server: &Server) {
    let internal = server
        .internal(Method::GET, "/openapi.json", "127.0.0.1")
        .send()
        .await
        .unwrap();
    assert_eq!(internal.status(), StatusCode::OK);
    let internal: Value = internal.json().await.unwrap();
    assert!(internal["paths"]["/v1/me/sessions/refresh"]["post"].is_object());
    let repeated: Value = server
        .internal(Method::GET, "/v1/openapi.json", "127.0.0.1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(repeated["paths"].get("/v1/me/sessions/refresh").is_none());
    assert!(internal["paths"]["/v1/sign-in"]["delete"].is_object());
    let public = server.get("/api/v1/openapi.json").await;
    assert_eq!(public.status(), StatusCode::OK);
    let public: Value = public.json().await.unwrap();
    assert_eq!(public, repeated);
    assert!(public["paths"].get("/v1/me/sessions/refresh").is_none());
    for document in [&internal, &public] {
        assert!(document["paths"].get(REMOVED_REFRESH_PATH).is_none());
    }
    for schema in ["RefreshRequest", "TokenResponse"] {
        assert!(public["components"]["schemas"].get(schema).is_none());
    }
}

async fn assert_browser_refresh_s2(server: &Server, first: &Value) -> Value {
    assert_browser_refresh_refusals(server).await;
    assert_browser_refresh_grace_and_late(server, first).await;

    let second = create_password_session_ok(server, DEVICE_A).await;
    let second_id = second["session"]["id"].as_str().unwrap();
    let s2_r1 = second["refresh_token"].as_str().unwrap();
    let s2_t1 = refresh_session_ok(server, s2_r1, second_id).await;
    let s2_t2 = assert_namespaced_browser_replay_preserves_session(
        server,
        s2_r1,
        s2_t1["refresh_token"].as_str().unwrap(),
        second_id,
    )
    .await;
    let s2_r3 = s2_t2["refresh_token"].as_str().unwrap();
    assert_eq!(
        server.refresh_oauth("lorebay-cli", s2_r1).await.status(),
        StatusCode::BAD_REQUEST
    );
    let s2_t3 = refresh_session_ok(server, s2_r3, second_id).await;
    server.age_rotated_at(s2_r1).await;
    assert_oauth_replay_ends_session(server, s2_r1, s2_t3["refresh_token"].as_str().unwrap()).await;

    let third = create_password_session_ok(server, DEVICE_A).await;
    let third_id = third["session"]["id"].as_str().unwrap();
    let s3_r1 = third["refresh_token"].as_str().unwrap();
    let oauth_current = server.refresh_oauth("lorebay-cli", s3_r1).await;
    assert_eq!(oauth_current.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        oauth_current.json::<Value>().await.unwrap()["error"],
        "invalid_grant"
    );
    let current = refresh_session_ok(server, s3_r1, third_id).await;
    server
        .expire_oauth_credential("refresh_token_history", "expires_at")
        .await;
    let expired = assert_problem(
        server.refresh(s3_r1).await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    assert!(expired.get("exit_code").is_none());
    refresh_session_ok(server, current["refresh_token"].as_str().unwrap(), third_id).await
}

async fn assert_browser_refresh_grace_and_late(server: &Server, first: &Value) {
    let first_id = first["session"]["id"].as_str().unwrap();
    let r1 = first["refresh_token"].as_str().unwrap();
    let t1 = refresh_session_ok(server, r1, first_id).await;
    let r2 = t1["refresh_token"].as_str().unwrap();
    let t2 = refresh_session_ok(server, r2, first_id).await;
    let r3 = t2["refresh_token"].as_str().unwrap();
    let grace = server.refresh(r1).await;
    assert_eq!(grace.status(), StatusCode::OK);
    let grace = grace.json::<Value>().await.unwrap();
    assert_eq!(grace["refresh_token"], r2);
    assert_ne!(grace["access_token"], t1["access_token"]);
    server.age_rotated_at(r1).await;
    let ended = assert_problem(
        server.refresh(r1).await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    assert!(ended.get("exit_code").is_none());
    let ended = assert_problem(
        server.refresh(r3).await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
    assert!(ended.get("exit_code").is_none());
}

async fn assert_oauth_replay_ends_session(
    server: &Server,
    prior_refresh: &str,
    current_refresh: &str,
) {
    let oauth_replay = server.refresh_oauth("lorebay-cli", prior_refresh).await;
    assert_eq!(oauth_replay.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        oauth_replay.json::<Value>().await.unwrap()["error"],
        "invalid_grant"
    );
    let ended = assert_problem(
        server.refresh(current_refresh).await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
    assert!(ended.get("exit_code").is_none());
}

async fn assert_namespaced_browser_replay_preserves_session(
    server: &Server,
    prior_refresh: &str,
    current_refresh: &str,
    session_id: &str,
) -> Value {
    let team = format!("{}/team", server.mcp_resource);
    let replay = server
        .token_request(&[
            ("grant_type", "refresh_token"),
            ("client_id", "lorebay-cli"),
            ("refresh_token", prior_refresh),
            ("resource", &team),
        ])
        .await;
    assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        replay.json::<Value>().await.unwrap()["error"],
        "invalid_target"
    );
    refresh_session_ok(server, current_refresh, session_id).await
}

async fn assert_browser_sign_out(server: &Server, session: &Value) {
    let cli = server.tokens().await;
    let access = session["access_token"].as_str().unwrap();
    let refresh = session["refresh_token"].as_str().unwrap();
    let sign_out = server
        .internal(Method::DELETE, "/v1/sign-in", "127.0.0.1")
        .bearer_auth(access)
        .send()
        .await
        .unwrap();
    assert_eq!(sign_out.status(), StatusCode::OK);
    assert_eq!(
        sign_out.json::<Value>().await.unwrap(),
        json!({"outcome": "done"})
    );
    let ended_access = server
        .internal(Method::GET, "/v1/namespaces/team/people", "127.0.0.1")
        .bearer_auth(access)
        .send()
        .await
        .unwrap();
    assert_problem(ended_access, StatusCode::UNAUTHORIZED, "session.ended").await;
    let ended_web_api = server
        .internal(Method::GET, "/v1/namespaces/team", "127.0.0.1")
        .bearer_auth(access)
        .send()
        .await
        .unwrap();
    let ended_web_api_body =
        assert_problem(ended_web_api, StatusCode::UNAUTHORIZED, "session.ended").await;
    assert_eq!(ended_web_api_body["exit_code"], 3);
    assert_eq!(
        ended_web_api_body["detail"],
        "This browser's sign-in ended. Sign in again."
    );
    let ended = assert_problem(
        server.refresh(refresh).await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
    assert!(ended.get("exit_code").is_none());
    let cli_response = server
        .json(
            Method::GET,
            "/api/v1/namespaces/team/people",
            Value::Null,
            cli["access_token"].as_str(),
        )
        .await;
    assert_eq!(cli_response.status(), StatusCode::OK);
}

async fn assert_session_input_refusals(server: &Server) {
    for _ in 0..4 {
        fail_session(server, "192.0.2.40", TEST_USERNAME).await;
    }
    assert_bad_devices(server).await;
    for (body, field) in [
        (json!({"method": "oidc", "provider": "github"}), "method"),
        (
            json!({"method": "password", "login": "", "password": "wrong"}),
            "login",
        ),
        (
            json!({"method": "password", "login": TEST_USERNAME}),
            "password",
        ),
    ] {
        assert_validation_refusal(
            server
                .create_session("192.0.2.40", Some(DEVICE_A), Some(CHROME_MAC_AGENT), body)
                .await,
            field,
        )
        .await;
    }
    assert_bad_idempotency_key(server).await;
    fail_session(server, "192.0.2.40", TEST_USERNAME).await;
    let locked = server
        .create_session(
            "192.0.2.40",
            Some(DEVICE_A),
            Some(CHROME_MAC_AGENT),
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_eq!(locked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        locked.json::<Value>().await.unwrap()["code"],
        "sign_in.locked"
    );
}

async fn assert_bad_devices(server: &Server) {
    for header in [
        None,
        Some(""),
        Some("short"),
        Some("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh="),
        Some("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHhB"),
        Some("bad!char_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ] {
        assert_validation_refusal(
            server
                .create_session(
                    "192.0.2.40",
                    header,
                    Some(CHROME_MAC_AGENT),
                    password_session(TEST_USERNAME, "wrong"),
                )
                .await,
            "Lorebay-Device",
        )
        .await;
    }
}

async fn assert_bad_idempotency_key(server: &Server) {
    let response = server
        .internal(Method::POST, "/v1/me/sessions", "192.0.2.40")
        .header("Lorebay-Device", DEVICE_A)
        .header("Lorebay-Client-Agent", CHROME_MAC_AGENT)
        .header("Idempotency-Key", "not-a-uuid")
        .json(&password_session(TEST_USERNAME, TEST_PASSWORD))
        .send()
        .await
        .unwrap();
    let body = assert_validation_refusal(response, "Idempotency-Key").await;
    assert_eq!(body["errors"][0]["code"], "invalid_format");
}

async fn assert_validation_refusal(response: Response, expected_field: &str) -> Value {
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "validation.failed");
    assert_eq!(body["exit_code"], Value::Null);
    assert_eq!(body["errors"].as_array().unwrap().len(), 1);
    assert_eq!(body["errors"][0]["field"], expected_field);
    body
}

async fn assert_public_refusal_s5(server: &Server) {
    for _ in 0..4 {
        fail_session(server, "192.0.2.50", TEST_USERNAME).await;
    }
    for _ in 0..5 {
        let response = server
            .client
            .post(format!("{}/v1/me/sessions", server.api_base()))
            .header("Lorebay-Device", DEVICE_A)
            .header("X-Forwarded-For", "192.0.2.50")
            .json(&password_session(TEST_USERNAME, "wrong"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response.json::<Value>().await.unwrap()["code"],
            "validation.method_not_allowed"
        );
    }
    fail_session(server, "192.0.2.50", TEST_USERNAME).await;
    let locked = server
        .create_session(
            "192.0.2.50",
            Some(DEVICE_A),
            Some(CHROME_MAC_AGENT),
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_eq!(locked.status(), StatusCode::TOO_MANY_REQUESTS);
}

async fn assert_sign_in_gate_refusal_s5() {
    let gated = Server::configured(|config| {
        config["release"]["sign_in"] = json!(false);
        config["http"]["trusted_proxies"] = json!(["127.0.0.1/32"]);
    })
    .await;
    for password in ["wrong", "wrong", "wrong", "wrong", "wrong", TEST_PASSWORD] {
        let response = gated
            .create_session(
                "192.0.2.51",
                Some(DEVICE_A),
                Some(CHROME_MAC_AGENT),
                password_session(TEST_USERNAME, password),
            )
            .await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["code"], "server.feature_unsupported");
        assert_eq!(body["exit_code"], Value::Null);
        assert_eq!(
            body["detail"],
            "This Lorebay server doesn't support sign-in."
        );
    }
    for content_type in ["application/json", "text/plain"] {
        let response = gated
            .internal(Method::POST, "/v1/me/sessions/refresh", "127.0.0.1")
            .header("content-type", content_type)
            .body("{")
            .send()
            .await
            .unwrap();
        let refused = assert_problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await;
        assert!(refused.get("exit_code").is_none());
    }
    gated.stop().await;
}

#[tokio::test]
async fn create_session_answers_locked_after_the_limit() {
    let server = two_people().await;
    assert_same_failed_body_s4(&server).await;
    assert_session_address_lock_and_reset(&server).await;
    assert_session_username_lock_stays(&server).await;
    server.stop().await;
}

async fn assert_same_failed_body_s4(server: &Server) {
    let wrong = server
        .create_session(
            "192.0.2.99",
            Some(DEVICE_A),
            Some(CHROME_MAC_AGENT),
            password_session(TEST_USERNAME, "wrong"),
        )
        .await;
    let unknown = server
        .create_session(
            "192.0.2.98",
            Some(DEVICE_A),
            Some(CHROME_MAC_AGENT),
            password_session("unknown", TEST_PASSWORD),
        )
        .await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.headers()["www-authenticate"], "Bearer");
    assert_eq!(wrong.headers()["content-type"], "application/problem+json");
    let wrong_body: Value = wrong.json().await.unwrap();
    assert_eq!(wrong_body, unknown.json::<Value>().await.unwrap());
    assert_eq!(
        wrong_body,
        json!({
            "type": "about:blank",
            "title": "Sign-in failed",
            "status": 401,
            "code": "sign_in.failed",
            "detail": "That username and password don't match."
        })
    );
}

async fn assert_session_address_lock_and_reset(server: &Server) {
    for _ in 0..5 {
        fail_session(server, "192.0.2.1", TEST_USERNAME).await;
    }
    let locked = server
        .create_session(
            "192.0.2.1",
            Some(DEVICE_A),
            None,
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_session_locked(locked, Some(1)).await;
    sleep(Duration::from_millis(1100)).await;
    fail_session(server, "192.0.2.1", TEST_USERNAME).await;
    let doubled = server
        .create_session(
            "192.0.2.1",
            Some(DEVICE_A),
            None,
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_session_locked(doubled, Some(2)).await;
    sleep(Duration::from_millis(2100)).await;
    assert_eq!(
        server
            .create_session(
                "192.0.2.1",
                Some(DEVICE_A),
                None,
                password_session(TEST_USERNAME, TEST_PASSWORD),
            )
            .await
            .status(),
        StatusCode::CREATED
    );
}

async fn fail_session(server: &Server, address: &str, login: &str) {
    assert_eq!(
        server
            .create_session(
                address,
                Some(DEVICE_A),
                None,
                password_session(login, "wrong"),
            )
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

async fn assert_session_username_lock_stays(server: &Server) {
    for _ in 0..4 {
        fail_session(server, "192.0.2.1", "bob").await;
    }
    for (address, count) in [("192.0.2.2", 4), ("192.0.2.3", 2)] {
        for _ in 0..count {
            fail_session(server, address, "bob").await;
        }
    }
    let locked_bob = server
        .create_session(
            "192.0.2.4",
            Some(DEVICE_A),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await;
    assert_session_locked(locked_bob, Some(1)).await;
    // Alice had 7 failures (1 baseline + 6 in address lock); 3 more reach her username limit of 10.
    for address in ["192.0.2.11", "192.0.2.12", "192.0.2.13"] {
        fail_session(server, address, TEST_USERNAME).await;
    }
    let locked_alice = server
        .create_session(
            "192.0.2.15",
            Some(DEVICE_A),
            None,
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_session_locked(locked_alice, Some(1)).await;
}

async fn assert_session_locked(response: Response, expected_wait: Option<u64>) {
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    let retry_after: u64 = response.headers()["retry-after"]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    if let Some(expected_wait) = expected_wait {
        assert_eq!(retry_after, expected_wait);
    } else {
        assert!(retry_after >= 1);
    }
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "sign_in.locked");
    assert_eq!(body["exit_code"], Value::Null);
    let retry_at = body["retry_at"].as_str().unwrap();
    assert!(
        retry_at.ends_with('Z') && retry_at.contains('.'),
        "{retry_at}"
    );
    let retry_ms = parse_utc_millis(retry_at);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let delta_secs = ((retry_ms - now_ms) as f64 / 1000.0).ceil() as i64;
    assert!(
        (delta_secs - retry_after as i64).abs() <= 2,
        "retry_at={retry_at} retry_after={retry_after} delta={delta_secs}"
    );
    assert_eq!(
        body["detail"],
        format!("Too many tries. Try again at {retry_at}.")
    );
}

fn parse_utc_millis(value: &str) -> i64 {
    assert!(value.ends_with('Z') && value.contains('.'), "{value}");
    DateTime::parse_from_rfc3339(value)
        .unwrap()
        .timestamp_millis()
}

fn device_id(seed: u8) -> String {
    URL_SAFE_NO_PAD.encode([seed; 32])
}

#[tokio::test]
async fn unused_session_ends_then_goes() {
    let server = Server::start().await;
    let now = Utc::now();
    let unused = create_password_session_ok(&server, DEVICE_A).await;
    let unused_id = Uuid::parse_str(unused["session"]["id"].as_str().unwrap()).unwrap();
    let unused_refresh = unused["refresh_token"].as_str().unwrap();
    server
        .set_timestamp_by_id(
            ("session", "last_used_at"),
            unused_id,
            (now - TimeDelta::days(400)).fixed_offset(),
        )
        .await;
    for _ in 0..2 {
        let ended = assert_problem(
            server.refresh(unused_refresh).await,
            StatusCode::UNAUTHORIZED,
            "session.ended",
        )
        .await;
        assert!(ended.get("exit_code").is_none());
    }

    let (aged_devices, young_device, recent_refresh, recent_id) =
        seed_aged_and_young_devices(&server, now).await;

    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    let mut swept = false;
    for device in &aged_devices {
        let probed = create_password_session_ok(&server, device).await;
        if probed["session"]["new_device"] == true {
            swept = true;
            break;
        }
        sleep(Duration::from_secs(1)).await;
    }
    assert!(swept, "expired device was not removed within 10 s");
    let young_probe = create_password_session_ok(&server, &young_device).await;
    assert_eq!(young_probe["session"]["new_device"], false);
    refresh_session_ok(&server, &recent_refresh, &recent_id).await;
    server.stop().await;
}

async fn seed_aged_and_young_devices(
    server: &Server,
    now: DateTime<Utc>,
) -> (Vec<String>, String, String, String) {
    let aged_devices: Vec<String> = (10..20).map(device_id).collect();
    for device in &aged_devices {
        let created = create_password_session_ok(server, device).await;
        assert_eq!(created["session"]["new_device"], true);
        server
            .set_timestamp_by_hash(
                ("device", "device_hash", "last_signed_in_at"),
                device,
                (now - TimeDelta::days(401)).fixed_offset(),
            )
            .await;
    }
    let young_device = device_id(21);
    let recent = create_password_session_ok(server, &young_device).await;
    assert_eq!(recent["session"]["new_device"], true);
    server
        .set_timestamp_by_hash(
            ("device", "device_hash", "last_signed_in_at"),
            &young_device,
            (now - TimeDelta::days(399)).fixed_offset(),
        )
        .await;
    (
        aged_devices,
        young_device,
        recent["refresh_token"].as_str().unwrap().to_owned(),
        recent["session"]["id"].as_str().unwrap().to_owned(),
    )
}

async fn assert_browser_namespace(server: &Server, access: &str) -> String {
    let org = server
        .internal(Method::GET, "/v1/namespaces/team", "127.0.0.1")
        .bearer_auth(access)
        .send()
        .await
        .unwrap();
    assert_eq!(org.status(), StatusCode::OK);
    let org = org.json::<Value>().await.unwrap();
    assert_eq!(org["kind"], "org");
    assert_eq!(org["slug"], "team");
    assert_eq!(org["name"], "Team");
    assert!(org["id"].is_string());
    assert_eq!(
        org["address"],
        format!("{}/team", server.public_url.trim_end_matches('/'))
    );
    assert_eq!(org["role"], "admin");
    assert_permission_set(
        &org,
        &[
            "read_tenant",
            "manage_tenant",
            "manage_members",
            "manage_agents",
            "read_audit_log",
            "export_org",
            "read_content",
            "write_content",
        ],
    );
    org["id"].as_str().unwrap().to_owned()
}

async fn assert_browser_namespaces(server: &Server, access: &str, team_id: &str) {
    let response = server
        .internal(Method::GET, "/v1/namespaces", "127.0.0.1")
        .bearer_auth(access)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["next_cursor"], Value::Null);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{body}");
    assert_eq!(items[0]["slug"], TEST_USERNAME);
    assert_eq!(items[0]["name"], TEST_USERNAME);
    assert_eq!(items[0]["kind"], "personal");
    assert_eq!(items[0]["role"], Value::Null);
    assert_eq!(items[0]["waiting"], 0);
    assert!(Uuid::parse_str(items[0]["id"].as_str().unwrap()).is_ok());
    assert!(DateTime::parse_from_rfc3339(items[0]["joined_at"].as_str().unwrap()).is_ok());
    assert_eq!(items[1]["id"], team_id);
    assert_eq!(items[1]["slug"], "team");
    assert_eq!(items[1]["name"], "Team");
    assert_eq!(items[1]["kind"], "org");
    assert_eq!(items[1]["role"], "admin");
    assert_eq!(items[1]["waiting"], 0);
    assert!(DateTime::parse_from_rfc3339(items[1]["joined_at"].as_str().unwrap()).is_ok());
}

#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn assert_keyed_browser_writes(server: &Server) {
    let key = uuid::Uuid::now_v7().to_string();
    let mut sessions = Vec::new();
    for _ in 0..2 {
        let response = server
            .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
            .header("Idempotency-Key", &key)
            .header("Lorebay-Device", DEVICE_A)
            .json(&api_helpers::password_session("alice", TEST_PASSWORD))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        sessions.push(response.json::<Value>().await.unwrap());
    }
    assert_ne!(sessions[0]["access_token"], sessions[1]["access_token"]);
    let (_, username_key) = idempotency::replay(
        server,
        &sessions[0],
        (Method::POST, "/v1/me/username/accept"),
        (
            json!({"username":"alice"}),
            Some(json!({"username":"different"})),
        ),
        StatusCode::OK,
    )
    .await;
    let response = server
        .internal(Method::POST, "/v1/me/sessions/refresh", "127.0.0.1")
        .header("Idempotency-Key", "invalid")
        .json(&json!({"refresh_token":sessions[0]["refresh_token"]}))
        .send()
        .await
        .unwrap();
    assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let key = uuid::Uuid::now_v7().to_string();
    assert_problem(
        idempotency::send(
            server,
            &sessions[0],
            (Method::POST, "/v1/me/username/accept", &key),
            json!({"username":"bob"}),
        )
        .await,
        StatusCode::CONFLICT,
        "profile.username_fixed",
    )
    .await;
    assert_eq!(
        idempotency::send(
            server,
            &sessions[0],
            (Method::POST, "/v1/me/username/accept", &key),
            json!({"username":"alice"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        idempotency::send(
            server,
            &sessions[0],
            (
                Method::DELETE,
                "/v1/sign-in",
                &uuid::Uuid::now_v7().to_string()
            ),
            Value::Null
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_problem(
        idempotency::send(
            server,
            &sessions[0],
            (Method::POST, "/v1/me/username/accept", &username_key),
            json!({"username":"alice"}),
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
}

#[tokio::test]
async fn session_list_pages_current_first_and_omits_old_devices() {
    let server = Server::start().await;
    let current = create_password_session_ok(&server, DEVICE_A).await;
    for byte in [2, 3, 4] {
        create_password_session_ok(&server, &device_id(byte)).await;
    }
    let profile = settings_read(&server, &current, "/v1/me/profile").await;
    api_helpers::backdate_device_last_signed_in(
        &server,
        profile["id"].as_str().unwrap(),
        &lorebay_types::sha256_hex(&device_id(4)),
    )
    .await;
    let page = settings_read(&server, &current, "/v1/me/sessions?limit=1").await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["current"], true);
    assert_eq!(page["items"][0]["session"], session_id(&current));
    let cursor = page["next_cursor"].as_str().unwrap();
    let page = settings_read(
        &server,
        &current,
        &format!("/v1/me/sessions?cursor={cursor}"),
    )
    .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    assert!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["current"] == false)
    );
    assert!(page["next_cursor"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn session_end_by_id_ends_only_selected_browser() {
    let server = Server::start().await;
    let current = create_password_session_ok(&server, DEVICE_A).await;
    let other = create_password_session_ok(&server, &device_id(2)).await;
    let ended = settings_end(&server, &current, &session_id(&other)).await;
    assert_eq!(
        ended["ended"],
        json!({"browsers":1,"cli_sign_ins":0,"tokens":0})
    );
    assert_settings_session_ended(&server, &other).await;
    settings_read(&server, &current, "/v1/me/profile").await;
    server.stop().await;
}

#[tokio::test]
async fn session_end_current_keeps_other_browser() {
    let server = Server::start().await;
    let current = create_password_session_ok(&server, DEVICE_A).await;
    let other = create_password_session_ok(&server, &device_id(2)).await;
    let ended = settings_end(&server, &current, "current").await;
    assert_eq!(
        ended["ended"],
        json!({"browsers":1,"cli_sign_ins":0,"tokens":0})
    );
    assert_settings_session_ended(&server, &current).await;
    settings_read(&server, &other, "/v1/me/profile").await;
    server.stop().await;
}

#[tokio::test]
async fn session_end_others_keeps_current_browser_and_agent() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let agent = api_helpers::authorize_for(&server, &person, "Kept agent").await;
    let current = create_password_session_ok(&server, DEVICE_A).await;
    settings_end(&server, &current, "others").await;
    let cli = settings_cli(&server, &current).await;
    let other = create_password_session_ok(&server, &device_id(2)).await;
    let ended = settings_end(&server, &current, "others").await;
    assert_eq!(
        ended["ended"],
        json!({"browsers":1,"cli_sign_ins":1,"tokens":0})
    );
    assert_settings_session_ended(&server, &other).await;
    assert_eq!(
        idempotency::send(
            &server,
            &cli,
            (Method::GET, "/v1/me/profile", &Uuid::now_v7().to_string()),
            Value::Null
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    settings_read(&server, &current, "/v1/me/profile").await;
    assert_eq!(
        idempotency::send(
            &server,
            &agent,
            (
                Method::GET,
                &namespace_path("/spaces"),
                &Uuid::now_v7().to_string()
            ),
            Value::Null
        )
        .await
        .status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn session_end_others_refuses_only_browser_and_keeps_cli() {
    let server = Server::start().await;
    let current = create_password_session_ok(&server, DEVICE_A).await;
    let cli = settings_cli(&server, &current).await;
    assert_problem(
        idempotency::send(
            &server,
            &current,
            (
                Method::DELETE,
                "/v1/me/sessions/others",
                &Uuid::now_v7().to_string(),
            ),
            Value::Null,
        )
        .await,
        StatusCode::CONFLICT,
        "sign_out.only_browser",
    )
    .await;
    settings_read(&server, &cli, "/v1/me/profile").await;
    server.stop().await;
}

#[tokio::test]
async fn session_end_own_id_works_with_security_surface_off() {
    let server = Server::start().await;
    let current = create_password_session_ok(&server, DEVICE_A).await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["sign_in_security"] = json!(false);
    })
    .await;
    settings_end(&server, &current, &session_id(&current)).await;
    assert_settings_session_ended(&server, &current).await;
    server.stop().await;
}

async fn settings_read(server: &Server, person: &Value, path: &str) -> Value {
    let response = idempotency::send(
        server,
        person,
        (Method::GET, path, &Uuid::now_v7().to_string()),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn settings_end(server: &Server, person: &Value, target: &str) -> Value {
    let path = format!("/v1/me/sessions/{target}");
    let response = idempotency::send(
        server,
        person,
        (Method::DELETE, &path, &Uuid::now_v7().to_string()),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn settings_cli(server: &Server, browser: &Value) -> Value {
    let code = codes(server).await;
    assert_eq!(
        decide(server, &code, browser, "confirm", Some("team"))
            .await
            .status(),
        StatusCode::OK
    );
    let response = exchange(server, "lorebay-cli", &code).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

fn session_id(tokens: &Value) -> String {
    api_helpers::decode_claims(tokens["access_token"].as_str().unwrap())["sid"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn assert_settings_session_ended(server: &Server, person: &Value) {
    assert_problem(
        idempotency::send(
            server,
            person,
            (Method::GET, "/v1/me/profile", &Uuid::now_v7().to_string()),
            Value::Null,
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
}
