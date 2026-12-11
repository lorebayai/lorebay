use std::collections::HashMap;
use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use url::{Url, form_urlencoded};

use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, PKCE_VERIFIER, REDIRECT_URI as TOKEN_REDIRECT_URI, Server,
    TEST_PASSWORD, TEST_USERNAME, agent_path, api, assert_problem, assert_taken,
    create_password_session_ok, decode_claims, list, mcp_call, mcp_path, oauth, password_session,
    request, two_people,
};

const AGENT_NAME: &str = "Build agent";
const REDIRECT_URI: &str = "http://127.0.0.1:46137/callback?tenant=example";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const STATE: &str = "state + /?&=%# unchanged";

fn decision_path() -> String {
    api("/authorization-decision")
}

#[tokio::test]
async fn get_sign_in_request_returns_tool_person_and_tenant() {
    let server = Server::start().await;
    let input = registered_request(&server).await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let cli = server.tokens().await;
    let tenant = read_namespace(&server, &cli, "team").await;
    let people = list(&server, &cli, &api("/namespaces/team/people")).await;
    let person = people
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == TEST_USERNAME)
        .unwrap();
    let response = read_request(&server, input.clone(), Some(&session)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let mut public_url = response.url().clone();
    public_url.set_port(Some(server.address.port())).unwrap();
    public_url.set_path(&api("/me/sign-in-requests/authorize"));
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(
        body,
        json!({
            "kind": "first_sign_in", "tool": {"name": "Example client", "vendor": {
                "name": "Example client", "strength": "self_described"}},
            "person": {"id": person["id"], "name": TEST_USERNAME},
            "tenant": {"id": tenant["id"], "slug": "team", "name": "Team"},
            "read_only": false, "posts": false, "posts_set_by": null
        })
    );
    assert_problem(
        server
            .client
            .get(public_url)
            .bearer_auth(session["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap(),
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_consent_unreleased(server, input, session).await;
}

#[tokio::test]
async fn get_sign_in_request_fails_when_caller_is_not_signed_in() {
    let server = Server::start().await;
    let input = registered_request(&server).await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    assert_eq!(
        server
            .internal(Method::DELETE, "/v1/sign-in", "127.0.0.1")
            .bearer_auth(session["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    for token in [None, Some(&session)] {
        for response in [
            read_request(&server, input.clone(), token).await,
            decision(
                &server,
                "team",
                json!({"request": input, "decision": "connect", "posts": false}),
                token,
            )
            .await,
        ] {
            assert_problem(
                response,
                StatusCode::UNAUTHORIZED,
                if token.is_some() {
                    "session.ended"
                } else {
                    "auth.unauthorized"
                },
            )
            .await;
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn get_sign_in_request_fails_when_redirect_uri_is_not_registered() {
    let server = Server::start().await;
    let input = registered_request(&server).await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    assert_eq!(
        read_request(&server, input.clone(), Some(&tokens))
            .await
            .status(),
        StatusCode::OK
    );
    for redirect in [
        "https://untrusted.invalid/callback",
        "http://127.0.0.1:46138/other?tenant=example",
        "http://127.0.0.1:46138/other/../callback?tenant=example",
        "http://127.1:46138/callback?tenant=example",
        "http://[::1]:46138/callback?tenant=example",
        "https://127.0.0.1:46138/callback?tenant=example",
        "http://127.0.0.1:46137/callback?tenant=example&extra=1",
        "http://127.0.0.1:46137/callback?tenant=%65xample",
    ] {
        let mut input = input.clone();
        input["redirect_uri"] = json!(redirect);
        assert_rejected_by_both(&server, input, &tokens, "redirect_uri").await;
    }
    for (registered, requested) in [
        (
            "http://localhost:46137/callback",
            "http://localhost:46138/callback",
        ),
        (
            "https://127.0.0.1:46137/callback",
            "https://127.0.0.1:46138/callback",
        ),
    ] {
        let response = server
            .json(
                Method::POST,
                &oauth("/register"),
                json!({"client_name": "Exact client", "redirect_uris": [registered],
                "token_endpoint_auth_method": "none"}),
                None,
            )
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let client = response.json::<Value>().await.unwrap();
        let input =
            authorization_request(client["client_id"].as_str().unwrap(), requested, &server);
        assert_rejected_by_both(&server, input, &tokens, "redirect_uri").await;
    }
    server.stop().await;
}

#[tokio::test]
async fn get_sign_in_request_fails_when_unused_client_was_removed() {
    let server =
        Server::configured(|config| config["credential_cleanup_interval_seconds"] = json!(1)).await;
    let unused = server.register_client("Unused").await;
    let revoked = server.authorize_agent("Revoked").await;
    let pending = server.register_client("Pending").await;
    let person = create_password_session_ok(&server, DEVICE_A).await;
    let cli = server.tokens().await;
    let code = server
        .approve_code_for(&pending, None, cli["access_token"].as_str().unwrap(), None)
        .await;
    let response = server
        .json(
            Method::POST,
            &format!("{}/disconnect", agent_path("Revoked")),
            Value::Null,
            cli["access_token"].as_str(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let input = authorization_request(&unused, TOKEN_REDIRECT_URI, &server);
    assert_eq!(
        read_request(&server, input.clone(), Some(&person))
            .await
            .status(),
        StatusCode::OK
    );
    server
        .expire_oauth_credential("oauth_client", "created_at")
        .await;
    timeout(Duration::from_secs(15), async {
        while read_request(&server, input.clone(), Some(&person))
            .await
            .status()
            == StatusCode::OK
        {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_rejected_by_both(&server, input, &person, "client_id").await;
    for client in [&revoked.client_id, &pending] {
        let input = authorization_request(client, TOKEN_REDIRECT_URI, &server);
        assert_eq!(
            read_request(&server, input, Some(&person)).await.status(),
            StatusCode::OK
        );
    }
    successful_tokens(server.exchange_code(&pending, &code).await).await;
    server.stop().await;
}

#[tokio::test]
async fn create_sign_in_returns_redirect_with_code_when_loopback_port_differs() {
    let server = Server::start().await;
    let person = create_password_session_ok(&server, DEVICE_A).await;
    for (registered, requested) in [
        (
            REDIRECT_URI,
            "http://127.0.0.1:46138/callback?tenant=example",
        ),
        (
            "http://[::1]:46137/callback?tenant=example",
            "http://[::1]:46138/callback?tenant=example",
        ),
        (
            "http://127.0.0.1/callback",
            "http://127.0.0.1:46139/callback",
        ),
        (
            "http://[0:0:0:0:0:0:0:1]:46137/callback",
            "http://[0:0:0:0:0:0:0:1]:46138/callback",
        ),
    ] {
        let response = server
            .json(
                Method::POST,
                &oauth("/register"),
                json!({"client_name": requested, "redirect_uris": [registered],
                "token_endpoint_auth_method": "none"}),
                None,
            )
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let client = response.json::<Value>().await.unwrap();
        let client = client["client_id"].as_str().unwrap();
        let mut input = authorization_request(client, requested, &server);
        assert_eq!(
            read_request(&server, input.clone(), Some(&person))
                .await
                .status(),
            StatusCode::OK
        );
        input["decision"] = json!("connect");
        input["posts"] = json!(false);
        let query = decide(&server, Some("team"), input, &person).await;
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", query["code"].as_str()),
            ("redirect_uri", registered),
            ("code_verifier", PKCE_VERIFIER),
        ];
        let response = server.token_request(&form).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            response.json::<Value>().await.unwrap()["error"],
            "invalid_grant"
        );
        form[3].1 = requested;
        successful_tokens(server.token_request(&form).await).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn get_sign_in_request_fails_when_code_challenge_is_missing() {
    let server = Server::start().await;
    let input = registered_request(&server).await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    for (field, value) in [
        ("code_challenge", Value::Null),
        ("code_challenge", json!("too-short")),
        ("code_challenge_method", json!("plain")),
        ("code_challenge_method", Value::Null),
        ("response_type", json!("token")),
        ("resource", json!("https://untrusted.invalid/mcp")),
    ] {
        let mut input = input.clone();
        input[field] = value;
        assert_rejected_by_both(&server, input, &tokens, field).await;
    }
    let mut missing_resource = input.clone();
    missing_resource.as_object_mut().unwrap().remove("resource");
    assert_rejected_by_both_code(
        &server,
        missing_resource,
        &tokens,
        "resource",
        "invalid_target",
    )
    .await;
    for resource in [
        Value::Null,
        json!(server.api_base()),
        json!(format!("http://{}{}/", server.address, mcp_path())),
        json!(format!("{}/nobody", server.mcp_resource)),
        json!(server.mcp_resource),
    ] {
        let mut invalid = input.clone();
        invalid["resource"] = resource;
        assert_rejected_by_both_code(&server, invalid, &tokens, "resource", "invalid_target").await;
    }
    let mut missing = input;
    missing.as_object_mut().unwrap().remove("code_challenge");
    assert_rejected_by_both(&server, missing, &tokens, "code_challenge").await;
    server.stop().await;
}

#[tokio::test]
async fn get_sign_in_request_fails_when_client_is_unknown() {
    let server = Server::start().await;
    let mut input = registered_request(&server).await;
    input["client_id"] = json!("unknown-client");
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    assert_rejected_by_both(&server, input, &tokens, "client_id").await;
    server.stop().await;
}

#[tokio::test]
async fn create_sign_in_returns_redirect_with_code_when_person_connects() {
    let server = Server::configured(|config| {
        config["bases"]["web"] = json!("https://lorebay.test:8443/");
    })
    .await;
    let mut input = registered_request(&server).await;
    input["resource"] = json!(format!("https://lorebay.test:8443{}", mcp_path()));
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let cli = server.tokens().await;
    let body = json!({"request": input, "decision": "connect", "posts": true});
    for (namespace, consent) in [(TEST_USERNAME, body.clone()), ("unknown", json!({}))] {
        let response = decision(&server, namespace, consent, Some(&session)).await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    assert!(server.agent_names(&cli).await.is_empty());
    assert_invalid(
        decision(
            &server,
            "team",
            json!({"request": input, "decision": "connect"}),
            Some(&session),
        )
        .await,
        "posts",
    )
    .await;
    assert_problem(
        server
            .json(
                Method::POST,
                &api("/namespaces/team/sign-ins"),
                body,
                session["access_token"].as_str(),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    input["decision"] = json!("connect");
    input["posts"] = json!(true);
    let query = decide(&server, Some("team"), input.clone(), &session).await;
    assert_eq!(query["tenant"], "example");
    assert_eq!(query["state"], STATE);
    assert!(!query.contains_key("error"));
    successful_tokens(
        server
            .token_request(&[
                ("grant_type", "authorization_code"),
                ("client_id", input["client_id"].as_str().unwrap()),
                ("code", &query["code"]),
                ("redirect_uri", REDIRECT_URI),
                ("code_verifier", PKCE_VERIFIER),
            ])
            .await,
    )
    .await;
    assert_eq!(server.agent_names(&cli).await, ["Example client"]);
    server.stop().await;
}

#[tokio::test]
async fn create_sign_in_uses_truncated_client_name_when_name_exceeds_agent_limit() {
    let server = Server::start().await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let person = server.tokens().await;
    let mut names = Vec::new();
    for (client_name, agent_name) in [
        ("c".repeat(101), "c".repeat(100)),
        (format!(" {}  ", "é".repeat(101)), "é".repeat(100)),
        (format!("{}a", " ".repeat(100)), "a".to_owned()),
    ] {
        let client = server.register_client(&client_name).await;
        let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, &server);
        let response = read_request(&server, input.clone(), Some(&session)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.json::<Value>().await.unwrap()["tool"]["name"],
            client_name
        );
        input["decision"] = json!("connect");
        input["posts"] = json!(false);
        let code = decide(&server, Some("team"), input, &session).await["code"].clone();
        successful_tokens(server.exchange_code(&client, &code).await).await;
        names.push(agent_name);
        names.sort();
        assert_eq!(server.agent_names(&person).await, names);
    }
    server.stop().await;
}

#[tokio::test]
async fn decide_authorization_fails_when_agent_name_is_dot_segment() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    for name in [".", ".."] {
        let client = server.register_client(name).await;
        let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, &server);
        input["decision"] = json!("approve");
        assert_invalid(
            operation(&server, &decision_path(), input.clone(), Some(&tokens)).await,
            "agent_name",
        )
        .await;
        input["agent_name"] = json!(name);
        assert_invalid(
            operation(&server, &decision_path(), input.clone(), Some(&tokens)).await,
            "agent_name",
        )
        .await;
        input["agent_name"] = json!(format!("Build {name}"));
        let query = decide(&server, None, input, &tokens).await;
        assert_eq!(
            server.exchange_code(&client, &query["code"]).await.status(),
            StatusCode::OK
        );
    }
    assert_eq!(server.agent_names(&tokens).await, ["Build .", "Build .."]);
    server.stop().await;
}

#[tokio::test]
async fn decide_authorization_fails_when_agent_name_is_too_long() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let long_client = server.register_client(&"c".repeat(101)).await;
    let request = authorization_request(&long_client, TOKEN_REDIRECT_URI, &server);
    let mut typed_too_long = request.clone();
    typed_too_long["decision"] = json!("approve");
    typed_too_long["agent_name"] = json!("x".repeat(101));
    assert_too_long(operation(&server, &decision_path(), typed_too_long, Some(&person)).await)
        .await;
    assert_eq!(server.agent_names(&person).await, Vec::<String>::new());

    let short_name = "Short agent";
    let mut shortened = request;
    shortened["decision"] = json!("approve");
    shortened["agent_name"] = json!(short_name);
    let code = decide(&server, None, shortened, &person).await["code"].clone();
    let existing = successful_tokens(server.exchange_code(&long_client, &code).await).await;
    assert_eq!(server.agent_names(&person).await, vec![short_name]);

    let legacy_name = "\u{4e2d}".repeat(101);
    server
        .set_agent_sign_in_name(short_name, &legacy_name)
        .await;
    let mut replace_too_long = authorization_request(&long_client, TOKEN_REDIRECT_URI, &server);
    replace_too_long["decision"] = json!("approve");
    replace_too_long["replace_existing"] = json!(true);
    replace_too_long["agent_name"] = json!(legacy_name);
    assert_too_long(operation(&server, &decision_path(), replace_too_long, Some(&person)).await)
        .await;
    assert_eq!(server.agent_names(&person).await, vec![legacy_name.clone()]);
    successful_tokens(
        server
            .refresh_oauth(&long_client, existing["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;

    let multibyte_100 = "\u{4e2d}".repeat(100);
    let mut exact = authorization_request(&long_client, TOKEN_REDIRECT_URI, &server);
    exact["decision"] = json!("approve");
    exact["agent_name"] = json!(multibyte_100);
    let code = decide(&server, None, exact, &person).await["code"].clone();
    successful_tokens(server.exchange_code(&long_client, &code).await).await;
    assert_eq!(
        server.agent_names(&person).await,
        vec![multibyte_100, legacy_name]
    );
    server.stop().await;
}

#[tokio::test]
async fn create_sign_in_returns_access_denied_redirect_when_person_cancels() {
    let server = Server::configured(|config| {
        config["bases"]["web"] = json!("https://lorebay.test:8443/");
    })
    .await;
    let mut input = registered_request(&server).await;
    input["resource"] = json!(format!("https://lorebay.test:8443{}", mcp_path()));
    input["decision"] = json!("cancel");
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let query = decide(&server, Some("team"), input.clone(), &session).await;
    assert_eq!(query["error"], "access_denied");
    assert_eq!(query["state"], STATE);
    assert!(!query.contains_key("code"));
    input.as_object_mut().unwrap().remove("state");
    assert!(
        !decide(&server, Some("team"), input, &session)
            .await
            .contains_key("state")
    );
    assert!(server.agent_names(&server.tokens().await).await.is_empty());
    server.stop().await;
}

#[tokio::test]
async fn create_sign_in_fails_when_client_is_cli() {
    let server = Server::start().await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    for redirect in [
        "http://127.0.0.1:45123/callback",
        "http://localhost:54123/other",
        "http://[::1]:63123/callback",
    ] {
        let mut input = authorization_request("lorebay-cli", redirect, &server);
        assert_rejected_by_both_code(
            &server,
            input.clone(),
            &tokens,
            "client_id",
            "unauthorized_client",
        )
        .await;
        input["agent_name"] = json!("Build agent");
        assert_rejected_by_both_code(
            &server,
            input.clone(),
            &tokens,
            "client_id",
            "unauthorized_client",
        )
        .await;
        input.as_object_mut().unwrap().remove("resource");
        assert_rejected_by_both_code(&server, input, &tokens, "client_id", "unauthorized_client")
            .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn get_authorization_page_returns_page_without_external_scripts() {
    for (web_path, api_path) in [
        ("", None),
        ("/web", None),
        ("", Some("/v2")),
        ("/web", Some("/v2/nested/")),
        ("", Some("/v2/%22%3Cscript%3E")),
    ] {
        let server = Server::configured(|config| {
            let origin = Url::parse(config["bases"]["web"].as_str().unwrap())
                .unwrap()
                .origin()
                .ascii_serialization();
            config["bases"]["web"] = json!(format!("{origin}{web_path}"));
            if let Some(api_path) = api_path {
                config["bases"]["api"] = json!(format!("{origin}{api_path}"));
            }
        })
        .await;
        server
            .consent_page(
                &format!("{web_path}/oauth/authorize?client_id=untrusted%3Cscript%3E"),
                api_path.unwrap_or("/api").trim_end_matches('/'),
            )
            .await;
        server.stop().await;
    }
}

#[tokio::test]
async fn decide_authorization_fails_when_agent_name_is_taken() {
    let server = Server::start().await;
    let old = server.authorize_agent(AGENT_NAME).await;
    let client = server.register_client(AGENT_NAME).await;
    let person = server.tokens().await;
    for client in [&client, &old.client_id] {
        let mut input = authorization_request(client, TOKEN_REDIRECT_URI, &server);
        input["decision"] = json!("approve");
        assert_taken(operation(&server, &decision_path(), input.clone(), Some(&person)).await)
            .await;
        let mut explicit = input;
        explicit["agent_name"] = json!(AGENT_NAME);
        explicit["replace_existing"] = json!(false);
        assert_taken(operation(&server, &decision_path(), explicit, Some(&person)).await).await;
    }
    let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, &server);
    input["decision"] = json!("approve");
    input["agent_name"] = json!("Another agent");
    let code = decide(&server, None, input, &person).await["code"].clone();
    successful_tokens(server.exchange_code(&client, &code).await).await;
    successful_tokens(
        server
            .refresh_oauth(
                &old.client_id,
                old.tokens["refresh_token"].as_str().unwrap(),
            )
            .await,
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn decide_authorization_compares_agent_names_exactly_for_each_person() {
    let server = Server::restart_with_users(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
    )
    .await;
    let old = server.authorize_agent(AGENT_NAME).await;
    let client = server.register_client(AGENT_NAME).await;
    let person = server.tokens().await;
    for name in ["build agent", "Build agent "] {
        let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, &server);
        input["decision"] = json!("approve");
        input["agent_name"] = json!(name);
        let code = decide(&server, None, input, &person).await["code"].clone();
        successful_tokens(server.exchange_code(&client, &code).await).await;
    }
    let response = server.log_in("bob", TEST_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bob = response.json::<Value>().await.unwrap();
    let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, &server);
    input["decision"] = json!("approve");
    input["replace_existing"] = json!(true);
    let code = decide(&server, None, input, &bob).await["code"].clone();
    let tokens = successful_tokens(server.exchange_code(&client, &code).await).await;
    successful_tokens(
        server
            .refresh_oauth(&client, tokens["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    successful_tokens(
        server
            .refresh_oauth(
                &old.client_id,
                old.tokens["refresh_token"].as_str().unwrap(),
            )
            .await,
    )
    .await;
    let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, &server);
    input["decision"] = json!("approve");
    assert_taken(operation(&server, &decision_path(), input, Some(&person)).await).await;
    server.stop().await;
}

async fn registered_request(server: &Server) -> Value {
    let response = server
        .json(
            Method::POST,
            &oauth("/register"),
            json!({
                "client_name": "Example client", "redirect_uris": [REDIRECT_URI],
                "token_endpoint_auth_method": "none"
            }),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let client = response.json::<Value>().await.unwrap();
    authorization_request(client["client_id"].as_str().unwrap(), REDIRECT_URI, server)
}

fn authorization_request(client: &str, redirect: &str, server: &Server) -> Value {
    json!({"client_id": client, "redirect_uri": redirect, "response_type": "code",
        "code_challenge": CHALLENGE, "code_challenge_method": "S256", "state": STATE,
        "resource": format!("http://{}{}", server.address, mcp_path())})
}

async fn operation(server: &Server, path: &str, input: Value, tokens: Option<&Value>) -> Response {
    server
        .json(
            Method::POST,
            path,
            input,
            tokens.and_then(|tokens| tokens["access_token"].as_str()),
        )
        .await
}

async fn assert_rejected_by_both(server: &Server, input: Value, tokens: &Value, field: &str) {
    assert_rejected_by_both_expect(server, input, tokens, field, None).await;
}

async fn assert_rejected_by_both_code(
    server: &Server,
    input: Value,
    tokens: &Value,
    field: &str,
    code: &str,
) {
    assert_rejected_by_both_expect(server, input, tokens, field, Some(code)).await;
}

async fn assert_rejected_by_both_expect(
    server: &Server,
    input: Value,
    tokens: &Value,
    field: &str,
    code: Option<&str>,
) {
    assert_problem(
        read_request(server, input.clone(), Some(tokens)).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for decision_value in ["connect", "cancel"] {
        assert_invalid_code(
            decision(
                server,
                "team",
                json!({"request": input,
            "decision": decision_value, "posts": false}),
                Some(tokens),
            )
            .await,
            field,
            code,
        )
        .await;
    }
    assert!(server.agent_names(&server.tokens().await).await.is_empty());
}

async fn assert_invalid(response: Response, field: &str) {
    assert_invalid_code(response, field, None).await;
}

async fn assert_too_long(response: Response) {
    assert_invalid_code(response, "agent_name", Some("too_long")).await;
}

async fn assert_invalid_code(response: Response, field: &str, code: Option<&str>) {
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!response.headers().contains_key("location"));
    let problem = response.json::<Value>().await.unwrap();
    assert_eq!(problem["code"], "validation.failed");
    assert_eq!(problem["exit_code"], 2);
    assert_eq!(problem["errors"][0]["field"], field);
    if let Some(code) = code {
        assert_eq!(problem["errors"][0]["code"], code);
    }
    assert!(problem.get("redirect_url").is_none());
}

async fn decide(
    server: &Server,
    namespace: Option<&str>,
    mut input: Value,
    tokens: &Value,
) -> HashMap<String, String> {
    let expected = Url::parse(input["redirect_uri"].as_str().unwrap()).unwrap();
    let (response, status, field) = if let Some(namespace) = namespace {
        let decision_value = input.as_object_mut().unwrap().remove("decision").unwrap();
        let posts = input.as_object_mut().unwrap().remove("posts");
        let status = if decision_value == "connect" {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        };
        (
            decision(
                server,
                namespace,
                json!({"request": input, "decision": decision_value, "posts": posts}),
                Some(tokens),
            )
            .await,
            status,
            "redirect",
        )
    } else {
        (
            operation(server, &decision_path(), input, Some(tokens)).await,
            StatusCode::OK,
            "redirect_url",
        )
    };
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["outcome"], "done");
    let redirect = Url::parse(body[field].as_str().unwrap()).unwrap();
    assert_eq!(redirect.origin(), expected.origin());
    assert_eq!(redirect.path(), expected.path());
    let query: HashMap<_, _> = redirect
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    assert_eq!(query.len(), redirect.query_pairs().count());
    let metadata = server
        .get("/.well-known/oauth-authorization-server/api")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(query["iss"], metadata["issuer"].as_str().unwrap());
    query
}

async fn successful_tokens(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    let tokens = response.json::<Value>().await.unwrap();
    assert_eq!(tokens["token_type"], "Bearer");
    assert!(
        tokens["refresh_token"]
            .as_str()
            .is_some_and(|token| !token.is_empty())
    );
    assert!(
        tokens["access_token"]
            .as_str()
            .is_some_and(|token| !token.is_empty())
    );
    tokens
}

#[tokio::test]
async fn agent_token_binds_resource_tenant() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let org = read_namespace(&server, &alice, "team").await;
    let org_id = org["id"].as_str().unwrap().to_owned();
    assert_eq!(org["address"], format!("{}/team", server.public_url));
    assert_eq!(org["role"], "member");
    assert_permission_set(&org, &["read_tenant", "read_content", "write_content"]);
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let alice_token = session["access_token"].as_str().unwrap();
    let (client_a, mut a) = authorize_bound_agent(
        &server,
        "Agent A",
        alice_token,
        &format!("{}/team", server.mcp_resource),
        ("team", Some(&org_id)),
    )
    .await;
    let (client_b, mut b) = authorize_bound_agent(
        &server,
        "Agent B",
        alice_token,
        &format!("{}/{TEST_USERNAME}", server.mcp_resource),
        (TEST_USERNAME, None),
    )
    .await;
    let personal_id = read_namespace(&server, &b, TEST_USERNAME).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(personal_id, org_id);
    assert_agent_claims(&server, &b, &personal_id);
    assert_bound_org(&server, &a, "team", &org_id).await;
    assert_bound_personal(&server, &b, &personal_id).await;
    assert_bob_refused_alice_resource(&server, &client_a).await;
    a = refresh_bound_agent(&server, &client_a, &a, &org_id).await;
    assert_bound_org(&server, &a, "team", &org_id).await;
    b = refresh_bound_agent(&server, &client_b, &b, &personal_id).await;
    assert_bound_personal(&server, &b, &personal_id).await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["org"]["slug"] = json!("acme");
    })
    .await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let (_client_c, c) = authorize_bound_agent(
        &server,
        "Agent C",
        alice["access_token"].as_str().unwrap(),
        &format!("{}/team", server.mcp_resource),
        ("acme", Some(&org_id)),
    )
    .await;
    assert_bound_org(&server, &c, "acme", &org_id).await;
    assert_removed_alice_binding(server, (&client_a, &a), (&client_b, &b), &personal_id).await;
}

async fn assert_bob_refused_alice_resource(server: &Server, client: &str) {
    let response = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let bob = response.json::<Value>().await.unwrap();
    for choice in ["connect", "cancel"] {
        let mut input = authorization_request(client, TOKEN_REDIRECT_URI, server);
        input["resource"] = json!(format!("{}/{TEST_USERNAME}", server.mcp_resource));
        input["decision"] = json!(choice);
        assert_invalid_code(
            decision(
                server,
                "team",
                json!({"request": input, "decision": choice, "posts": false}),
                Some(&bob),
            )
            .await,
            "resource",
            Some("invalid_target"),
        )
        .await;
    }
}

async fn assert_removed_alice_binding(
    server: Server,
    agent_a: (&str, &Value),
    agent_b: (&str, &Value),
    personal_id: &str,
) {
    let (client_a, a) = agent_a;
    let (client_b, b) = agent_b;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("bob", TEST_PASSWORD)]).await;
    assert_problem(
        request(
            &server,
            a,
            Method::GET,
            &api("/namespaces/acme"),
            Value::Null,
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    let failed_refresh = server
        .refresh_oauth(client_a, a["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(failed_refresh.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        failed_refresh.json::<Value>().await.unwrap()["error"],
        "invalid_grant"
    );
    let b_after = refresh_bound_agent(&server, client_b, b, personal_id).await;
    assert_personal_only(&server, b, personal_id, "acme").await;
    assert_personal_only(&server, &b_after, personal_id, "acme").await;
    server.stop().await;
}

async fn read_namespace(server: &Server, tokens: &Value, slug: &str) -> Value {
    let response = request(
        server,
        tokens,
        Method::GET,
        &api(&format!("/namespaces/{slug}")),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json::<Value>().await.unwrap()
}

async fn authorize_bound_agent(
    server: &Server,
    name: &str,
    person_token: &str,
    resource: &str,
    target: (&str, Option<&str>),
) -> (String, Value) {
    let client = server.register_client(name).await;
    let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, server);
    input["resource"] = json!(resource);
    input["decision"] = json!("connect");
    input["posts"] = json!(false);
    let query = decide(
        server,
        Some(target.0),
        input,
        &json!({"access_token": person_token}),
    )
    .await;
    let tokens = successful_tokens(server.exchange_code(&client, &query["code"]).await).await;
    if let Some(expected_tenant) = target.1 {
        assert_agent_claims(server, &tokens, expected_tenant);
    }
    (client, tokens)
}

async fn refresh_bound_agent(
    server: &Server,
    client: &str,
    tokens: &Value,
    expected_tenant: &str,
) -> Value {
    let refreshed = successful_tokens(
        server
            .refresh_oauth(client, tokens["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    assert_agent_claims(server, &refreshed, expected_tenant);
    refreshed
}

fn assert_agent_claims(server: &Server, tokens: &Value, expected_tenant: &str) {
    let claims = decode_claims(tokens["access_token"].as_str().unwrap());
    assert_eq!(
        claims["aud"],
        json!([server.mcp_resource, server.api_issuer])
    );
    assert_eq!(claims["tenant_id"], expected_tenant);
}

async fn assert_bound_org(server: &Server, tokens: &Value, slug: &str, expected_id: &str) {
    let org = read_namespace(server, tokens, slug).await;
    assert_eq!(org["kind"], "org");
    assert_eq!(org["id"], expected_id);
    assert_eq!(org["slug"], slug);
    assert_eq!(org["name"], "Team");
    assert_eq!(
        org["address"],
        format!("{}/{slug}", server.public_url.trim_end_matches('/'))
    );
    assert_eq!(org["role"], "member");
    assert_permission_set(&org, &["read_tenant", "read_content", "write_content"]);
    assert_problem(
        request(
            server,
            tokens,
            Method::GET,
            &api(&format!("/namespaces/{TEST_USERNAME}")),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let mcp = mcp_call(
        server,
        "tools/list",
        NEWEST_VERSION,
        tokens["access_token"].as_str().unwrap(),
    )
    .await;
    assert_eq!(mcp.status(), StatusCode::OK);
    let body = mcp.json::<Value>().await.unwrap();
    assert!(body["result"]["tools"].as_array().is_some());
}

async fn assert_bound_personal(server: &Server, tokens: &Value, expected_id: &str) {
    assert_personal_only(server, tokens, expected_id, "team").await;
    let mcp = mcp_call(
        server,
        "tools/list",
        NEWEST_VERSION,
        tokens["access_token"].as_str().unwrap(),
    )
    .await;
    assert_eq!(mcp.status(), StatusCode::UNAUTHORIZED);
    assert!(
        mcp.headers()["www-authenticate"]
            .to_str()
            .unwrap()
            .contains("Bearer")
    );
}

async fn assert_personal_only(server: &Server, tokens: &Value, expected_id: &str, org_slug: &str) {
    let personal = read_namespace(server, tokens, TEST_USERNAME).await;
    assert_eq!(personal["kind"], "personal");
    assert_eq!(personal["id"], expected_id);
    assert_eq!(personal["slug"], TEST_USERNAME);
    assert!(personal["name"].is_string());
    assert_eq!(
        personal["address"],
        format!(
            "{}/{TEST_USERNAME}",
            server.public_url.trim_end_matches('/')
        )
    );
    assert_eq!(personal.get("role"), Some(&Value::Null));
    assert_permission_set(
        &personal,
        &[
            "read_tenant",
            "manage_agents",
            "read_content",
            "write_content",
        ],
    );
    assert_problem(
        request(
            server,
            tokens,
            Method::GET,
            &api(&format!("/namespaces/{org_slug}")),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

async fn read_request(server: &Server, input: Value, session: Option<&Value>) -> Response {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (key, value) in input.as_object().unwrap() {
        if let Some(value) = value.as_str() {
            query.append_pair(key, value);
        }
    }
    let path = format!("/v1/me/sign-in-requests/authorize?{}", query.finish());
    let mut request = server.internal(Method::GET, &path, "127.0.0.1");
    if let Some(token) = session.and_then(|session| session["access_token"].as_str()) {
        request = request.bearer_auth(token);
    }
    request.send().await.unwrap()
}

async fn decision(
    server: &Server,
    namespace: &str,
    body: Value,
    session: Option<&Value>,
) -> Response {
    let mut request = server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{namespace}/sign-ins"),
            "127.0.0.1",
        )
        .json(&body);
    if let Some(token) = session.and_then(|session| session["access_token"].as_str()) {
        request = request.bearer_auth(token);
    }
    request.send().await.unwrap()
}

async fn assert_consent_unreleased(server: Server, input: Value, session: Value) {
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["oauth"] = json!(false)
    })
    .await;
    for token in [session, json!({"access_token": "bad-token"})] {
        let expected = if token["access_token"] == "bad-token" {
            StatusCode::UNAUTHORIZED
        } else {
            StatusCode::NOT_IMPLEMENTED
        };
        let code = if expected == StatusCode::UNAUTHORIZED {
            "auth.unauthorized"
        } else {
            "server.feature_unsupported"
        };
        for response in [
            read_request(&server, input.clone(), Some(&token)).await,
            decision(
                &server,
                "team",
                json!({"request": input, "decision": "cancel"}),
                Some(&token),
            )
            .await,
        ] {
            assert_eq!(response.status(), expected);
            let problem = response.json::<Value>().await.unwrap();
            assert_eq!(problem["code"], code);
            if expected == StatusCode::NOT_IMPLEMENTED {
                assert_eq!(problem["exit_code"], 7);
            }
        }
    }
    server.stop().await;
}

pub(super) fn assert_permission_set(namespace: &Value, expected: &[&str]) {
    let mut actual: Vec<_> = namespace["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    let mut expected = expected.to_vec();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}
