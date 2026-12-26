use std::collections::HashMap;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::helpers::join_agent_in_namespace;
use crate::helpers::{
    ACCEPT_TYPES, ADMIN_PERMISSIONS, DEVICE_A, NEWEST_VERSION, PKCE_VERIFIER,
    REDIRECT_URI as TOKEN_REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, VERSION_HEADER, api,
    assert_problem, create_password_session_for, create_password_session_ok, create_space,
    decode_claims, join_agent_in_space, join_authorized_agent, list, list_page, mcp_call,
    namespace_path, namespace_space_path, oauth, password_session, request, request_body,
    two_people, two_people_with_personal_spaces,
};

use crate::helpers::{authorize_for_client, login};

const AGENT_NAME: &str = "Build agent";
const REDIRECT_URI: &str = "http://127.0.0.1:46137/callback?tenant=example";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const STATE: &str = "state + /?&=%# unchanged";

#[tokio::test]
async fn get_sign_in_request_returns_tool_person_and_tenant() {
    let server = Server::configured(|config| {
        config.as_object_mut().unwrap().remove("web_process_url");
    })
    .await;
    let input = registered_request(&server).await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    assert_retired_consent_absent(&server, &input, &session).await;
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
            "kind": "first_sign_in",
            "tool": {
                "name": "Example client",
                "software_id": null,
                "version": null,
                "vendor": {
                    "code": null,
                    "name": "Example client",
                    "strength": "self_described"
                },
                "redirect_uri": input["redirect_uri"]
            },
            "person": {"id": person["id"], "name": TEST_USERNAME},
            "tenant": {"id": tenant["id"], "slug": "team", "name": "Team", "kind": "org"},
            "read_only": false, "posts": false, "posts_set_by": null, "data_terms": null
        })
    );
    assert_sign_in_request_metadata(&server, &session).await;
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

async fn assert_retired_consent_absent(server: &Server, input: &Value, session: &Value) {
    for path in ["/authorization-request", "/authorization-decision"] {
        let public = server
            .json(
                Method::POST,
                &api(path),
                input.clone(),
                session["access_token"].as_str(),
            )
            .await;
        let internal = server
            .internal(Method::POST, &format!("/v1{path}"), "127.0.0.1")
            .bearer_auth(session["access_token"].as_str().unwrap())
            .json(&input)
            .send()
            .await
            .unwrap();
        for response in [public, internal] {
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            let problem: Value = response.json().await.unwrap();
            assert_eq!(problem["code"], "not_found.generic");
            for field in ["redirect", "redirect_url", "access_token", "refresh_token"] {
                assert!(problem.get(field).is_none());
            }
        }
    }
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
            "http://localhost.example.com:46137/callback",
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
            authorization_request(client["client_id"].as_str().unwrap(), requested, &server).await;
        assert_rejected_by_both(&server, input, &tokens, "redirect_uri").await;
    }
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
        (
            "http://localhost:46137/callback",
            "http://localhost:46138/callback",
        ),
    ] {
        assert_code_exchanged_on_port(&server, &person, registered, requested).await;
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
    ] {
        let mut input = input.clone();
        input[field] = value;
        assert_rejected_by_both(&server, input, &tokens, field).await;
    }
    let mcp = server.mcp_path().await;
    for resource in [
        json!("https://untrusted.invalid/mcp"),
        json!(""),
        json!(server.api_base()),
        json!(format!("http://{}{mcp}/", server.address)),
        json!(server.mcp_resource),
        json!(format!("http://{}/mcp/team", server.address)),
    ] {
        let mut invalid = input.clone();
        invalid["resource"] = resource;
        assert_invalid_resource_on_both(&server, invalid, &tokens).await;
    }
    let mut missing = input;
    missing.as_object_mut().unwrap().remove("code_challenge");
    assert_rejected_by_both(&server, missing, &tokens, "code_challenge").await;
    server.stop().await;
}

#[tokio::test]
async fn get_sign_in_request_returns_wrong_account_when_resource_is_outside_account() {
    let (server, input, bob) = server_with_outsider().await;
    for slug in [TEST_USERNAME, "nobody"] {
        let mut input = input.clone();
        input["resource"] = json!(format!("{}/{slug}/{}", server.mcp_resource, Uuid::now_v7()));
        let problem = assert_problem(
            read_request(&server, input, Some(&bob)).await,
            StatusCode::FORBIDDEN,
            "sign_in.wrong_account",
        )
        .await;
        assert_eq!(
            problem["detail"],
            "You're signed in as bob. This account can't use this connection."
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn create_sign_in_returns_wrong_account_when_resource_is_outside_account() {
    let (server, input, bob) = server_with_outsider().await;
    for (namespace, slug) in [
        (TEST_USERNAME, TEST_USERNAME),
        ("nobody", "nobody"),
        ("team", TEST_USERNAME),
    ] {
        let mut input = input.clone();
        input["resource"] = json!(format!("{}/{slug}/{}", server.mcp_resource, Uuid::now_v7()));
        let body = json!({"request": input, "decision": "connect", "posts": false});
        let problem = assert_problem(
            decision(&server, namespace, body, Some(&bob)).await,
            StatusCode::FORBIDDEN,
            "sign_in.wrong_account",
        )
        .await;
        assert_eq!(
            problem["detail"],
            "You're signed in as bob. This account can't use this connection."
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn create_sign_in_fails_when_outside_account_request_is_malformed() {
    let (server, mut input, bob) = server_with_outsider().await;
    input["resource"] = json!(format!(
        "{}/{TEST_USERNAME}/{}",
        server.mcp_resource,
        Uuid::now_v7()
    ));
    input["response_type"] = json!("token");
    let body = json!({"request": input, "decision": "connect", "posts": false});
    assert_problem(
        decision(&server, TEST_USERNAME, body, Some(&bob)).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

async fn assert_sign_in_refusal(
    server: &Server,
    session: &Value,
    input: Value,
    status: StatusCode,
    code: &str,
) {
    assert_problem(
        read_request(server, input.clone(), Some(session)).await,
        status,
        code,
    )
    .await;
    let body = json!({"request": input, "decision": "connect", "posts": false});
    assert_problem(
        decision(server, "team", body, Some(session)).await,
        status,
        code,
    )
    .await;
}

#[tokio::test]
async fn sign_in_checks_id_membership_before_slug_and_requires_matching_slug() {
    let server = two_people_with_personal_spaces().await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let team_id = server.team_id().await;
    let bob_id = server
        .namespace_id(Some(bob["access_token"].as_str().unwrap()), "bob")
        .await;
    let client = server.register_client("T3 client").await;
    let base = authorization_request(&client, TOKEN_REDIRECT_URI, &server).await;
    let make = |slug: &str, id: &str| {
        let mut input = base.clone();
        input["resource"] = json!(format!("{}/{slug}/{id}", server.mcp_resource));
        input
    };
    for slug in [TEST_USERNAME, "invented-slug"] {
        assert_sign_in_refusal(
            &server,
            &alice,
            make(slug, &team_id),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    let invented_id = Uuid::now_v7().to_string();
    for id in [bob_id.as_str(), invented_id.as_str()] {
        assert_sign_in_refusal(
            &server,
            &alice,
            make("team", id),
            StatusCode::FORBIDDEN,
            "sign_in.wrong_account",
        )
        .await;
    }
    assert!(
        internal_agents(&server, &alice)
            .await
            .as_array()
            .unwrap()
            .is_empty()
    );
    let cli = server.tokens().await;
    assert!(
        list(&server, &cli, &api("/namespaces/team/sign-ins"))
            .await
            .as_array()
            .unwrap()
            .is_empty()
    );
    server.stop().await;
}

/// A server, a tool's authorization request and the session of a second user.
async fn server_with_outsider() -> (Server, Value, Value) {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |_| {}).await;
    let input = registered_request(&server).await;
    let password = password_session("bob", TEST_PASSWORD);
    let response = server
        .create_session("127.0.0.1", Some(DEVICE_A), None, password)
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let bob = response.json().await.unwrap();
    (server, input, bob)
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
#[expect(
    clippy::too_many_lines,
    reason = "full consent metadata, zero-agent exchange and first join"
)]
async fn create_sign_in_returns_redirect_with_code_when_person_connects() {
    let server = Server::configured(|config| {
        config["bases"]["web"] = json!("https://lorebay.test:8443/");
    })
    .await;
    let mut input = registered_request(&server).await;
    input["resource"] = json!(format!(
        "https://lorebay.test:8443{}",
        server.mcp_path().await
    ));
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
        StatusCode::METHOD_NOT_ALLOWED,
        "validation.method_not_allowed",
    )
    .await;
    input["decision"] = json!("connect");
    input["posts"] = json!(true);
    let query = decide(&server, "team", input.clone(), &session).await;
    assert_eq!(query["tenant"], "example");
    assert_eq!(query["state"], STATE);
    assert!(!query.contains_key("error"));
    let exchanged = successful_tokens(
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
    assert!(server.agent_names(&cli).await.is_empty());
    join_authorized_agent(&server, &cli, &exchanged).await;
    assert_eq!(server.agent_names(&cli).await, ["Example client"]);
    assert_posting_provenance_decisions(&server, &session, &cli).await;
    server.stop().await;
}

async fn assert_code_exchanged_on_port(
    server: &Server,
    person: &Value,
    registered: &str,
    requested: &str,
) {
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
    let mut input = authorization_request(client, requested, server).await;
    assert_eq!(
        read_request(server, input.clone(), Some(person))
            .await
            .status(),
        StatusCode::OK
    );
    input["decision"] = json!("connect");
    input["posts"] = json!(false);
    let query = decide(server, "team", input, person).await;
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

async fn assert_sign_in_request_metadata(server: &Server, session: &Value) {
    let cases = [
        (
            metadata_registration(
                "Declared Claude",
                &[REDIRECT_URI],
                Some("claude-code"),
                Some("1.4.0"),
                Some(("eyJhbGciOiJFUzI1NiJ9.e30.sig", true)),
            ),
            REDIRECT_URI,
            json!({"name": "Declared Claude", "software_id": "claude-code", "version": "1.4.0",
                "vendor": {"code": "claude", "name": "Claude", "strength": "declared"}}),
            (true, Some("tool")),
        ),
        (
            metadata_registration(
                "ChatGPT App",
                &["https://chatgpt.com/callback"],
                Some("claude-code"),
                Some("2026.1"),
                Some(("eyJhbGciOiJFUzI1NiJ9.e30.sig", false)),
            ),
            "https://chatgpt.com/callback",
            json!({"name": "ChatGPT App", "software_id": "claude-code", "version": "2026.1",
                "vendor": {"code": "chatgpt", "name": "ChatGPT", "strength": "verified"}}),
            (false, Some("tool")),
        ),
        (
            metadata_registration(
                "Claude",
                &["https://chatgpt.com.evil.example/callback"],
                Some("devin"),
                None,
                None,
            ),
            "https://chatgpt.com.evil.example/callback",
            json!({"name": "Claude", "software_id": "devin", "version": null,
                "vendor": {"code": null, "name": "Claude", "strength": "self_described"}}),
            (false, None),
        ),
        (
            metadata_registration(
                "Mixed Redirect App",
                &["https://chatgpt.com/callback", REDIRECT_URI],
                Some("chatgpt"),
                Some("2026.2"),
                Some(("eyJhbGciOiJFUzI1NiJ9.e30.sig", false)),
            ),
            "https://chatgpt.com/callback",
            json!({"name": "Mixed Redirect App", "software_id": "chatgpt", "version": "2026.2",
                "vendor": {"code": "chatgpt", "name": "ChatGPT", "strength": "declared"}}),
            (false, None),
        ),
    ];
    for case in cases {
        assert_sign_in_request_case(server, session, case).await;
    }
}

fn metadata_registration(
    client_name: &str,
    redirect_uris: &[&str],
    software_id: Option<&str>,
    software_version: Option<&str>,
    statement_and_posts: Option<(&str, bool)>,
) -> Value {
    let mut body = json!({
        "client_name": client_name,
        "redirect_uris": redirect_uris,
        "token_endpoint_auth_method": "none",
    });
    if let Some(id) = software_id {
        body["software_id"] = json!(id);
    }
    if let Some(version) = software_version {
        body["software_version"] = json!(version);
    }
    if let Some((statement, posts)) = statement_and_posts {
        body["software_statement"] = json!(statement);
        body["posts"] = json!(posts);
    }
    body
}

async fn assert_sign_in_request_case(
    server: &Server,
    session: &Value,
    (reg, redirect, mut expected_tool, (posts, posts_set_by)): (
        Value,
        &str,
        Value,
        (bool, Option<&str>),
    ),
) {
    let client_id = server.register_client_with(reg).await;
    let query = authorization_request(&client_id, redirect, server).await;
    let response = read_request(server, query, Some(session)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    expected_tool["redirect_uri"] = json!(redirect);
    assert_eq!(body["tool"], expected_tool);
    assert_eq!(body["posts"], posts);
    assert_eq!(body["posts_set_by"], json!(posts_set_by));
    assert_eq!(body["data_terms"], Value::Null);
}

async fn assert_posting_provenance_decisions(server: &Server, session: &Value, cli: &Value) {
    let verified = "https://chatgpt.com/callback";
    for (name, redirect, declared, (posts, source)) in [
        ("Shared tool", REDIRECT_URI, Some(true), (true, "tool")),
        ("Verified tool", verified, Some(false), (false, "tool")),
        ("Own tool", REDIRECT_URI, Some(false), (false, "person")),
        ("Silent tool", REDIRECT_URI, None, (true, "person")),
    ] {
        let mut registration = json!({
            "client_name": name,
            "redirect_uris": [redirect],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "software_id": "codex"
        });
        if let Some(declared) = declared {
            registration["posts"] = json!(declared);
        }
        let client = server.register_client_with(registration).await;
        let mut request = authorization_request(&client, redirect, server).await;
        request["resource"] = json!(format!(
            "https://lorebay.test:8443{}",
            server.mcp_path().await
        ));
        let (wrong, code) = if source == "tool" {
            (json!(!posts), "fixed")
        } else {
            (Value::Null, "required")
        };
        let body = json!({"request": request, "decision": "connect", "posts": wrong});
        let refused = decision(server, "team", body, Some(session)).await;
        assert_invalid_code(refused, "posts", Some(code)).await;
        request["decision"] = json!("connect");
        request["posts"] = json!((source == "person").then_some(posts));
        let query = decide(server, "team", request, session).await;
        let exchanged = server
            .exchange_code_at(&client, &query["code"], redirect)
            .await;
        let tokens = successful_tokens(exchanged).await;
        let refresh = tokens["refresh_token"].as_str().unwrap();
        successful_tokens(server.refresh_oauth(&client, refresh).await).await;
        let items = list(server, cli, &api("/namespaces/team/sign-ins")).await;
        let item = items
            .as_array()
            .unwrap()
            .iter()
            .find(|connection| connection["tool"]["name"] == name)
            .unwrap();
        assert_eq!(item["posts"], posts);
        assert_eq!(item["posts_set_by"], source);
        assert_eq!(item["receives_personal_context"], !posts);
    }
}

#[tokio::test]
async fn authorization_keeps_tool_name_until_join_chooses_valid_name() {
    let server = Server::start().await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let person = server.tokens().await;
    let space = create_space(&server, &person, "Team").await;
    let mut names = Vec::new();
    for (client_name, agent_name) in [
        ("c".repeat(101), "c".repeat(100)),
        (format!(" {}  ", "é".repeat(101)), "é".repeat(100)),
        (format!("{}a", " ".repeat(100)), "a".to_owned()),
    ] {
        let client = server.register_client(&client_name).await;
        let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, &server).await;
        let response = read_request(&server, input.clone(), Some(&session)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.json::<Value>().await.unwrap()["tool"]["name"],
            client_name
        );
        input["decision"] = json!("connect");
        input["posts"] = json!(false);
        let code = decide(&server, "team", input, &session).await["code"].clone();
        let tool = successful_tokens(server.exchange_code(&client, &code).await).await;
        join_agent_in_space(
            &server,
            &person,
            &tool,
            space["id"].as_str().unwrap(),
            &agent_name,
        )
        .await;
        names.push(agent_name);
        names.sort();
        assert_eq!(server.agent_names(&person).await, names);
    }
    server.stop().await;
}

#[tokio::test]
async fn join_refuses_dot_segment_and_id_shaped_names_after_authorization() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let space = create_space(&server, &person, "Team").await;
    let root = namespace_space_path(space["id"].as_str().unwrap());
    let prompt = list_page(
        &server,
        &person,
        &format!("{root}/join-prompt?tool=other"),
        &[],
    )
    .await;
    for name in [".", "..", "0190a7c4-7e1a-7c3a-9b1e-3f2a5d6c8e90"] {
        let client = server.register_client(name).await;
        let code = server.approve_code(&client).await;
        let tool = successful_tokens(server.exchange_code(&client, &code).await).await;
        assert_invalid(
            server
                .json(
                    Method::POST,
                    &format!("{root}/join"),
                    json!({"name":name,"code":prompt["join_code"]}),
                    tool["access_token"].as_str(),
                )
                .await,
            "name",
        )
        .await;
    }
    assert!(server.agent_names(&person).await.is_empty());
    server.stop().await;
}

#[tokio::test]
async fn create_sign_in_returns_access_denied_redirect_when_person_cancels() {
    let server = Server::configured(|config| {
        config["bases"]["web"] = json!("https://lorebay.test:8443/");
    })
    .await;
    let mut input = registered_request(&server).await;
    input["resource"] = json!(format!(
        "https://lorebay.test:8443{}",
        server.mcp_path().await
    ));
    input["decision"] = json!("cancel");
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let query = decide(&server, "team", input.clone(), &session).await;
    assert_eq!(query["error"], "access_denied");
    assert_eq!(query["state"], STATE);
    assert!(!query.contains_key("code"));
    input.as_object_mut().unwrap().remove("state");
    assert!(
        !decide(&server, "team", input, &session)
            .await
            .contains_key("state")
    );
    let listed = server
        .internal(Method::GET, "/v1/namespaces/team/agents", "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    assert!(
        listed.json::<Value>().await.unwrap()["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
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
        let mut input = authorization_request("lorebay-cli", redirect, &server).await;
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
async fn authorization_keeps_existing_names_and_allows_another_sponsors_identity() {
    let server = two_people().await;
    let prior = server.authorize_agent(AGENT_NAME).await;
    let person = server.tokens().await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let input = authorization_request(&prior.client_id, TOKEN_REDIRECT_URI, &server).await;
    let mut input = input;
    input["decision"] = json!("connect");
    input["posts"] = json!(false);
    let code = decide(&server, "team", input, &session).await["code"].clone();
    let zero = successful_tokens(server.exchange_code(&prior.client_id, &code).await).await;
    let started = server
        .json(
            Method::GET,
            &namespace_path("/session-start"),
            Value::Null,
            zero["access_token"].as_str(),
        )
        .await;
    assert_eq!(started.status(), StatusCode::OK);
    assert!(
        started
            .json::<Value>()
            .await
            .unwrap()
            .get("agent")
            .is_none()
    );
    let bob = login(&server, "bob").await;
    let other = authorize_for_client(&server, &prior.client_id, &bob).await;
    successful_tokens(
        server
            .refresh_oauth(
                &prior.client_id,
                other.tokens["refresh_token"].as_str().unwrap(),
            )
            .await,
    )
    .await;
    successful_tokens(
        server
            .refresh_oauth(
                &prior.client_id,
                prior.tokens["refresh_token"].as_str().unwrap(),
            )
            .await,
    )
    .await;
    assert_eq!(server.agent_names(&person).await, [AGENT_NAME]);
    assert_eq!(server.agent_names(&bob).await, [AGENT_NAME]);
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
    authorization_request(client["client_id"].as_str().unwrap(), REDIRECT_URI, server).await
}

async fn authorization_request(client: &str, redirect: &str, server: &Server) -> Value {
    json!({"client_id": client, "redirect_uri": redirect, "response_type": "code",
        "code_challenge": CHALLENGE, "code_challenge_method": "S256", "state": STATE,
        "resource": format!("http://{}{}", server.address, server.mcp_path().await)})
}

async fn assert_invalid_resource_on_both(server: &Server, input: Value, tokens: &Value) {
    let before = internal_agents(server, tokens).await;
    assert_invalid_code(
        read_request(server, input.clone(), Some(tokens)).await,
        "resource",
        Some("invalid_target"),
    )
    .await;
    for decision_value in ["connect", "cancel"] {
        assert_invalid_code(
            decision(
                server,
                "team",
                json!({"request": input, "decision": decision_value, "posts": false}),
                Some(tokens),
            )
            .await,
            "resource",
            Some("invalid_target"),
        )
        .await;
    }
    assert_eq!(internal_agents(server, tokens).await, before);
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
    let before = internal_agents(server, tokens).await;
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
    assert_eq!(internal_agents(server, tokens).await, before);
}

async fn internal_agents(server: &Server, tokens: &Value) -> Value {
    let listed = server
        .internal(Method::GET, "/v1/namespaces/team/agents", "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    listed.json::<Value>().await.unwrap()["items"].clone()
}

async fn assert_invalid(response: Response, field: &str) {
    assert_invalid_code(response, field, None).await;
}

async fn assert_invalid_code(response: Response, field: &str, code: Option<&str>) {
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!response.headers().contains_key("location"));
    let problem = response.json::<Value>().await.unwrap();
    assert_eq!(problem["code"], "validation.failed");
    assert_eq!(problem["errors"][0]["field"], field);
    if let Some(code) = code {
        assert_eq!(problem["errors"][0]["code"], code);
    }
    assert!(problem.get("redirect_url").is_none());
}

async fn decide(
    server: &Server,
    namespace: &str,
    mut input: Value,
    tokens: &Value,
) -> HashMap<String, String> {
    let expected = Url::parse(input["redirect_uri"].as_str().unwrap()).unwrap();
    let decision_value = input.as_object_mut().unwrap().remove("decision").unwrap();
    let posts = input.as_object_mut().unwrap().remove("posts");
    let status = if decision_value == "connect" {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let response = decision(
        server,
        namespace,
        json!({"request": input, "decision": decision_value, "posts": posts}),
        Some(tokens),
    )
    .await;
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["outcome"], "done");
    let redirect = Url::parse(body["redirect"].as_str().unwrap()).unwrap();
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
    let server = two_people_with_personal_spaces().await;
    let alice = server.tokens().await;
    let org = read_namespace(&server, &alice, "team").await;
    let org_id = org["id"].as_str().unwrap().to_owned();
    assert_eq!(org["address"], format!("{}/team", server.public_url));
    assert_eq!(org["role"], "admin");
    assert_permission_set(&org, ADMIN_PERMISSIONS);
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let alice_token = session["access_token"].as_str().unwrap();
    let personal_id = server.namespace_id(Some(alice_token), TEST_USERNAME).await;
    let (client_a, mut a) = authorize_bound_agent(
        &server,
        "Agent A",
        alice_token,
        &format!("{}/team/{org_id}", server.mcp_resource),
        ("team", Some(&org_id)),
    )
    .await;
    let (client_b, mut b) = authorize_bound_agent(
        &server,
        "Agent B",
        alice_token,
        &format!("{}/{TEST_USERNAME}/{personal_id}", server.mcp_resource),
        (TEST_USERNAME, None),
    )
    .await;
    assert_ne!(personal_id, org_id);
    assert_agent_claims(&server, &b, &personal_id);
    assert_bound_org(&server, &a, "team", &org_id).await;
    assert_bound_personal(&server, &b, &personal_id).await;
    a = refresh_bound_agent(&server, &client_a, &a, &org_id).await;
    assert_bound_org(&server, &a, "team", &org_id).await;
    b = refresh_bound_agent(&server, &client_b, &b, &personal_id).await;
    assert_bound_personal(&server, &b, &personal_id).await;
    assert_org_resource_after_rename(server, (&client_a, &a), (&client_b, &b), &org_id).await;
}

async fn assert_org_resource_after_rename(
    server: Server,
    (client_a, a): (&str, &Value),
    (client_b, b): (&str, &Value),
    org_id: &str,
) {
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["org"]["slug"] = json!("acme");
    })
    .await;
    assert_bound_org(&server, a, "acme", org_id).await;
    assert_old_org_address(&server, a, org_id).await;
    let refreshed = server
        .token_request(&[
            ("grant_type", "refresh_token"),
            ("client_id", client_a),
            ("refresh_token", a["refresh_token"].as_str().unwrap()),
            (
                "resource",
                &format!("{}/team/{org_id}", server.mcp_resource),
            ),
        ])
        .await;
    assert_eq!(refreshed.status(), StatusCode::OK);
    let refreshed: Value = refreshed.json().await.unwrap();
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let (_client_c, c) = authorize_bound_agent(
        &server,
        "Agent C",
        alice["access_token"].as_str().unwrap(),
        &format!("{}/team/{org_id}", server.mcp_resource),
        ("team", Some(org_id)),
    )
    .await;
    assert_old_org_address(&server, &c, org_id).await;
    assert_removed_alice_binding(server, (client_a, &refreshed), (client_b, b)).await;
}

async fn assert_removed_alice_binding(
    server: Server,
    agent_a: (&str, &Value),
    agent_b: (&str, &Value),
) {
    let (client_a, a) = agent_a;
    let (client_b, b) = agent_b;
    let directory = server.stop().await;
    let server =
        Server::restart_with_users_configured(directory, &[("bob", TEST_PASSWORD)], |config| {
            config["org"]["slug"] = json!("acme");
        })
        .await;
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
        "agent_sign_in.ended",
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
    assert_problem(
        request(
            &server,
            b,
            Method::GET,
            &api(&format!("/namespaces/{TEST_USERNAME}")),
            Value::Null,
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "caller.account_stopped",
    )
    .await;
    let personal_refresh = server
        .refresh_oauth(client_b, b["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(personal_refresh.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        personal_refresh.json::<Value>().await.unwrap()["error"],
        "access_denied"
    );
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
    let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, server).await;
    input["resource"] = json!(resource);
    input["decision"] = json!("connect");
    input["posts"] = json!(false);
    let query = decide(
        server,
        target.0,
        input,
        &json!({"access_token": person_token}),
    )
    .await;
    let tokens = successful_tokens(server.exchange_code(&client, &query["code"]).await).await;
    let space = server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{}/spaces", target.0),
            "127.0.0.1",
        )
        .bearer_auth(person_token)
        .json(&json!({"name":format!("Binding {name}")}))
        .send()
        .await
        .unwrap();
    assert_eq!(space.status(), StatusCode::CREATED);
    let space: Value = space.json().await.unwrap();
    join_agent_in_namespace(
        server,
        &json!({"access_token":person_token}),
        &tokens,
        (target.0, space["id"].as_str().unwrap()),
        name,
    )
    .await;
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
    assert_eq!(org["role"], "admin");
    assert_permission_set(&org, ADMIN_PERMISSIONS);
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
    let mcp = bound_mcp(server, tokens, slug, expected_id).await;
    assert_eq!(mcp.status(), StatusCode::OK);
    let body = mcp.json::<Value>().await.unwrap();
    assert!(body["result"]["tools"].as_array().is_some());
}

async fn assert_old_org_address(server: &Server, tokens: &Value, org_id: &str) {
    let org = read_namespace(server, tokens, "team").await;
    assert_eq!(org["id"], org_id);
    assert_eq!(org["slug"], "acme");
    assert_eq!(
        bound_mcp(server, tokens, "team", org_id).await.status(),
        StatusCode::OK
    );
}

async fn bound_mcp(server: &Server, tokens: &Value, slug: &str, id: &str) -> Response {
    server
        .client
        .post(format!("{}/{slug}/{id}", server.mcp_resource))
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, NEWEST_VERSION)
        .header("mcp-method", "tools/list")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&request_body("tools/list", NEWEST_VERSION))
        .send()
        .await
        .unwrap()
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

pub(crate) async fn read_request(
    server: &Server,
    input: Value,
    session: Option<&Value>,
) -> Response {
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
                assert_eq!(problem["exit_code"], Value::Null);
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

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API flow includes replay and required refusal boundaries"
)]
async fn create_sign_in_enforces_live_cap_idempotency_and_hourly_rate_limit() {
    let server = Server::configured(|config| {
        config["agents"]["sign_ins_per_person"] = json!(1);
        config["agents"]["advanced"]["sign_in_starts_per_hour"] = json!(2);
    })
    .await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let cli = server.tokens().await;
    let c1 = server.register_client("CapOne").await;
    let i1 = auth_payload(&server, &c1, "team").await;
    let key = Uuid::now_v7().to_string();
    let d1 = decision_with_key(
        &server,
        "team",
        json!({"request": i1, "decision": "connect", "posts": false}),
        Some(&session),
        Some(&key),
    )
    .await;
    assert_eq!(d1.status(), StatusCode::CREATED);
    let b1 = d1.json::<Value>().await.unwrap();
    let code1 = Url::parse(b1["redirect"].as_str().unwrap())
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned();
    assert_eq!(
        server.exchange_code(&c1, &code1).await.status(),
        StatusCode::OK
    );
    let (i2, free_key) = assert_cap_blocked_and_key_replays(&server, &session, (&i1, &key)).await;
    disconnect_first_sign_in(&server, &cli).await;

    assert_eq!(
        decision_with_key(
            &server,
            "team",
            json!({"request": i2, "decision": "connect", "posts": false}),
            Some(&session),
            Some(&free_key)
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    let c3 = server.register_client("CapThree").await;
    let i3 = auth_payload(&server, &c3, "team").await;
    let rate_limited = decision_with_key(
        &server,
        "team",
        json!({"request": i3, "decision": "connect", "posts": false}),
        Some(&session),
        None,
    )
    .await;
    assert_429_too_many_connects(rate_limited, "2 tool connections this hour").await;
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
    assert_problem(
        decision_with_key(
            &server,
            "team",
            json!({"request": i1, "decision":"connect", "posts":false}),
            Some(&session),
            Some(&key),
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;

    server.stop().await;
}

async fn assert_cap_blocked_and_key_replays(
    server: &Server,
    session: &Value,
    (i1, key): (&Value, &str),
) -> (Value, String) {
    let c2 = server.register_client("CapBlocked").await;
    let i2 = auth_payload(server, &c2, "team").await;
    let free_key = Uuid::now_v7().to_string();
    let blocked = decision_with_key(
        server,
        "team",
        json!({"request": i2, "decision": "connect", "posts": false}),
        Some(session),
        Some(&free_key),
    )
    .await;
    let prob_402 = assert_problem(
        blocked,
        StatusCode::PAYMENT_REQUIRED,
        "agent_sign_in.too_many",
    )
    .await;
    assert!(
        prob_402["detail"]
            .as_str()
            .unwrap()
            .contains("1 connected tool in Team"),
        "{prob_402}"
    );
    let replay = decision_with_key(
        server,
        "team",
        json!({"request": i1, "decision": "connect", "posts": false}),
        Some(session),
        Some(key),
    )
    .await;
    assert_eq!(replay.status(), StatusCode::CREATED);
    assert!(
        replay
            .json::<Value>()
            .await
            .unwrap()
            .get("redirect")
            .is_none()
    );
    let mismatch = decision_with_key(
        server,
        "team",
        json!({"request": i1, "decision": "cancel"}),
        Some(session),
        Some(key),
    )
    .await;
    assert_problem(
        mismatch,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    (i2, free_key)
}

#[tokio::test]
async fn authorization_rate_limit_shares_across_postgres_instances() {
    let primary = Server::configured(|config| {
        config["agents"]["sign_ins_per_person"] = json!(50);
        config["agents"]["advanced"]["sign_in_starts_per_hour"] = json!(2);
    })
    .await;
    let Some(peer) = primary
        .start_shared_postgres(|config| {
            config["agents"]["sign_ins_per_person"] = json!(50);
            config["agents"]["advanced"]["sign_in_starts_per_hour"] = json!(2);
        })
        .await
    else {
        primary.stop().await;
        return;
    };
    let s1 = create_password_session_ok(&primary, DEVICE_A).await;
    let c1 = primary.register_client("SharedRate1").await;
    assert_eq!(decision_with_key(&primary, "team", json!({"request": auth_payload(&primary, &c1, "team").await, "decision": "connect", "posts": false}), Some(&s1), None).await.status(), StatusCode::CREATED);
    let c2 = peer.register_client("SharedRate2").await;
    assert_eq!(decision_with_key(&peer, "team", json!({"request": auth_payload(&peer, &c2, "team").await, "decision": "connect", "posts": false}), Some(&s1), None).await.status(), StatusCode::CREATED);
    let c3 = primary.register_client("SharedRate3").await;
    let blocked = decision_with_key(&primary, "team", json!({"request": auth_payload(&primary, &c3, "team").await, "decision": "connect", "posts": false}), Some(&s1), None).await;
    assert_429_too_many_connects(blocked, "2 tool connections this hour").await;
    peer.stop().await;
    primary.stop().await;
}

async fn auth_payload(server: &Server, client_id: &str, ns: &str) -> Value {
    let id = server.namespace_id(None, ns).await;
    json!({
        "client_id": client_id,
        "redirect_uri": TOKEN_REDIRECT_URI,
        "response_type": "code",
        "code_challenge": CHALLENGE,
        "code_challenge_method": "S256",
        "resource": format!("{}/{ns}/{id}", server.mcp_resource)
    })
}

async fn decision_with_key(
    server: &Server,
    namespace: &str,
    body: Value,
    session: Option<&Value>,
    key: Option<&str>,
) -> Response {
    let mut request = server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{namespace}/sign-ins"),
            "127.0.0.1",
        )
        .json(&body);
    if let Some(token) = session.and_then(|s| s["access_token"].as_str()) {
        request = request.bearer_auth(token);
    }
    if let Some(key) = key {
        request = request.header("idempotency-key", key);
    }
    request.send().await.unwrap()
}

async fn disconnect_first_sign_in(server: &Server, cli: &Value) {
    let list = list_page(server, cli, &namespace_path("/sign-ins"), &[]).await;
    let sid = list["items"][0]["id"].as_str().unwrap();
    let dc = request(
        server,
        cli,
        Method::POST,
        &namespace_path(&format!("/sign-ins/{sid}/disconnect")),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(dc.status(), StatusCode::OK);
}

async fn assert_429_too_many_connects(response: Response, expected_phrase: &str) {
    let retry_after_secs: i64 = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .expect("numeric retry-after header");
    let body = assert_problem(
        response,
        StatusCode::TOO_MANY_REQUESTS,
        "agent_sign_in.too_many_connects",
    )
    .await;
    assert_eq!(body["exit_code"], Value::Null);
    let retry_at_str = body["retry_at"].as_str().expect("retry_at string");
    let retry_at = chrono::DateTime::parse_from_rfc3339(retry_at_str)
        .expect("valid RFC3339 retry_at")
        .with_timezone(&chrono::Utc);
    let remaining = (retry_at - chrono::Utc::now()).num_seconds();
    assert!(
        retry_after_secs >= remaining && retry_after_secs <= remaining + 5,
        "retry-after {retry_after_secs}s vs remaining {remaining}s ({retry_at_str})"
    );
    assert_eq!(
        body["detail"],
        format!(
            "You've started {expected_phrase}. Try again at {} UTC.",
            lorebay_messages::english_clock(lorebay_messages::ceil_minute(retry_at))
        ),
        "{body}"
    );
}

#[tokio::test]
async fn authorize_without_resource_lets_the_person_pick() {
    let server = two_people_with_personal_spaces().await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let client = server.register_client("Picker client").await;
    let mut input = authorization_request(&client, TOKEN_REDIRECT_URI, &server).await;
    input.as_object_mut().unwrap().remove("resource");
    let read = read_request(&server, input.clone(), Some(&alice)).await;
    assert_eq!(read.status(), StatusCode::OK);
    let body: Value = read.json().await.unwrap();
    assert!(body.get("tenant").is_none());
    assert_eq!(body["person"]["name"], TEST_USERNAME);
    let namespaces = body["namespaces"].as_array().unwrap();
    assert_eq!(namespaces.len(), 2);
    assert_eq!(namespaces[0]["slug"], TEST_USERNAME);
    assert_eq!(namespaces[1]["slug"], "team");
    let personal_id = namespaces[0]["id"].as_str().unwrap().to_owned();
    let bob_connect = json!({"request": input, "decision": "connect", "posts": false});
    assert_problem(
        decision(&server, "bob", bob_connect, Some(&alice)).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let mut cancel = input.clone();
    cancel["decision"] = json!("cancel");
    let cancelled = decide(&server, TEST_USERNAME, cancel, &alice).await;
    assert_eq!(cancelled["error"], "access_denied");
    assert_eq!(cancelled["state"], STATE);
    input["decision"] = json!("connect");
    input["posts"] = json!(false);
    let approved = decide(&server, TEST_USERNAME, input, &alice).await;
    let tokens = successful_tokens(server.exchange_code(&client, &approved["code"]).await).await;
    let claims = decode_claims(tokens["access_token"].as_str().unwrap());
    assert_eq!(claims["tenant_id"], personal_id);
    let space = server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{TEST_USERNAME}/spaces"),
            "127.0.0.1",
        )
        .bearer_auth(alice["access_token"].as_str().unwrap())
        .json(&json!({"name": "Personal space"}))
        .send()
        .await
        .unwrap();
    assert_eq!(space.status(), StatusCode::CREATED);
    let space: Value = space.json().await.unwrap();
    let target = (TEST_USERNAME, space["id"].as_str().unwrap());
    join_agent_in_namespace(&server, &alice, &tokens, target, "Picker agent").await;
    assert_bound_personal(&server, &tokens, &personal_id).await;
    server.stop().await;
}

#[tokio::test]
async fn browser_only_operation_refuses_an_agent() {
    let server = Server::start().await;
    let cli = server.tokens().await;
    let client = server.register_client("Unnamed agent").await;
    let code = server.approve_code(&client).await;
    let unnamed = successful_tokens(server.exchange_code(&client, &code).await).await;
    let named = server.authorize_agent("Named agent").await.tokens;
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (key, value) in authorization_request(&client, TOKEN_REDIRECT_URI, &server)
        .await
        .as_object()
        .unwrap()
    {
        query.append_pair(key, value.as_str().unwrap());
    }
    let auth_path = format!("/v1/me/sign-in-requests/authorize?{}", query.finish());
    let routes = [
        (Method::GET, auth_path.as_str(), &unnamed),
        (Method::GET, auth_path.as_str(), &cli),
        (Method::GET, "/v1/me/sign-in-requests/anything", &unnamed),
        (Method::GET, "/v1/me/sign-in-requests/anything", &cli),
        (Method::POST, "/v1/namespaces/team/sign-ins", &unnamed),
        (Method::POST, "/v1/namespaces/team/sign-ins", &cli),
        (Method::GET, "/v1/me/device-requests/AAAA-AAAA", &unnamed),
        (Method::GET, "/v1/me/device-requests/AAAA-AAAA", &cli),
        (Method::POST, "/v1/me/device-requests/AAAA-AAAA", &unnamed),
        (Method::POST, "/v1/me/device-requests/AAAA-AAAA", &cli),
        (Method::POST, "/v1/namespaces/team/mark-seen", &named),
        (Method::POST, "/v1/namespaces/team/mark-seen", &cli),
        (
            Method::POST,
            "/v1/namespaces/team/spaces/team/mark-seen",
            &named,
        ),
        (
            Method::POST,
            "/v1/namespaces/team/spaces/team/mark-seen",
            &cli,
        ),
    ];
    for (method, path, caller) in routes {
        let mut req = server
            .internal(method.clone(), path, "127.0.0.1")
            .bearer_auth(caller["access_token"].as_str().unwrap());
        if method == Method::POST {
            req = req.header("content-type", "text/plain").body("not json");
        }
        assert_problem(
            req.send().await.unwrap(),
            StatusCode::FORBIDDEN,
            "caller.browser_only",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn agent_token_of_own_org_names_it_by_the_person_when_at_another_address() {
    let server = two_people_with_personal_spaces().await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let alice_token = session["access_token"].as_str().unwrap();
    let personal_id = server.namespace_id(Some(alice_token), TEST_USERNAME).await;
    let team_id = server.team_id().await;
    let (_client, agent) = authorize_bound_agent(
        &server,
        AGENT_NAME,
        alice_token,
        &format!("{}/{TEST_USERNAME}/{personal_id}", server.mcp_resource),
        (TEST_USERNAME, None),
    )
    .await;
    let detail = format!("This tool is connected to {TEST_USERNAME}'s org only.");
    for (slug, id) in [("team", team_id), ("nobody", Uuid::now_v7().to_string())] {
        let path = api(&format!("/namespaces/{slug}"));
        for response in [
            request(&server, &agent, Method::GET, &path, Value::Null).await,
            bound_mcp(&server, &agent, slug, &id).await,
        ] {
            assert_eq!(response.json::<Value>().await.unwrap()["detail"], detail);
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn agent_token_at_another_org_names_its_org() {
    let server = two_people().await;
    let agent = server.authorize_agent(AGENT_NAME).await.tokens;
    let cli = server.tokens().await;
    let plain = "It doesn't exist or you don't have access.";
    for slug in [TEST_USERNAME, "nobody"] {
        for path in [
            api(&format!("/namespaces/{slug}")),
            api(&format!("/namespaces/{slug}/agents")),
        ] {
            let problem = assert_problem(
                request(&server, &agent, Method::GET, &path, Value::Null).await,
                StatusCode::NOT_FOUND,
                "not_found.generic",
            )
            .await;
            assert_eq!(problem["exit_code"], 4);
            assert_eq!(problem["detail"], "This tool is connected to Team only.");
        }
    }
    for (tokens, slug) in [(&agent, "Bad_Slug"), (&cli, "bob")] {
        for path in [
            api(&format!("/namespaces/{slug}")),
            api(&format!("/namespaces/{slug}/agents")),
        ] {
            let problem = assert_problem(
                request(&server, tokens, Method::GET, &path, Value::Null).await,
                StatusCode::NOT_FOUND,
                "not_found.generic",
            )
            .await;
            assert_eq!(problem["exit_code"], 4);
            assert_eq!(problem["detail"], plain);
        }
    }
    server.stop().await;
}
