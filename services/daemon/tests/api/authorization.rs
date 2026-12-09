use std::collections::{HashMap, HashSet};
use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use url::Url;

use crate::helpers::{
    NEWEST_VERSION, PKCE_VERIFIER, REDIRECT_URI as TOKEN_REDIRECT_URI, Server, TEST_PASSWORD,
    TEST_USERNAME, agent_path, api, assert_problem, assert_taken, decode_claims, login, mcp_call,
    mcp_path, oauth, request, two_people,
};

const AGENT_NAME: &str = "Build agent";
const REDIRECT_URI: &str = "http://127.0.0.1:46137/callback?tenant=example";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const STATE: &str = "state + /?&=%# unchanged";

fn read_path() -> String {
    api("/authorization-request")
}

fn decision_path() -> String {
    api("/authorization-decision")
}

#[tokio::test]
async fn read_authorization_request_returns_client_and_default_agent_name() {
    let server = Server::start().await;
    let input = registered_request(&server).await;
    let tokens = server.tokens().await;
    for resource in [input["resource"].clone()] {
        let mut input = input.clone();
        input["resource"] = resource;
        let response = operation(&server, &read_path(), input, Some(&tokens)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({
                "client_name": "Example client",
                "redirect_host": "127.0.0.1",
                "default_agent_name": "Example client"
            })
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn read_authorization_request_fails_when_caller_is_not_signed_in() {
    let server = Server::start().await;
    let mut input = registered_request(&server).await;
    input["decision"] = json!("approve");
    for path in [&read_path(), &decision_path()] {
        let response = operation(&server, path, input.clone(), None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(!response.headers().contains_key("location"));
        assert_eq!(
            response.json::<Value>().await.unwrap()["code"],
            "auth.unauthorized"
        );
    }
    let tokens = server.tokens().await;
    assert_eq!(
        server
            .log_out(tokens["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    for path in [&read_path(), &decision_path()] {
        let response = operation(&server, path, input.clone(), Some(&tokens)).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    server.stop().await;
}

#[tokio::test]
async fn read_authorization_request_fails_when_redirect_uri_is_not_registered() {
    let server = Server::start().await;
    let input = registered_request(&server).await;
    let tokens = server.tokens().await;
    assert_eq!(
        operation(&server, &read_path(), input.clone(), Some(&tokens))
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
async fn read_authorization_request_fails_when_unused_client_was_removed() {
    let server =
        Server::configured(|config| config["credential_cleanup_interval_seconds"] = json!(1)).await;
    let unused = server.register_client("Unused").await;
    let revoked = server.authorize_agent("Revoked").await;
    let pending = server.register_client("Pending").await;
    let person = server.tokens().await;
    let code = server
        .approve_code_for(
            &pending,
            None,
            person["access_token"].as_str().unwrap(),
            None,
        )
        .await;
    let response = server
        .json(
            Method::POST,
            &format!("{}/disconnect", agent_path("Revoked")),
            Value::Null,
            person["access_token"].as_str(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let input = authorization_request(&unused, TOKEN_REDIRECT_URI, &server);
    assert_eq!(
        operation(&server, &read_path(), input.clone(), Some(&person))
            .await
            .status(),
        StatusCode::OK
    );
    server
        .expire_oauth_credential("oauth_client", "created_at")
        .await;
    timeout(Duration::from_secs(15), async {
        while operation(&server, &read_path(), input.clone(), Some(&person))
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
            operation(&server, &read_path(), input, Some(&person))
                .await
                .status(),
            StatusCode::OK
        );
    }
    successful_tokens(server.exchange_code(&pending, &code).await).await;
    server.stop().await;
}

#[tokio::test]
async fn decide_authorization_returns_redirect_with_code_when_loopback_port_differs() {
    let server = Server::start().await;
    let person = server.tokens().await;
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
            operation(&server, &read_path(), input.clone(), Some(&person))
                .await
                .status(),
            StatusCode::OK
        );
        input["decision"] = json!("approve");
        let query = decide(&server, input, &person).await;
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
async fn read_authorization_request_fails_when_code_challenge_is_missing() {
    let server = Server::start().await;
    let input = registered_request(&server).await;
    let tokens = server.tokens().await;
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
        json!(format!("http://{}{}/nobody", server.address, mcp_path())),
        json!(format!("http://{}{}/team/x", server.address, mcp_path())),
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
async fn read_authorization_request_fails_when_client_is_unknown() {
    let server = Server::start().await;
    let mut input = registered_request(&server).await;
    input["client_id"] = json!("unknown-client");
    let tokens = server.tokens().await;
    assert_rejected_by_both(&server, input, &tokens, "client_id").await;
    server.stop().await;
}

#[tokio::test]
async fn decide_authorization_returns_redirect_with_code_when_person_approves() {
    let server = Server::configured(|config| {
        config["bases"]["web"] = json!("https://lorebay.test:8443/".to_owned());
    })
    .await;
    let mut input = registered_request(&server).await;
    input["resource"] = json!(format!("https://lorebay.test:8443{}", mcp_path()));
    input["decision"] = json!("approve");
    input["agent_name"] = json!("Example client (home)");
    let tokens = server.tokens().await;
    let mut codes = HashSet::new();
    for _ in 0..2 {
        let query = decide(&server, input.clone(), &tokens).await;
        assert_eq!(query["tenant"], "example");
        assert_eq!(query["state"], STATE);
        assert!(!query.contains_key("error"));
        assert_eq!(query["code"].len(), 22);
        assert!(codes.insert(query["code"].clone()));
    }
    input["agent_name"] = json!("  ");
    assert_invalid(
        operation(&server, &decision_path(), input, Some(&tokens)).await,
        "agent_name",
    )
    .await;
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
        let query = decide(&server, input, &tokens).await;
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
    let mut default_approve = request.clone();
    default_approve["decision"] = json!("approve");
    assert_too_long(operation(&server, &decision_path(), default_approve, Some(&person)).await)
        .await;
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
    let code = decide(&server, shortened, &person).await["code"].clone();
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
    let code = decide(&server, exact, &person).await["code"].clone();
    successful_tokens(server.exchange_code(&long_client, &code).await).await;
    assert_eq!(
        server.agent_names(&person).await,
        vec![multibyte_100, legacy_name]
    );
    server.stop().await;
}

#[tokio::test]
async fn decide_authorization_returns_access_denied_redirect_when_person_declines() {
    let server = Server::configured(|config| {
        config["bases"]["web"] = json!("https://lorebay.test:8443/".to_owned());
    })
    .await;
    let mut input = registered_request(&server).await;
    input["resource"] = json!(format!("https://lorebay.test:8443{}", mcp_path()));
    input["decision"] = json!("decline");
    let tokens = server.tokens().await;
    let query = decide(&server, input.clone(), &tokens).await;
    assert_eq!(query["error"], "access_denied");
    assert_eq!(query["state"], STATE);
    assert!(!query.contains_key("code"));
    input.as_object_mut().unwrap().remove("state");
    assert!(!decide(&server, input, &tokens).await.contains_key("state"));
    server.stop().await;
}

#[tokio::test]
async fn decide_authorization_fails_when_client_is_cli() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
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
    let code = decide(&server, input, &person).await["code"].clone();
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
        let code = decide(&server, input, &person).await["code"].clone();
        successful_tokens(server.exchange_code(&client, &code).await).await;
    }
    let response = server.log_in("bob", TEST_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bob = response.json::<Value>().await.unwrap();
    let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, &server);
    input["decision"] = json!("approve");
    input["replace_existing"] = json!(true);
    let code = decide(&server, input, &bob).await["code"].clone();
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
    mut input: Value,
    tokens: &Value,
    field: &str,
    code: Option<&str>,
) {
    assert_invalid_code(
        operation(server, &read_path(), input.clone(), Some(tokens)).await,
        field,
        code,
    )
    .await;
    for decision in ["approve", "decline"] {
        input["decision"] = json!(decision);
        assert_invalid_code(
            operation(server, &decision_path(), input.clone(), Some(tokens)).await,
            field,
            code,
        )
        .await;
    }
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

async fn decide(server: &Server, input: Value, tokens: &Value) -> HashMap<String, String> {
    let expected = Url::parse(input["redirect_uri"].as_str().unwrap()).unwrap();
    let response = operation(server, &decision_path(), input, Some(tokens)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = response.json::<Value>().await.unwrap();
    let redirect = Url::parse(body["redirect_url"].as_str().unwrap()).unwrap();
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
    let org_id = read_namespace(&server, &alice, "team").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let alice_token = alice["access_token"].as_str().unwrap();
    let (client_a, mut a) = authorize_bound_agent(
        &server,
        "Agent A",
        alice_token,
        &format!("{}/team", server.mcp_resource),
        Some(&org_id),
    )
    .await;
    let (client_b, mut b) = authorize_bound_agent(
        &server,
        "Agent B",
        alice_token,
        &format!("{}/{TEST_USERNAME}", server.mcp_resource),
        None,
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
    let alice = server.tokens().await;
    let (_client_c, c) = authorize_bound_agent(
        &server,
        "Agent C",
        alice["access_token"].as_str().unwrap(),
        &format!("{}/team", server.mcp_resource),
        Some(&org_id),
    )
    .await;
    assert_bound_org(&server, &c, "acme", &org_id).await;
    assert_removed_alice_binding(server, (&client_a, &a), (&client_b, &b), &personal_id).await;
}

async fn assert_bob_refused_alice_resource(server: &Server, client: &str) {
    let bob = login(server, "bob").await;
    for decision in ["approve", "decline"] {
        let mut input = authorization_request(client, TOKEN_REDIRECT_URI, server);
        input["resource"] = json!(format!("{}/{TEST_USERNAME}", server.mcp_resource));
        input["decision"] = json!(decision);
        assert_invalid_code(
            operation(server, &decision_path(), input, Some(&bob)).await,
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
    expected_tenant: Option<&str>,
) -> (String, Value) {
    let client = server.register_client(name).await;
    let code = server
        .approve_code_for(&client, Some(name), person_token, Some(resource))
        .await;
    let tokens = successful_tokens(server.exchange_code(&client, &code).await).await;
    if let Some(expected_tenant) = expected_tenant {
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
