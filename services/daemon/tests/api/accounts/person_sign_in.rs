use crate::helpers as api_helpers;
use crate::idempotency;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use uuid::Uuid;

use super::device_sign_in::{codes, decide, exchange};
use api_helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, create_password_session_ok,
    decode_claims, list, login, namespace_path, password_session,
};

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
    assert_problem(
        server
            .refresh(session["refresh_token"].as_str().unwrap())
            .await,
        StatusCode::UNAUTHORIZED,
        "caller.account_stopped",
    )
    .await;
    server.stop().await;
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

fn device_id(seed: u8) -> String {
    URL_SAFE_NO_PAD.encode([seed; 32])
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
async fn delete_cli_sign_in_fails_when_sign_in_is_not_the_callers() {
    let server = api_helpers::two_people_with_personal_spaces().await;
    let alice = login(&server, TEST_USERNAME).await;
    let bob = login(&server, "bob").await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let namespaces = settings_read(&server, &browser, "/v1/namespaces").await;
    let personal = namespaces["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|namespace| namespace["kind"] == "personal")
        .unwrap()["slug"]
        .as_str()
        .unwrap();
    for (tokens, namespace, sign_in) in [
        (&alice, "team", session_id(&bob)),
        (&browser, personal, session_id(&alice)),
    ] {
        let path = format!("/v1/namespaces/{namespace}/cli-sign-ins/{sign_in}");
        let response = idempotency::send(
            &server,
            tokens,
            (Method::DELETE, &path, &Uuid::now_v7().to_string()),
            Value::Null,
        )
        .await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    let path = format!("/v1/namespaces/{personal}/tokens");
    assert_eq!(
        settings_read(&server, &browser, &path).await["items"],
        json!([])
    );
    for tokens in [&alice, &bob] {
        let listed = list(&server, tokens, &namespace_path("/tokens")).await;
        let items = listed.as_array().unwrap();
        assert!(items.iter().any(|item| item["id"] == session_id(tokens)));
    }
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
