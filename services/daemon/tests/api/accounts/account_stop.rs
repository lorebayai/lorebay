use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::accounts::database_accounts::{
    join_ren, restart_on_database_accounts, restart_on_database_accounts_with, sign_in_ren,
};
use crate::accounts::device_sign_in::{codes, decide, exchange};
use crate::accounts::oauth_token::assert_oauth_error;
use crate::accounts::server_admins::person;
use crate::helpers::{
    DEVICE_A, NAMESPACE, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem,
    create_password_session_for, list, login, namespace_path,
};

const PERSONAL: &str = "ren";
const STOPPED_DETAIL: &str = "This account was stopped on this server.";

struct Credentials {
    browser: Value,
    org_cli: Value,
    personal_cli: Value,
    agent_client_id: String,
    org_agent: Value,
    personal_agent: Value,
}

#[tokio::test]
async fn removed_person_account_is_stopped_everywhere() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let (browser, ren_id) = join_ren(&server).await;
    let ren = issue_credentials(&server, browser).await;

    let removed = server
        .json(
            Method::DELETE,
            &namespace_path(&format!("/people/{ren_id}")),
            json!({"confirm": true}),
            alice["access_token"].as_str(),
        )
        .await;
    assert_eq!(removed.status(), StatusCode::OK);

    assert_person_refused(&server, &ren).await;
    assert_agent_refused(&server, &ren).await;
    let people = list(&server, &alice, &namespace_path("/people")).await;
    assert_eq!(people.as_array().unwrap().len(), 1);
    assert_eq!(people[0]["username"], TEST_USERNAME);
    server.stop().await;
}

#[tokio::test]
async fn adding_a_former_member_back_lifts_the_stop() {
    let server = Server::configured_with_users(
        &[("survivor", TEST_PASSWORD), (TEST_USERNAME, TEST_PASSWORD)],
        |_| {},
    )
    .await;
    let session = create_password_session_for(&server, TEST_USERNAME, DEVICE_A).await;
    let personal_cli = cli_login_in(&server, &session, TEST_USERNAME).await;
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

#[tokio::test]
async fn returning_member_gets_no_setup_link_and_signs_in_with_old_password() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let (_, ren_id) = join_ren(&server).await;

    let added = remove_and_add_back(&server, &alice, &ren_id, "Ren").await;

    assert!(added.get("setup_link").is_none(), "{added}");
    assert_eq!(sign_in_ren(&server).await.status(), StatusCode::CREATED);
    server.stop().await;
}

#[tokio::test]
async fn returning_member_signed_in_before_the_account_switch_gets_no_setup_link() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), (PERSONAL, TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |_| {}).await;
    let alice = server.tokens().await;
    let ren = login(&server, PERSONAL).await;
    let people = list(&server, &alice, &namespace_path("/people")).await;
    let ren_id = person(&people, PERSONAL)["id"].as_str().unwrap().to_owned();
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let bearer = ren["access_token"].as_str();
    let path = namespace_path("/people");
    let before = server.json(Method::GET, &path, Value::Null, bearer).await;
    assert_eq!(before.status(), StatusCode::OK);

    let added = remove_and_add_back(&server, &alice, &ren_id, PERSONAL).await;

    assert!(added.get("setup_link").is_none(), "{added}");
    server.stop().await;
}

#[tokio::test]
async fn returning_member_whose_password_was_reset_gets_no_setup_link() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let (_, ren_id) = join_ren(&server).await;
    let directory = server.stop().await;
    let admins = [TEST_USERNAME, PERSONAL];
    let reset = |config: &mut Value| config["resets"] = json!([PERSONAL]);
    let server = restart_on_database_accounts_with(directory, &admins, reset).await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    assert_eq!(
        sign_in_ren(&server).await.status(),
        StatusCode::UNAUTHORIZED
    );

    let added = remove_and_add_back(&server, &alice, &ren_id, PERSONAL).await;

    assert!(added.get("setup_link").is_none(), "{added}");
    server.stop().await;
}

async fn remove_and_add_back(server: &Server, admin: &Value, id: &str, name: &str) -> Value {
    let person = namespace_path(&format!("/people/{id}"));
    let bearer = admin["access_token"].as_str();
    let confirm = json!({"confirm": true});
    let removed = server.json(Method::DELETE, &person, confirm, bearer).await;
    assert_eq!(removed.status(), StatusCode::OK);
    let people = namespace_path("/people");
    let added = server
        .json(Method::POST, &people, json!({"name": name}), bearer)
        .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let added: Value = added.json().await.unwrap();
    assert_eq!(added["person"]["id"], id);
    added
}

async fn issue_credentials(server: &Server, browser: Value) -> Credentials {
    let org_cli = cli_login_in(server, &browser, NAMESPACE).await;
    let personal_cli = cli_login_in(server, &browser, PERSONAL).await;
    let client_id = server.register_client("stop test agent").await;
    let org_agent = agent_tokens_in(server, &client_id, &browser, NAMESPACE).await;
    let personal_agent = agent_tokens_in(server, &client_id, &browser, PERSONAL).await;
    Credentials {
        browser,
        org_cli,
        personal_cli,
        agent_client_id: client_id,
        org_agent,
        personal_agent,
    }
}

async fn assert_person_refused(server: &Server, ren: &Credentials) {
    assert_problem(
        sign_in_ren(server).await,
        StatusCode::UNAUTHORIZED,
        "sign_in.failed",
    )
    .await;
    let profile = server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(ren.browser["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_stopped_problem(profile).await;
    let refreshed = server
        .refresh(ren.browser["refresh_token"].as_str().unwrap())
        .await;
    assert_stopped_problem(refreshed).await;
    assert_cli_refused(server, ren).await;
}

async fn assert_cli_refused(server: &Server, ren: &Credentials) {
    let people = server
        .json(
            Method::GET,
            &format!("/v1/namespaces/{PERSONAL}/people"),
            Value::Null,
            ren.personal_cli["access_token"].as_str(),
        )
        .await;
    assert_stopped_problem(people).await;
    let personal_refresh = ren.personal_cli["refresh_token"].as_str().unwrap();
    let org_refresh = ren.org_cli["refresh_token"].as_str().unwrap();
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

async fn assert_agent_refused(server: &Server, ren: &Credentials) {
    let spaces = server
        .json(
            Method::GET,
            &format!("/v1/namespaces/{PERSONAL}/spaces"),
            Value::Null,
            ren.personal_agent["access_token"].as_str(),
        )
        .await;
    assert_stopped_problem(spaces).await;
    assert_oauth_error(
        server
            .refresh_oauth(
                &ren.agent_client_id,
                ren.personal_agent["refresh_token"].as_str().unwrap(),
            )
            .await,
        "access_denied",
    )
    .await;
    assert_oauth_error(
        server
            .refresh_oauth(
                &ren.agent_client_id,
                ren.org_agent["refresh_token"].as_str().unwrap(),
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
                ren.org_agent["access_token"].as_str(),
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

pub(crate) async fn cli_login_in(server: &Server, session: &Value, namespace: &str) -> Value {
    let codes = codes(server).await;
    let decision = decide(server, &codes, session, "confirm", Some(namespace)).await;
    assert_eq!(decision.status(), StatusCode::OK);
    let tokens = exchange(server, "lorebay-cli", &codes).await;
    assert_eq!(tokens.status(), StatusCode::OK);
    tokens.json().await.unwrap()
}

pub(crate) async fn agent_tokens_in(
    server: &Server,
    client_id: &str,
    session: &Value,
    namespace: &str,
) -> Value {
    let id = server
        .namespace_id(Some(session["access_token"].as_str().unwrap()), namespace)
        .await;
    let resource = format!("{}/{namespace}/{id}", server.mcp_resource);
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
