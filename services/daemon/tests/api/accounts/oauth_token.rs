use chrono::{TimeDelta, Utc};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, PKCE_VERIFIER, REDIRECT_URI, Server, TEST_USERNAME, agents_path, api, assert_problem,
    create_password_session_ok, create_space, decode_claims, list_page, list_response,
    namespace_path, namespace_space_path, oauth,
};

mod postgres;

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
async fn exchange_code_fails_when_code_verifier_does_not_match() {
    let server = Server::start().await;
    let client = server.register_client("Example client").await;
    let code = server.approve_code(&client).await;
    let mut form = exchange_form(&client, &code);
    form[4].1 = "wrong-verifier-that-is-still-valid-and-long-enough";
    assert_oauth_error(server.token_request(&form).await, "invalid_grant").await;
    assert_tokens(server.exchange_code(&client, &code).await).await;
    server.stop().await;
}

#[tokio::test]
async fn exchange_code_fails_when_code_was_already_exchanged() {
    let server = Server::start().await;
    let client = server.register_client("Example client").await;
    let code = server.approve_code(&client).await;
    let (first, second) = tokio::join!(
        server.exchange_code(&client, &code),
        server.exchange_code(&client, &code),
    );
    let (accepted, refused) = if first.status().is_success() {
        (first, second)
    } else {
        (second, first)
    };
    assert_tokens(accepted).await;
    assert_oauth_error(refused, "invalid_grant").await;
    assert_oauth_error(server.exchange_code(&client, &code).await, "invalid_grant").await;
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
async fn exchange_code_fails_when_redirect_uri_differs() {
    let server = Server::start().await;
    let client = server.register_client("Example client").await;
    let code = server.approve_code(&client).await;
    let mut form = exchange_form(&client, &code);
    form[3].1 = "http://127.0.0.1:46138/callback";
    assert_oauth_error(server.token_request(&form).await, "invalid_grant").await;
    assert_tokens(server.exchange_code(&client, &code).await).await;
    server.stop().await;
}

#[tokio::test]
async fn exchanges_do_not_reserve_or_collide_on_agent_names() {
    let server = Server::start().await;
    let first = server.register_client(AGENT_NAME).await;
    let second = server.register_client(AGENT_NAME).await;
    let first_code = server.approve_code(&first).await;
    let second_code = server.approve_code(&second).await;
    let tokens = assert_tokens(server.exchange_code(&first, &first_code).await).await;
    assert_tokens(server.exchange_code(&second, &second_code).await).await;
    assert!(server.agent_names(&server.tokens().await).await.is_empty());
    let refreshed = assert_tokens(
        server
            .refresh_oauth(&first, tokens["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    assert_eq!(claims(&tokens)["sid"], claims(&refreshed)["sid"]);
    server.stop().await;
}

#[tokio::test]
async fn join_rejects_an_overlong_name_after_zero_agent_exchange() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let client = server.register_client(AGENT_NAME).await;
    let code = server
        .approve_code_for(&client, person["access_token"].as_str().unwrap(), None)
        .await;
    let tool = assert_tokens(server.exchange_code(&client, &code).await).await;
    let space = create_space(&server, &person, "Team").await;
    let prompt = list_page(
        &server,
        &person,
        &format!(
            "{}/join-prompt?tool=other",
            namespace_space_path(space["id"].as_str().unwrap())
        ),
        &[],
    )
    .await;
    let response = server
        .json(
            Method::POST,
            &format!("{}/join", namespace_space_path("team")),
            json!({"name":"P".repeat(101),"code":prompt["join_code"]}),
            tool["access_token"].as_str(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let problem: Value = response.json().await.unwrap();
    assert_eq!(problem["code"], "validation.failed");
    assert_eq!(problem["errors"][0]["field"], "name");
    assert!(server.agent_names(&person).await.is_empty());
    server.stop().await;
}

#[tokio::test]
async fn exchange_code_fails_when_client_differs() {
    let server = Server::start().await;
    let client = server.register_client("Example client").await;
    let other = server.register_client("Other client").await;
    let code = server.approve_code(&client).await;
    for wrong_client in [other.as_str(), CLI_CLIENT, "unknown-client"] {
        assert_oauth_error(
            server.exchange_code(wrong_client, &code).await,
            "invalid_grant",
        )
        .await;
    }
    assert_tokens(server.exchange_code(&client, &code).await).await;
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
async fn refresh_token_ends_agent_sign_in_when_refresh_token_was_already_exchanged() {
    let server = Server::start().await;
    let agent = server.authorize_agent("Build agent").await;
    let other = server.register_client("Other client").await;
    let mut tokens = agent.tokens;
    for client in [
        agent.client_id.as_str(),
        other.as_str(),
        CLI_CLIENT,
        "unknown-client",
    ] {
        let prior_refresh = tokens["refresh_token"].as_str().unwrap();
        let refreshed =
            assert_tokens(server.refresh_oauth(&agent.client_id, prior_refresh).await).await;
        if client == agent.client_id {
            let grace = assert_tokens(server.refresh_oauth(client, prior_refresh).await).await;
            assert_eq!(grace["refresh_token"], refreshed["refresh_token"]);
        } else {
            assert_oauth_error(
                server.refresh_oauth(client, prior_refresh).await,
                "invalid_grant",
            )
            .await;
        }
        server.age_rotated_at(prior_refresh).await;
        assert_oauth_error(
            server.refresh_oauth(client, prior_refresh).await,
            "invalid_grant",
        )
        .await;
        assert_oauth_error(
            server
                .refresh_oauth(
                    &agent.client_id,
                    refreshed["refresh_token"].as_str().unwrap(),
                )
                .await,
            "invalid_grant",
        )
        .await;
        let code = server.approve_code(&agent.client_id).await;
        tokens = assert_tokens(server.exchange_code(&agent.client_id, &code).await).await;
        assert_ne!(claims(&tokens)["sid"], claims(&refreshed)["sid"]);
    }
    server.stop().await;
}

#[tokio::test]
async fn refresh_token_renews_person_sign_in_when_client_is_cli() {
    let server = Server::start().await;
    let mut tokens = server.tokens().await;
    let oldest_refresh = tokens["refresh_token"].as_str().unwrap().to_owned();
    for _ in 0..2 {
        let deadline = (Utc::now() + TimeDelta::hours(1)).fixed_offset();
        server
            .set_timestamp_by_hash(
                ("person_sign_in", "refresh_token_hash", "expires_at"),
                tokens["refresh_token"].as_str().unwrap(),
                deadline,
            )
            .await;
        let refreshed = assert_tokens(
            server
                .refresh_oauth(CLI_CLIENT, tokens["refresh_token"].as_str().unwrap())
                .await,
        )
        .await;
        assert_ne!(refreshed["refresh_token"], tokens["refresh_token"]);
        assert_ne!(refreshed["access_token"], tokens["access_token"]);
        assert_eq!(claims(&refreshed)["sid"], claims(&tokens)["sid"]);
        // Lapses the replaced token's record and any sign-in the refresh left unrenewed.
        for table in ["person_sign_in", "refresh_token_history"] {
            server.lapse_through(table, "expires_at", deadline).await;
        }
        assert_person(&server, &refreshed).await;
        tokens = refreshed;
    }
    assert_oauth_error(
        server.refresh_oauth(CLI_CLIENT, &oldest_refresh).await,
        "invalid_grant",
    )
    .await;
    assert_person(&server, &tokens).await;
    assert_tokens(
        server
            .refresh_oauth(CLI_CLIENT, tokens["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn refresh_token_ends_person_sign_in_when_cli_refresh_token_was_already_exchanged() {
    let server = Server::start().await;
    let other = server.register_client("Other client").await;
    let independent = server.tokens().await;
    for client in [CLI_CLIENT, other.as_str(), "unknown-client"] {
        let tokens = server.tokens().await;
        let refreshed = assert_tokens(
            server
                .refresh_oauth(CLI_CLIENT, tokens["refresh_token"].as_str().unwrap())
                .await,
        )
        .await;
        assert_person(&server, &refreshed).await;
        let prior_refresh = tokens["refresh_token"].as_str().unwrap();
        if client == CLI_CLIENT {
            let grace = assert_tokens(server.refresh_oauth(client, prior_refresh).await).await;
            assert_eq!(grace["refresh_token"], refreshed["refresh_token"]);
        } else {
            assert_oauth_error(
                server.refresh_oauth(client, prior_refresh).await,
                "invalid_grant",
            )
            .await;
        }
        server.age_rotated_at(prior_refresh).await;
        assert_oauth_error(
            server.refresh_oauth(client, prior_refresh).await,
            "invalid_grant",
        )
        .await;
        assert_eq!(
            server
                .log_out(refreshed["access_token"].as_str())
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
        assert_oauth_error(
            server
                .refresh_oauth(CLI_CLIENT, refreshed["refresh_token"].as_str().unwrap())
                .await,
            "invalid_grant",
        )
        .await;
        assert_person(&server, &independent).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn refresh_token_ends_person_sign_in_when_refreshes_race() {
    let server = Server::start().await;
    let tokens = server.tokens().await;
    let refresh = tokens["refresh_token"].as_str().unwrap();
    let (first, second) = tokio::join!(
        server.refresh_oauth(CLI_CLIENT, refresh),
        server.refresh_oauth(CLI_CLIENT, refresh),
    );
    assert_eq!(first.status(), StatusCode::OK);
    let first_tokens = first.json::<Value>().await.unwrap();
    let renewed = assert_tokens(second).await;
    assert_eq!(first_tokens["refresh_token"], renewed["refresh_token"]);
    server.age_rotated_at(refresh).await;
    assert_eq!(
        server.refresh(refresh).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    for credentials in [&tokens, &renewed] {
        assert_eq!(
            server
                .log_out(credentials["access_token"].as_str())
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert_oauth_error(
        server
            .refresh_oauth(CLI_CLIENT, renewed["refresh_token"].as_str().unwrap())
            .await,
        "invalid_grant",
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
async fn refresh_token_fails_when_client_differs() {
    let server = Server::start().await;
    let agent = server.authorize_agent("Build agent").await;
    let other = server.register_client("Other client").await;
    let refresh = agent.tokens["refresh_token"].as_str().unwrap();
    for client in [other.as_str(), CLI_CLIENT, "unknown-client"] {
        assert_oauth_error(server.refresh_oauth(client, refresh).await, "invalid_grant").await;
    }
    assert_tokens(server.refresh_oauth(&agent.client_id, refresh).await).await;
    let tokens = server.tokens().await;
    let refresh = tokens["refresh_token"].as_str().unwrap();
    assert_oauth_error(
        server.refresh_oauth(&agent.client_id, refresh).await,
        "invalid_grant",
    )
    .await;
    let renewed = assert_tokens(server.refresh_oauth(CLI_CLIENT, refresh).await).await;
    assert_person(&server, &renewed).await;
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

async fn assert_unknown_code_grants(server: &Server, client: &str, resources: &[&str]) {
    for resource in resources {
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", "unknown-code"),
            ("redirect_uri", REDIRECT_URI),
            ("code_verifier", PKCE_VERIFIER),
            ("resource", resource),
        ];
        assert_oauth_error(server.token_request(&form).await, "invalid_grant").await;
    }
}

async fn assert_refresh_resource_checks(
    server: &Server,
    client: &str,
    tokens: &Value,
    issuer: &str,
    nobody: &str,
) {
    let refresh_tok = tokens["refresh_token"].as_str().unwrap();
    for bad in ["https://untrusted.invalid/mcp", nobody] {
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", client),
            ("refresh_token", refresh_tok),
            ("resource", bad),
        ];
        assert_oauth_error(server.token_request(&form).await, "invalid_target").await;
    }
    let renewed = assert_tokens(
        server
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", client),
                ("refresh_token", refresh_tok),
                ("resource", issuer),
            ])
            .await,
    )
    .await;
    assert_tokens(
        server
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", client),
                ("refresh_token", renewed["refresh_token"].as_str().unwrap()),
            ])
            .await,
    )
    .await;
}

#[tokio::test]
async fn token_grants_fail_when_resource_is_not_lorebay() {
    let server = Server::configured(|config| {
        config["release"]["personal_spaces"] = json!(true);
    })
    .await;
    let client = server.register_client("Example client").await;
    let code = server.approve_code(&client).await;
    let nobody = format!("{}/nobody/{}", server.mcp_resource, Uuid::now_v7());
    let team = format!("{}/team/{}", server.mcp_resource, server.team_id().await);
    let slug_only = format!("{}/team", server.mcp_resource);
    let mut form = exchange_form(&client, &code);
    for bad in ["https://untrusted.invalid/mcp", "", &nobody, &slug_only] {
        form.push(("resource", bad));
        assert_oauth_error(server.token_request(&form).await, "invalid_target").await;
        form.pop();
    }
    assert_unknown_code_grants(&server, &client, &[&team, &nobody]).await;
    let issuer = format!("http://{}/api", server.address);
    form.push(("resource", &issuer));
    let tokens = assert_tokens(server.token_request(&form).await).await;
    let team_client = server.register_client("Team resource").await;
    let team_code = server.approve_code(&team_client).await;
    let mut team_form = exchange_form(&team_client, &team_code);
    team_form.push(("resource", &team));
    let team_tokens = assert_tokens(server.token_request(&team_form).await).await;
    assert_refresh_resource_checks(&server, &client, &tokens, &issuer, &nobody).await;
    assert_tokens(
        server
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", &team_client),
                (
                    "refresh_token",
                    team_tokens["refresh_token"].as_str().unwrap(),
                ),
                ("resource", &team),
            ])
            .await,
    )
    .await;
    let scoped = server.register_client("Scoped").await;
    assert_mismatched_namespace_token_grant(&server, &scoped).await;
    server.stop().await;
}

async fn assert_mismatched_namespace_token_grant(server: &Server, client: &str) {
    let person = create_password_session_ok(server, DEVICE_A).await;
    let person_token = person["access_token"].as_str().unwrap();
    let team_id = server.namespace_id(Some(person_token), "team").await;
    let alice_id = server.namespace_id(Some(person_token), "alice").await;
    let team = format!("{}/team/{team_id}", server.mcp_resource);
    let personal = format!("{}/alice/{alice_id}", server.mcp_resource);
    let code = server
        .approve_code_for(client, person_token, Some(&team))
        .await;
    let mut mismatch_code = exchange_form(client, &code);
    mismatch_code.push(("resource", &personal));
    assert_oauth_error(server.token_request(&mismatch_code).await, "invalid_target").await;
    let mut matching_code = exchange_form(client, &code);
    matching_code.push(("resource", &team));
    let tokens = assert_tokens(server.token_request(&matching_code).await).await;
    let refresh = tokens["refresh_token"].as_str().unwrap();
    assert_oauth_error(
        server
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", client),
                ("refresh_token", refresh),
                ("resource", &personal),
            ])
            .await,
        "invalid_target",
    )
    .await;
    let rotated = assert_tokens(
        server
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", client),
                ("refresh_token", refresh),
                ("resource", &team),
            ])
            .await,
    )
    .await;
    assert_mismatched_replay_preserves_sign_in(
        server,
        client,
        refresh,
        rotated["refresh_token"].as_str().unwrap(),
    )
    .await;
    let cli = server.tokens().await;
    assert_mismatched_replay_preserves_cli_sign_in(server, &cli).await;
    assert_mismatched_device_poll_preserves_interval().await;
}

async fn assert_mismatched_replay_preserves_sign_in(
    server: &Server,
    client: &str,
    prior_refresh: &str,
    current_refresh: &str,
) {
    let person = create_password_session_ok(server, DEVICE_A).await;
    let person_token = person["access_token"].as_str().unwrap();
    let team_id = server.namespace_id(Some(person_token), "team").await;
    let alice_id = server.namespace_id(Some(person_token), "alice").await;
    let team = format!("{}/team/{team_id}", server.mcp_resource);
    let personal = format!("{}/alice/{alice_id}", server.mcp_resource);
    assert_oauth_error(
        server
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", client),
                ("refresh_token", prior_refresh),
                ("resource", &personal),
            ])
            .await,
        "invalid_target",
    )
    .await;
    assert_tokens(
        server
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", client),
                ("refresh_token", current_refresh),
                ("resource", &team),
            ])
            .await,
    )
    .await;
}

async fn assert_mismatched_replay_preserves_cli_sign_in(server: &Server, person: &Value) {
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let browser_token = browser["access_token"].as_str().unwrap();
    let team_id = server.namespace_id(Some(browser_token), "team").await;
    let alice_id = server.namespace_id(Some(browser_token), "alice").await;
    let team = format!("{}/team/{team_id}", server.mcp_resource);
    let personal = format!("{}/alice/{alice_id}", server.mcp_resource);
    let prior_refresh = person["refresh_token"].as_str().unwrap();
    let rotated = assert_tokens(server.refresh_oauth(CLI_CLIENT, prior_refresh).await).await;
    let current_refresh = rotated["refresh_token"].as_str().unwrap();
    assert_oauth_error(
        server
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", CLI_CLIENT),
                ("refresh_token", prior_refresh),
                ("resource", &personal),
            ])
            .await,
        "invalid_target",
    )
    .await;
    assert_tokens(
        server
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", CLI_CLIENT),
                ("refresh_token", current_refresh),
                ("resource", &team),
            ])
            .await,
    )
    .await;
}

async fn assert_mismatched_device_poll_preserves_interval() {
    let server = Server::configured(|config| {
        config["identity"]["device_request_lifetime_seconds"] = json!(3_601);
        config["identity"]["device_poll_interval_seconds"] = json!(3_600);
        config["release"]["personal_spaces"] = json!(true);
    })
    .await;
    let person = create_password_session_ok(&server, DEVICE_A).await;
    let device = request_device_code(&server).await;
    let device_code = device["device_code"].as_str().unwrap();
    assert_oauth_error(
        poll_device(&server, device_code, None).await,
        "authorization_pending",
    )
    .await;
    let decision = server
        .internal(
            Method::POST,
            &format!(
                "/v1/me/device-requests/{}",
                device["user_code"].as_str().unwrap()
            ),
            "127.0.0.1",
        )
        .bearer_auth(person["access_token"].as_str().unwrap())
        .json(&json!({"decision": "confirm", "namespace": "team"}))
        .send()
        .await
        .unwrap();
    assert_eq!(decision.status(), StatusCode::OK);
    server
        .expire_oauth_credential("device_sign_in_request", "last_polled_at")
        .await;
    let person_token = person["access_token"].as_str().unwrap();
    let team_id = server.namespace_id(Some(person_token), "team").await;
    let alice_id = server.namespace_id(Some(person_token), "alice").await;
    let personal = format!("{}/alice/{alice_id}", server.mcp_resource);
    let team = format!("{}/team/{team_id}", server.mcp_resource);
    assert_oauth_error(
        poll_device(&server, device_code, Some(&personal)).await,
        "invalid_target",
    )
    .await;
    let tokens = assert_token_fields(poll_device(&server, device_code, Some(&team)).await).await;
    assert_eq!(tokens.as_object().unwrap().len(), 6);
    assert_eq!(tokens["namespace"], "team");
    assert_eq!(tokens["namespace_id"], team_id.as_str());
    server.stop().await;
}

async fn request_device_code(server: &Server) -> Value {
    server
        .client
        .post(format!("http://{}{}", server.address, oauth("/device")))
        .form(&[("client_id", CLI_CLIENT)])
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()
}

async fn poll_device(server: &Server, device_code: &str, resource: Option<&str>) -> Response {
    let mut form = vec![
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ("client_id", CLI_CLIENT),
        ("device_code", device_code),
    ];
    if let Some(resource) = resource {
        form.push(("resource", resource));
    }
    server.token_request(&form).await
}

#[tokio::test]
async fn exchange_code_fails_when_required_parameters_are_invalid() {
    let server = Server::start().await;
    let client = server.register_client("Example client").await;
    let code = server.approve_code(&client).await;
    for field in 0..5 {
        let mut form = exchange_form(&client, &code);
        form.remove(field);
        assert_oauth_error(server.token_request(&form).await, "invalid_request").await;
    }
    for verifier in [
        "too-short",
        "invalid-character-verifier-that-is-long-enough!",
    ] {
        let mut form = exchange_form(&client, &code);
        form[4].1 = verifier;
        assert_oauth_error(server.token_request(&form).await, "invalid_request").await;
    }
    let mut duplicate = exchange_form(&client, &code);
    duplicate.push(("client_id", &client));
    assert_oauth_error(server.token_request(&duplicate).await, "invalid_request").await;
    assert_tokens(server.token_request(&exchange_form(&client, &code)).await).await;
    server.stop().await;
}

#[tokio::test]
async fn token_grant_fails_when_grant_type_is_unsupported() {
    let server = Server::start().await;
    let client = server.register_client("Example client").await;
    assert_oauth_error(
        server
            .token_request(&[("grant_type", "client_credentials"), ("client_id", &client)])
            .await,
        "unsupported_grant_type",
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

fn exchange_form<'a>(client: &'a str, code: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("grant_type", "authorization_code"),
        ("client_id", client),
        ("code", code),
        ("redirect_uri", REDIRECT_URI),
        ("code_verifier", PKCE_VERIFIER),
    ]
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
async fn refresh_person_sign_in_ends_agent_sign_in_when_replaced_refresh_token_is_presented() {
    let server = Server::start().await;
    let agent = server.authorize_agent(AGENT_NAME).await;
    let independent = server.authorize_agent("Independent agent").await;
    assert_eq!(
        server
            .refresh(agent.tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let newest = refresh_twice(&server, &agent.client_id, &agent.tokens).await;
    let prior_refresh = agent.tokens["refresh_token"].as_str().unwrap();
    let unknown = server.refresh("unknown-refresh-token").await;
    assert_eq!(
        server.refresh(prior_refresh).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let newest = assert_tokens(
        server
            .refresh_oauth(&agent.client_id, newest["refresh_token"].as_str().unwrap())
            .await,
    )
    .await;
    server.age_rotated_at(prior_refresh).await;
    let replay = server.refresh(prior_refresh).await;
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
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
async fn refresh_token_fails_without_ending_agent_sign_in_when_replaced_refresh_token_has_expired()
{
    let server = Server::start().await;
    let agent = server.authorize_agent(AGENT_NAME).await;
    let newest = refresh_twice(&server, &agent.client_id, &agent.tokens).await;
    server
        .expire_oauth_credential("refresh_token_history", "expires_at")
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
    assert_eq!(
        server
            .refresh(agent.tokens["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_live(&server, &agent.client_id, &newest, StatusCode::FORBIDDEN).await;
    server.stop().await;
}

#[tokio::test]
async fn refresh_token_fails_without_ending_person_sign_in_when_replaced_refresh_token_has_expired()
{
    let server = Server::start().await;
    let original = server.tokens().await;
    let newest = refresh_twice(&server, CLI_CLIENT, &original).await;
    server
        .expire_oauth_credential("refresh_token_history", "expires_at")
        .await;
    assert_eq!(
        server
            .refresh(original["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_oauth_error(
        server
            .refresh_oauth(CLI_CLIENT, original["refresh_token"].as_str().unwrap())
            .await,
        "invalid_grant",
    )
    .await;
    assert_live(&server, CLI_CLIENT, &newest, StatusCode::OK).await;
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

#[tokio::test]
async fn exchange_code_keeps_agent_sign_in_when_replay_verifier_is_wrong() {
    let server = Server::start().await;
    let client = server.register_client(AGENT_NAME).await;
    let code = server.approve_code(&client).await;
    let tokens = assert_tokens(server.exchange_code(&client, &code).await).await;
    let mut form = exchange_form(&client, &code);
    form[4].1 = "wrong-verifier-that-is-still-valid-and-long-enough";
    assert_oauth_error(server.token_request(&form).await, "invalid_grant").await;
    assert_live(&server, &client, &tokens, StatusCode::UNPROCESSABLE_ENTITY).await;
    server.stop().await;
}

#[tokio::test]
async fn exchange_code_keeps_agent_sign_in_when_replay_binding_differs() {
    let server = Server::start().await;
    let client = server.register_client(AGENT_NAME).await;
    let other = server.register_client("Other client").await;
    let code = server.approve_code(&client).await;
    let tokens = assert_tokens(server.exchange_code(&client, &code).await).await;
    for (field, value) in [
        (1, other.as_str()),
        (1, "unknown-client"),
        (3, "http://127.0.0.1:46138/callback"),
    ] {
        let mut form = exchange_form(&client, &code);
        form[field].1 = value;
        assert_oauth_error(server.token_request(&form).await, "invalid_grant").await;
    }
    assert_live(&server, &client, &tokens, StatusCode::UNPROCESSABLE_ENTITY).await;
    server.stop().await;
}

#[tokio::test]
async fn exchange_code_keeps_agent_sign_in_when_exchanged_code_has_expired() {
    let server = Server::start().await;
    let client = server.register_client(AGENT_NAME).await;
    let code = server.approve_code(&client).await;
    let tokens = assert_tokens(server.exchange_code(&client, &code).await).await;
    server
        .expire_oauth_credential("oauth_code", "expires_at")
        .await;
    assert_oauth_error(server.exchange_code(&client, &code).await, "invalid_grant").await;
    assert_live(&server, &client, &tokens, StatusCode::UNPROCESSABLE_ENTITY).await;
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
        config["identity"]["agent_sign_in_limit"] = json!(1);
        config["identity"]["agent_sign_in_rate_limit"] = json!(10);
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
