use chrono::DateTime;
use reqwest::{Method, Response, StatusCode};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, ExprTrait};
use serde_json::{Value, json};
use url::Url;

use crate::helpers::{
    DEVICE_A, SECOND_LOOPBACK, Server, TEST_PASSWORD, api, assert_problem,
    create_password_session_ok, oauth,
};

const CLI_CLIENT: &str = "lorebay-cli";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const UNNAMED_DEVICE: &str = "Command line on an unnamed computer";

fn read_path(user_code: &str) -> String {
    format!("/v1/me/device-requests/{user_code}")
}

fn decision_path(user_code: &str) -> String {
    format!("/v1/me/device-requests/{user_code}")
}

#[tokio::test]
async fn request_device_code_returns_user_code_and_verification_address() {
    let server = Server::configured(|config| {
        config["bases"]["web"] = json!("https://lorebay.test/".to_owned())
    })
    .await;
    let request = device_request(&server, CLI_CLIENT, Some("untrusted.example")).await;
    let body = request.json::<Value>().await.unwrap();
    assert_eq!(
        body["verification_uri"],
        "https://lorebay.test/sign-in/code"
    );
    let address = Url::parse(body["verification_uri_complete"].as_str().unwrap()).unwrap();
    assert_eq!(
        address.origin().ascii_serialization(),
        "https://lorebay.test"
    );
    let pairs: Vec<_> = address.query_pairs().collect();
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].0, "code");
    assert_eq!(pairs[0].1, body["user_code"].as_str().unwrap());
    assert_eq!(body["expires_in"], 600);
    assert_eq!(body["interval"], 5);
    let code = body["user_code"].as_str().unwrap();
    assert_eq!(code.len(), 9);
    assert_eq!(&code[4..5], "-");
    assert!(
        code.bytes()
            .filter(|byte| *byte != b'-')
            .all(|byte| b"BCDFGHJKLMNPQRSTVWXZ".contains(&byte))
    );
    assert!(body["device_code"].as_str().unwrap().len() >= 43);
    let person = create_password_session_ok(&server, DEVICE_A).await;
    let response = read(&server, &code.replace('-', "").to_lowercase(), &person).await;
    assert_eq!(response.status(), StatusCode::OK);
    let details = response.json::<Value>().await.unwrap();
    assert_eq!(details["user_code"], code);
    assert_eq!(details["device_name"], UNNAMED_DEVICE);
    let namespaces = details["namespaces"].as_array().unwrap();
    assert_eq!(namespaces.len(), 2);
    assert_eq!(namespaces[0]["slug"], "alice");
    assert_eq!(namespaces[1]["slug"], "team");
    for namespace in namespaces {
        assert!(!namespace["id"].as_str().unwrap().is_empty());
        assert!(!namespace["name"].as_str().unwrap().is_empty());
    }
    let expires_at = details["expires_at"].as_str().unwrap();
    assert!(
        expires_at.ends_with('Z') && expires_at.contains('.'),
        "{expires_at}"
    );
    DateTime::parse_from_rfc3339(expires_at).unwrap();
    assert_ended_device_name(&server, &person, &body, UNNAMED_DEVICE).await;
    assert_device_name_limits(&server, &person).await;
    server.stop().await;
}

async fn assert_device_name_limits(server: &Server, person: &Value) {
    let request = |name| {
        server
            .client
            .post(format!("http://{}{}", server.address, oauth("/device")))
            .form(&[("client_id", CLI_CLIENT), ("device_name", name)])
            .send()
    };
    let limit = "é".repeat(100);
    let surrounded = format!(" {limit} ");
    for (name, expected) in [
        (surrounded.as_str(), limit.as_str()),
        ("   ", UNNAMED_DEVICE),
    ] {
        let codes: Value = request(name).await.unwrap().json().await.unwrap();
        let response = read(server, codes["user_code"].as_str().unwrap(), person).await;
        let details = response.json::<Value>().await.unwrap();
        assert_eq!(details["device_name"], expected);
        assert_ended_device_name(server, person, &codes, expected).await;
    }

    let database = server.open_database().await;
    let count = Query::select()
        .expr(Expr::col(Alias::new("id")).count())
        .from(Alias::new("device_sign_in_request"))
        .to_owned();
    let row_count = async || {
        let row = database.query_one(&count).await.unwrap().unwrap();
        row.try_get_by_index::<i64>(0).unwrap()
    };
    let before = row_count().await;
    let too_long = format!("{limit}é");
    assert_error(request(&too_long).await.unwrap(), "invalid_request").await;
    assert_eq!(row_count().await, before);
    database.close().await.unwrap();
}

async fn assert_ended_device_name(server: &Server, person: &Value, codes: &Value, expected: &str) {
    let confirmation = decide(server, codes, person, "confirm", Some("team")).await;
    assert_decision(confirmation, "confirm").await;
    let response = exchange(server, CLI_CLIENT, codes).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cli = response.json::<Value>().await.unwrap();
    let access = Some(token(&cli));
    assert_eq!(server.log_out(access).await.status(), StatusCode::OK);
    let response = server.log_out(access).await;
    let ended = assert_problem(response, StatusCode::UNAUTHORIZED, "cli_sign_in.ended").await;
    let detail = ended["detail"].as_str().unwrap();
    let expected = format!("This CLI's sign-in ended: {expected} was signed out.");
    assert!(detail.starts_with(&expected));
}

#[tokio::test]
async fn device_flow_refuses_registered_agent_client() {
    let server = Server::start().await;
    let client = server.register_client("Device client").await;
    assert_error(
        device_request(&server, &client, None).await,
        "unauthorized_client",
    )
    .await;

    let codes = codes(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    assert_decision(
        decide(&server, &codes, &browser, "confirm", Some("team")).await,
        "confirm",
    )
    .await;
    assert_error(
        exchange(&server, &client, &codes).await,
        "unauthorized_client",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn request_device_code_fails_when_rate_limit_is_exceeded() {
    let configure = |config: &mut Value| {
        config["sign_in"]["advanced"]["device"]["starts_per_minute"] = json!(1);
    };
    let server = Server::configured(configure).await;
    assert_eq!(
        device_request(&server, CLI_CLIENT, None).await.status(),
        StatusCode::OK
    );
    let response = device_request(&server, CLI_CLIENT, None).await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.headers().contains_key("retry-after"));
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"],
        "slow_down"
    );
    let response = server
        .public_from(Method::POST, &oauth("/device"), SECOND_LOOPBACK)
        .form(&[("client_id", CLI_CLIENT)])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.json::<Value>().await.unwrap()["device_code"].is_string());
    let directory = server.stop().await;
    let persistent = directory.database_url().is_some();
    let server = Server::restart_configured(directory, configure).await;
    let response = device_request(&server, CLI_CLIENT, None).await;
    if persistent {
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(response.headers().contains_key("retry-after"));
        assert_eq!(
            response.json::<Value>().await.unwrap()["error"],
            "slow_down"
        );
    } else {
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.json::<Value>().await.unwrap()["device_code"].is_string());
    }
    server.stop().await;
}

#[tokio::test]
async fn approve_device_request_issues_cli_tokens_on_internal_route() {
    let server = Server::configured_with_users(
        &[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["release"]["personal_spaces"] = json!(true),
    )
    .await;
    let codes = codes(&server).await;
    let person = create_password_session_ok(&server, DEVICE_A).await;
    assert_problem(
        decide(&server, &codes, &person, "confirm", Some("bob")).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_decision(
        decide(&server, &codes, &person, "confirm", Some("alice")).await,
        "confirm",
    )
    .await;

    let response = exchange(&server, CLI_CLIENT, &codes).await;
    assert_eq!(response.status(), StatusCode::OK);
    let personal: Value = response.json().await.unwrap();
    assert_eq!(personal["namespace"], "alice");
    assert_problem(
        server
            .json(
                Method::GET,
                &api("/namespaces/team/spaces"),
                Value::Null,
                Some(token(&personal)),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

/// Org `team` renamed to `acme`, a signed-in person, a device request and the org's ID.
async fn renamed_org() -> (Server, Value, Value, String) {
    let directory = Server::start().await.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["org"]["slug"] = json!("acme");
    })
    .await;
    let person = create_password_session_ok(&server, DEVICE_A).await;
    let device = codes(&server).await;
    let details = read(&server, device["user_code"].as_str().unwrap(), &person)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let namespaces = details["namespaces"].as_array().unwrap();
    let org = namespaces.iter().find(|item| item["slug"] == "acme");
    let id = org.unwrap()["id"].as_str().unwrap().to_owned();
    (server, person, device, id)
}

#[tokio::test]
async fn approve_device_request_accepts_namespace_id_and_former_slug() {
    let (server, person, first, id) = renamed_org().await;
    for (device, namespace) in [(first, id.as_str()), (codes(&server).await, "team")] {
        let response = decide(&server, &device, &person, "confirm", Some(namespace)).await;
        assert_decision(response, "confirm").await;
        let cli: Value = exchange(&server, CLI_CLIENT, &device)
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(cli["namespace"], "acme");
        assert_eq!(cli["namespace_id"], id.as_str());
    }
    server.stop().await;
}

#[tokio::test]
async fn exchange_device_code_fails_when_person_declined() {
    let server = Server::start().await;
    let codes = codes(&server).await;
    let person = create_password_session_ok(&server, DEVICE_A).await;
    assert_decision(
        decide(&server, &codes, &person, "decline", None).await,
        "decline",
    )
    .await;
    assert_problem(
        decide(&server, &codes, &person, "confirm", Some("team")).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_error(exchange(&server, CLI_CLIENT, &codes).await, "access_denied").await;
    server.stop().await;
}

#[tokio::test]
async fn exchange_device_code_fails_when_request_is_expired() {
    let server = Server::start().await;
    let codes = codes(&server).await;
    server
        .expire_oauth_credential("device_sign_in_request", "expires_at")
        .await;
    assert_error(exchange(&server, CLI_CLIENT, &codes).await, "expired_token").await;
    let person = create_password_session_ok(&server, DEVICE_A).await;
    assert_problem(
        read(&server, codes["user_code"].as_str().unwrap(), &person).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_problem(
        decide(&server, &codes, &person, "confirm", Some("team")).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn exchange_device_code_fails_with_slow_down_when_polled_too_fast() {
    let server = Server::configured(|config| {
        config["sign_in"]["advanced"]["device"]["code"] = json!("1h");
        config["sign_in"]["advanced"]["device"]["poll"] = json!("1m");
    })
    .await;
    let codes = codes(&server).await;
    assert_error(
        exchange(&server, CLI_CLIENT, &codes).await,
        "authorization_pending",
    )
    .await;
    assert_error(exchange(&server, CLI_CLIENT, &codes).await, "slow_down").await;
    let database = server.open_database().await;
    let row = database
        .query_one(
            Query::select()
                .column(Alias::new("poll_interval_seconds"))
                .from(Alias::new("device_sign_in_request")),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get::<i64>("", "poll_interval_seconds").unwrap(), 65);
    database.close().await.unwrap();
    server.stop().await;
}

#[tokio::test]
async fn read_device_request_fails_when_caller_is_agent() {
    let server = Server::start().await;
    let agent = server.authorize_agent("Device agent").await;
    let codes = codes(&server).await;
    let response = read(&server, codes["user_code"].as_str().unwrap(), &agent.tokens).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        response.json::<Value>().await.unwrap()["code"],
        "caller.browser_only"
    );
    let response = decide(&server, &codes, &agent.tokens, "confirm", Some("team")).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        response.json::<Value>().await.unwrap()["code"],
        "caller.browser_only"
    );
    server.stop().await;
}

async fn device_request(server: &Server, client: &str, host: Option<&str>) -> Response {
    let request = server
        .client
        .post(format!("http://{}{}", server.address, oauth("/device")))
        .form(&[("client_id", client)]);
    let request = match host {
        Some(host) => request.header("host", host),
        None => request,
    };
    request.send().await.unwrap()
}

pub(crate) async fn codes(server: &Server) -> Value {
    let response = device_request(server, CLI_CLIENT, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    response.json().await.unwrap()
}

pub(crate) async fn exchange(server: &Server, client: &str, codes: &Value) -> Response {
    server
        .token_request(&[
            ("grant_type", DEVICE_GRANT),
            ("client_id", client),
            ("device_code", codes["device_code"].as_str().unwrap()),
        ])
        .await
}

async fn read(server: &Server, user_code: &str, tokens: &Value) -> Response {
    read_from(server, "127.0.0.1", user_code, tokens).await
}

async fn read_from(server: &Server, address: &str, user_code: &str, tokens: &Value) -> Response {
    server
        .internal(Method::GET, &read_path(user_code), address)
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

pub(crate) async fn decide(
    server: &Server,
    codes: &Value,
    tokens: &Value,
    decision: &str,
    namespace: Option<&str>,
) -> Response {
    decide_from(server, "127.0.0.1", (codes, tokens), (decision, namespace)).await
}

async fn decide_from(
    server: &Server,
    address: &str,
    (codes, tokens): (&Value, &Value),
    (decision, namespace): (&str, Option<&str>),
) -> Response {
    let mut input = json!({"decision": decision});
    if let Some(namespace) = namespace {
        input["namespace"] = json!(namespace);
    }
    server
        .internal(
            Method::POST,
            &decision_path(codes["user_code"].as_str().unwrap()),
            address,
        )
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&input)
        .send()
        .await
        .unwrap()
}

async fn assert_error(response: Response, expected: &str) {
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.json::<Value>().await.unwrap()["error"], expected);
}

fn token(tokens: &Value) -> &str {
    tokens["access_token"].as_str().unwrap()
}

async fn assert_decision(response: Response, expected_decision: &str) {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"outcome": "done", "decision": expected_decision})
    );
}

#[tokio::test]
async fn exchange_codes_fails_when_person_was_removed_from_users_file() {
    let server = Server::start().await;
    let person = create_password_session_ok(&server, DEVICE_A).await;
    let agent_client = server.register_client("Pending agent").await;
    let agent_code = server.approve_code(&agent_client).await;
    let device = codes(&server).await;
    assert_decision(
        decide(&server, &device, &person, "confirm", Some("team")).await,
        "confirm",
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("survivor", TEST_PASSWORD)]).await;
    assert_error(
        server.exchange_code(&agent_client, &agent_code).await,
        "invalid_grant",
    )
    .await;
    assert_error(
        exchange(&server, CLI_CLIENT, &device).await,
        "invalid_grant",
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    assert_error(
        server.exchange_code(&agent_client, &agent_code).await,
        "invalid_grant",
    )
    .await;
    assert_error(
        exchange(&server, CLI_CLIENT, &device).await,
        "invalid_grant",
    )
    .await;
    server.stop().await;
}
