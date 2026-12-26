use std::collections::HashSet;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::header::CONNECTION;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::accounts::authorization::read_request;
use crate::helpers::{
    DEVICE_A, SECOND_LOOPBACK, Server, TEST_TIMEOUT, create_password_session_ok, list_response,
    namespace_path, oauth,
};

// Past the size a registration takes at the default lengths.
const OVER_BODY_LIMIT: usize = 64_000;

#[tokio::test]
async fn get_authorization_server_metadata_returns_endpoints_under_bases() {
    let server = Server::configured(|config| {
        config["bases"]["web"] = json!("https://lorebay.test:8443/".to_owned());
        config.as_object_mut().unwrap().remove("web_process_url");
    })
    .await;
    let response = server
        .client
        .get(format!(
            "http://{}/.well-known/oauth-authorization-server/api",
            server.address
        ))
        .header("host", "untrusted.invalid")
        .header("forwarded", "host=untrusted.invalid;proto=http")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/json");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "issuer": "https://lorebay.test:8443/api",
            "authorization_endpoint": "https://lorebay.test:8443/oauth/authorize",
            "token_endpoint": format!("https://lorebay.test:8443{}", oauth("/token")),
            "registration_endpoint": format!("https://lorebay.test:8443{}", oauth("/register")),
            "device_authorization_endpoint": format!("https://lorebay.test:8443{}", oauth("/device")),
            "jwks_uri": "https://lorebay.test:8443/api/oauth/jwks",
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code", "refresh_token", "urn:ietf:params:oauth:grant-type:device_code", "urn:lorebay:params:oauth:grant-type:run-code"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none"],
            "authorization_response_iss_parameter_supported": true,
            "client_id_metadata_document_supported": true
        })
    );
    assert_eq!(
        server
            .get("/.well-known/oauth-authorization-server")
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_jwks_and_signed_token(&server).await;
    server.stop().await;
}

#[tokio::test]
async fn get_authorization_server_metadata_offers_no_client_documents_when_switched_off() {
    let server = Server::configured(|config| {
        config["identity"]["client_metadata_documents"] = json!(false);
    })
    .await;
    let response = server
        .get("/.well-known/oauth-authorization-server/api")
        .await;
    let metadata: Value = response.json().await.unwrap();
    assert_eq!(
        metadata["client_id_metadata_document_supported"],
        json!(false)
    );
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let input = json!({
        "client_id": "https://app.invalid/client.json",
        "redirect_uri": "https://app.invalid/callback",
        "response_type": "code",
        "code_challenge": "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
        "code_challenge_method": "S256",
    });
    let consent = read_request(&server, input, Some(&session)).await;
    assert_eq!(consent.status(), StatusCode::NOT_FOUND);
    server.stop().await;
}

async fn assert_jwks_and_signed_token(server: &Server) {
    let jwks = server.get(&oauth("/jwks")).await;
    assert_eq!(jwks.status(), StatusCode::OK);
    assert_eq!(jwks.headers()["content-type"], "application/json");
    let jwks: Value = jwks.json().await.unwrap();
    let keys = jwks["keys"].as_array().unwrap();
    assert_eq!(keys.len(), 1);
    let key = &keys[0];
    assert_eq!(key["kty"], "EC");
    assert_eq!(key["crv"], "P-256");
    assert_eq!(key["alg"], "ES256");
    assert_eq!(key["use"], "sig");
    assert!(key.get("d").is_none());
    let kid = key["kid"].as_str().unwrap();
    assert!(Uuid::parse_str(kid).is_ok());
    let tokens = server.tokens().await;
    let header: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(
                tokens["access_token"]
                    .as_str()
                    .unwrap()
                    .split('.')
                    .next()
                    .unwrap(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(header["alg"], "ES256");
    assert_eq!(header["kid"], kid);
}

#[tokio::test]
async fn get_protected_resource_metadata_names_authorization_server() {
    let server = Server::start().await;
    let mcp = server.mcp_path().await;
    let response = server
        .get(&format!("/.well-known/oauth-protected-resource{mcp}"))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/json");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "resource": format!("http://{}{mcp}", server.address),
            "authorization_servers": [format!("http://{}/api", server.address)],
            "bearer_methods_supported": ["header"]
        })
    );
    server.stop().await;
}

#[tokio::test]
async fn register_client_returns_client_id() {
    let server = Server::start().await;
    let mut identifiers = HashSet::new();
    for (name, redirect) in [
        ("Claude Code (lorebay)", "http://localhost:49644/callback"),
        ("Codex", "http://127.0.0.1:46137/callback"),
        ("Codex", "http://127.0.0.1:55433/callback/random/path"),
        ("IPv6 client", "http://[::1]:51434/any/path"),
        ("HTTPS client", "https://client.example/callback"),
    ] {
        let mut expected = registration(name, redirect);
        if name == "Claude Code (lorebay)" {
            expected["software_id"] = json!("claude-code");
            expected["software_version"] = json!("2.1.42");
            expected["software_statement"] = json!("eyJhbGciOiJFUzI1NiJ9.e30.sig");
            expected["posts"] = json!(true);
        }
        let response = register(&server, &expected).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["pragma"], "no-cache");
        let body = response.json::<Value>().await.unwrap();
        let client_id = body["client_id"].as_str().unwrap();
        assert_eq!(client_id.len(), 22);
        assert!(
            client_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        );
        assert!(identifiers.insert(client_id.to_owned()));
        expected["client_id"] = json!(client_id);
        assert_eq!(body, expected);
    }
    server.stop().await;
}

#[tokio::test]
async fn register_client_fails_when_redirect_uri_is_not_https_or_loopback() {
    let server = Server::start().await;
    for redirect in [
        "http://client.example/callback",
        "http://localhost.evil.invalid/callback",
        "http://192.0.2.1/callback",
        "ftp://localhost/callback",
        "not a URI",
        "https://client.example/callback#fragment",
        "https://user:password@client.example/callback",
    ] {
        let response = register(&server, &registration("Codex", redirect)).await;
        assert_error(
            response,
            StatusCode::BAD_REQUEST,
            "invalid_redirect_uri",
            "Redirect URIs must use HTTPS or HTTP on loopback, without credentials or fragments.",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn register_client_fails_when_client_asks_for_a_secret() {
    let server = Server::start().await;
    for method in [
        "client_secret_basic",
        "client_secret_post",
        "private_key_jwt",
    ] {
        let mut body = registration("Codex", "http://127.0.0.1:46137/callback");
        body["token_endpoint_auth_method"] = json!(method);
        assert_error(
            register(&server, &body).await,
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "Unsupported or invalid client metadata.",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn register_client_fails_when_client_name_is_too_long() {
    let server = Server::start().await;
    for name in ["x".repeat(257), "\u{e9}".repeat(129)] {
        let body = registration(&name, "http://127.0.0.1:46137/callback");
        assert_error(
            register(&server, &body).await,
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "Unsupported or invalid client metadata.",
        )
        .await;
    }
    let body = registration(&"\u{e9}".repeat(128), "http://127.0.0.1:46137/callback");
    assert_eq!(register(&server, &body).await.status(), StatusCode::CREATED);
    server.stop().await;
}

#[tokio::test]
async fn register_client_fails_when_registration_metadata_exceeds_limits() {
    let server = Server::start().await;
    let mut body = registration("Codex", "http://127.0.0.1:46137/callback");
    body["redirect_uris"] = json!(vec!["https://client.example/callback"; 5]);
    assert_error(
        register(&server, &body).await,
        StatusCode::BAD_REQUEST,
        "invalid_client_metadata",
        "Unsupported or invalid client metadata.",
    )
    .await;
    let prefix = "https://client.example/";
    body["redirect_uris"] = json!([format!("{prefix}{}", "x".repeat(2049 - prefix.len()))]);
    assert_error(
        register(&server, &body).await,
        StatusCode::BAD_REQUEST,
        "invalid_redirect_uri",
        "Redirect URIs must use HTTPS or HTTP on loopback, without credentials or fragments.",
    )
    .await;
    body = registration("Codex", "http://127.0.0.1:46137/callback");
    body["padding"] = json!("x".repeat(OVER_BODY_LIMIT));
    assert_error(
        register(&server, &body).await,
        StatusCode::PAYLOAD_TOO_LARGE,
        "invalid_client_metadata",
        "Expected a JSON client registration object.",
    )
    .await;
    for field in ["software_id", "software_version", "software_statement"] {
        let mut blank = registration("Codex", "http://127.0.0.1:46137/callback");
        blank[field] = json!("   ");
        assert_error(
            register(&server, &blank).await,
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "Unsupported or invalid client metadata.",
        )
        .await;
    }
    body.as_object_mut().unwrap().remove("padding");
    body["client_name"] = json!("x".repeat(256));
    body["redirect_uris"] = json!(
        (0..4)
            .map(|_| format!("{prefix}{}", "x".repeat(2048 - prefix.len())))
            .collect::<Vec<_>>()
    );
    assert_eq!(register(&server, &body).await.status(), StatusCode::CREATED);
    server.stop().await;
}

#[tokio::test]
async fn register_client_fails_when_rate_limit_is_exceeded() {
    let server = Server::configured(|config| {
        config["sign_in"]["advanced"]["registration"]["per_hour"] = json!(1);
    })
    .await;
    let body = registration("Codex", "http://127.0.0.1:46137/callback");
    assert_eq!(register(&server, &body).await.status(), StatusCode::CREATED);
    let response = server
        .client
        .post(format!("http://{}{}", server.address, oauth("/register")))
        .header("x-forwarded-for", "192.0.2.1")
        .header("forwarded", "for=192.0.2.2")
        .json(&body)
        .send()
        .await
        .unwrap();
    let retry_after: u64 = response.headers()["retry-after"]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=3_600).contains(&retry_after), "{retry_after}");
    let wait = match retry_after.div_ceil(60) {
        1 => "1 minute".to_owned(),
        minutes => format!("{minutes} minutes"),
    };
    assert_error(
        response,
        StatusCode::TOO_MANY_REQUESTS,
        "slow_down",
        &format!(
            "Too many clients were registered from this network address. Try again in {wait}."
        ),
    )
    .await;
    let response = server
        .public_from(Method::POST, &oauth("/register"), SECOND_LOOPBACK)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    assert!(response.json::<Value>().await.unwrap()["client_id"].is_string());
    server.stop().await;
}

#[tokio::test]
async fn register_client_succeeds_after_refused_requests() {
    let server = Server::configured(|config| {
        config["sign_in"]["advanced"]["registration"]["per_hour"] = json!(7);
    })
    .await;
    let mut oversized = registration("Codex", "http://127.0.0.1:46137/callback");
    oversized["padding"] = json!("x".repeat(OVER_BODY_LIMIT));
    let oversized_response = register(&server, &oversized).await;
    assert_eq!(oversized_response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        oversized_response
            .headers()
            .get(CONNECTION)
            .and_then(|value| value.to_str().ok()),
        Some("close")
    );
    let invalid = registration("Codex", "http://client.example/callback");
    for _ in 0..7 {
        assert_eq!(
            register(&server, &invalid).await.status(),
            StatusCode::BAD_REQUEST
        );
    }
    let body = registration("Codex", "http://127.0.0.1:46137/callback");
    assert_eq!(register(&server, &body).await.status(), StatusCode::CREATED);

    for request in [&invalid, &body] {
        let response = register(&server, request).await;
        assert!(response.headers().contains_key("retry-after"));
        assert_error(
            response,
            StatusCode::TOO_MANY_REQUESTS,
            "slow_down",
            "Too many invalid registrations came from this network address. Try again in 60 minutes.",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn register_client_refuses_address_over_limit_before_reading_body() {
    let server = Server::configured(|config| {
        config["sign_in"]["advanced"]["registration"]["per_hour"] = json!(1);
    })
    .await;
    let body = registration("Codex", "http://127.0.0.1:46137/callback");
    assert_eq!(register(&server, &body).await.status(), StatusCode::CREATED);
    let refused = register(&server, &body).await;
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(refused.headers().contains_key("retry-after"));

    // Never sent: only a server that reads none of it can answer 429.
    let head = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: 1024\r\nConnection: close\r\n\r\n",
        oauth("/register"),
        server.address
    );
    let mut stream = TcpStream::connect(server.address).await.unwrap();
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut answer = String::new();
    timeout(TEST_TIMEOUT, stream.read_to_string(&mut answer))
        .await
        .unwrap()
        .unwrap();

    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 429 "), "{head}");
    assert!(head.contains("\r\nretry-after: "), "{head}");
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap()["error"],
        "slow_down"
    );
    server.stop().await;
}

fn registration(name: &str, redirect: &str) -> Value {
    json!({
        "application_type": "native", "client_name": name,
        "grant_types": ["authorization_code", "refresh_token"],
        "redirect_uris": [redirect], "response_types": ["code"],
        "token_endpoint_auth_method": "none"
    })
}

async fn register(server: &Server, body: &Value) -> Response {
    server
        .client
        .post(format!("http://{}{}", server.address, oauth("/register")))
        .json(body)
        .send()
        .await
        .unwrap()
}

async fn assert_error(response: Response, status: StatusCode, error: &str, description: &str) {
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()["content-type"], "application/json");
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "error": error, "error_description": description
        })
    );
}

#[tokio::test]
async fn rotate_signing_key_command_reaches_running_server() {
    let server = Server::start().await;
    let initial = server.tokens().await;
    let old_refresh = initial["refresh_token"].as_str().unwrap().to_owned();

    let output = timeout(
        TEST_TIMEOUT,
        Command::new(env!("CARGO_BIN_EXE_lorebayd"))
            .arg("rotate-signing-key")
            .arg("--config")
            .arg(server.directory.path().join("server.json"))
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        output.status.success(),
        "rotate-signing-key failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Replaced the signing key."), "{stdout}");

    timeout(Duration::from_secs(10), async {
        loop {
            let jwks = server.get(&oauth("/jwks")).await;
            assert_eq!(jwks.status(), StatusCode::OK);
            let body: Value = jwks.json().await.unwrap();
            if body["keys"].as_array().is_some_and(|keys| keys.len() == 2) {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();

    assert_eq!(
        list_response(&namespace_path("/people"), &server, &initial, &[])
            .await
            .status(),
        StatusCode::OK
    );
    let refreshed = server.refresh_oauth("lorebay-cli", &old_refresh).await;
    assert_eq!(refreshed.status(), StatusCode::OK);
    server.stop().await;
}
