use reqwest::{Method, Response, StatusCode};
use serde_json::Value;

use crate::accounts::device_sign_in::{codes, decide, exchange};
use crate::accounts::oauth_token::assert_oauth_error;
use crate::helpers::{
    DEVICE_A, NAMESPACE, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem,
    create_password_session_for, list, login, namespace_path, password_session,
};

const STOPPED_DETAIL: &str =
    "This account was stopped. Ask an owner or admin to add you back, or sign in again.";

struct AliceCredentials {
    browser: Value,
    org_cli: Value,
    personal_cli: Value,
    agent_client_id: String,
    org_agent: Value,
    personal_agent: Value,
}

#[tokio::test]
async fn removed_person_account_is_stopped_everywhere() {
    let server = Server::configured_with_users(
        &[("survivor", TEST_PASSWORD), (TEST_USERNAME, TEST_PASSWORD)],
        |_| {},
    )
    .await;
    let alice = issue_alice_credentials(&server).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("survivor", TEST_PASSWORD)]).await;

    assert_alice_person_refused(&server, &alice).await;
    assert_alice_agent_refused(&server, &alice).await;
    let survivor = login(&server, "survivor").await;
    let people = list(&server, &survivor, &namespace_path("/people")).await;
    assert_eq!(people.as_array().unwrap().len(), 1);
    assert_eq!(people[0]["username"], "survivor");
    server.stop().await;
}

#[tokio::test]
async fn adding_a_former_member_back_lifts_the_stop() {
    let server = Server::configured_with_users(
        &[("survivor", TEST_PASSWORD), (TEST_USERNAME, TEST_PASSWORD)],
        |_| {},
    )
    .await;
    let personal_cli = cli_login_in(&server, TEST_USERNAME, TEST_USERNAME).await;
    let ended_browser = create_password_session_for(&server, TEST_USERNAME, DEVICE_A).await;

    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("survivor", TEST_PASSWORD)]).await;
    assert_stopped_problem(
        server
            .json(
                Method::GET,
                &format!("/v1/namespaces/{TEST_USERNAME}/people"),
                Value::Null,
                personal_cli["access_token"].as_str(),
            )
            .await,
    )
    .await;

    let directory = server.stop().await;
    let server = Server::restart_with_users(
        directory,
        &[("survivor", TEST_PASSWORD), (TEST_USERNAME, "new password")],
    )
    .await;
    let restored = server
        .json(
            Method::GET,
            &format!("/v1/namespaces/{TEST_USERNAME}/people"),
            Value::Null,
            personal_cli["access_token"].as_str(),
        )
        .await;
    assert_eq!(restored.status(), StatusCode::OK);
    let refreshed = server
        .refresh_oauth(
            "lorebay-cli",
            personal_cli["refresh_token"].as_str().unwrap(),
        )
        .await;
    assert_eq!(refreshed.status(), StatusCode::OK);
    assert_problem(
        server
            .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
            .bearer_auth(ended_browser["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
    server.stop().await;
}

async fn issue_alice_credentials(server: &Server) -> AliceCredentials {
    let browser = create_password_session_for(server, TEST_USERNAME, DEVICE_A).await;
    let org_cli = cli_login_in(server, TEST_USERNAME, NAMESPACE).await;
    let personal_cli = cli_login_in(server, TEST_USERNAME, TEST_USERNAME).await;
    let client_id = server.register_client("stop test agent").await;
    let org_agent = agent_tokens_in(server, &client_id, &browser, NAMESPACE).await;
    let personal_agent = agent_tokens_in(server, &client_id, &browser, TEST_USERNAME).await;
    AliceCredentials {
        browser,
        org_cli,
        personal_cli,
        agent_client_id: client_id,
        org_agent,
        personal_agent,
    }
}

async fn assert_alice_person_refused(server: &Server, alice: &AliceCredentials) {
    assert_problem(
        server
            .create_session(
                "127.0.0.1",
                Some(DEVICE_A),
                None,
                password_session(TEST_USERNAME, TEST_PASSWORD),
            )
            .await,
        StatusCode::UNAUTHORIZED,
        "sign_in.failed",
    )
    .await;
    let profile = server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(alice.browser["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_stopped_problem(profile).await;
    let refreshed = server
        .refresh(alice.browser["refresh_token"].as_str().unwrap())
        .await;
    assert_stopped_problem(refreshed).await;
    assert_alice_cli_refused(server, alice).await;
}

async fn assert_alice_cli_refused(server: &Server, alice: &AliceCredentials) {
    let people_path = format!("/v1/namespaces/{TEST_USERNAME}/people");
    let people = server
        .json(
            Method::GET,
            &people_path,
            Value::Null,
            alice.personal_cli["access_token"].as_str(),
        )
        .await;
    assert_stopped_problem(people).await;
    let personal_refresh = alice.personal_cli["refresh_token"].as_str().unwrap();
    let org_refresh = alice.org_cli["refresh_token"].as_str().unwrap();
    assert_oauth_error(
        server.refresh_oauth("lorebay-cli", personal_refresh).await,
        "access_denied",
    )
    .await;
    assert_oauth_error(
        server.refresh_oauth("lorebay-cli", org_refresh).await,
        "invalid_grant",
    )
    .await;
}

async fn assert_alice_agent_refused(server: &Server, alice: &AliceCredentials) {
    assert_oauth_error(
        server
            .refresh_oauth(
                &alice.agent_client_id,
                alice.personal_agent["refresh_token"].as_str().unwrap(),
            )
            .await,
        "access_denied",
    )
    .await;
    assert_oauth_error(
        server
            .refresh_oauth(
                &alice.agent_client_id,
                alice.org_agent["refresh_token"].as_str().unwrap(),
            )
            .await,
        "invalid_grant",
    )
    .await;
    let body = assert_problem(
        server
            .json(
                Method::GET,
                &namespace_path("/spaces"),
                Value::Null,
                alice.org_agent["access_token"].as_str(),
            )
            .await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    assert!(
        body["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("removed from Team"),
        "{body}"
    );
}

async fn assert_stopped_problem(response: Response) {
    let body = assert_problem(response, StatusCode::UNAUTHORIZED, "caller.account_stopped").await;
    assert_eq!(body["detail"], STOPPED_DETAIL);
}

async fn cli_login_in(server: &Server, username: &str, namespace: &str) -> Value {
    let session = create_password_session_for(server, username, DEVICE_A).await;
    let codes = codes(server).await;
    let decision = decide(server, &codes, &session, "confirm", Some(namespace)).await;
    assert_eq!(decision.status(), StatusCode::OK);
    let tokens = exchange(server, "lorebay-cli", &codes).await;
    assert_eq!(tokens.status(), StatusCode::OK);
    tokens.json().await.unwrap()
}

async fn agent_tokens_in(
    server: &Server,
    client_id: &str,
    session: &Value,
    namespace: &str,
) -> Value {
    let resource = format!("{}/{namespace}", server.mcp_resource);
    let code = server
        .approve_code_for(
            client_id,
            session["access_token"].as_str().unwrap(),
            Some(&resource),
        )
        .await;
    let response = server.exchange_code(client_id, &code).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}
