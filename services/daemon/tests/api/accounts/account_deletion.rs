use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

use super::database_accounts::{join_ren, restart_on_database_accounts, sign_in_ren};
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, TEST_TIMEOUT, TEST_USERNAME, assert_problem,
    create_password_session_ok, create_space, exchange_client_with, join_agent_in_space,
    namespace_path, namespace_space_path, request, web_page,
};
use crate::live::{Events, events};
use crate::tasks::helpers::{SPACE, create, tasks_path};

const DEVICE_B: &str = "Dw4NDAsKCQgHBgUEAwIBAAECAwQFBgcICQoLDA0ODxA";
const REN_PASSWORD: &str = "password for the fixture";
const REN_NEW_PASSWORD: &str = "a brand new password for ren";

#[tokio::test]
async fn password_change_through_daemon_ends_other_browsers_and_replays() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let (ren_a, _) = join_ren(&server).await;
    let token_a = ren_a["access_token"].as_str().unwrap();
    let ren_b = sign_in_ren_json(&server, DEVICE_B, REN_PASSWORD).await;
    let token_b = ren_b["access_token"].as_str().unwrap();

    let key = Uuid::now_v7().to_string();
    let challenge =
        fresh_challenge(patch_password(&server, token_a, &key, REN_NEW_PASSWORD).await).await;
    assert_eq!(
        sign_in_ren_on(&server, DEVICE_A, REN_PASSWORD)
            .await
            .status(),
        StatusCode::CREATED
    );
    let fresh = sign_in_ren_with_challenge(&server, challenge).await;
    let fresh_token = fresh["access_token"].as_str().unwrap();
    let changed = patch_password(&server, fresh_token, &key, REN_NEW_PASSWORD).await;
    assert_eq!(changed.status(), StatusCode::OK);
    let done: Value = changed.json().await.unwrap();
    assert_eq!(done["outcome"], "done");
    assert!(done["ended"]["browsers"].as_u64().unwrap() >= 1);

    let ren_c = sign_in_ren_json(&server, DEVICE_B, REN_NEW_PASSWORD).await;
    let token_c = ren_c["access_token"].as_str().unwrap();
    let replay = patch_password(&server, fresh_token, &key, REN_NEW_PASSWORD).await;
    assert_eq!(replay.status(), StatusCode::OK);
    assert_eq!(replay.json::<Value>().await.unwrap(), done);

    assert_problem(
        profile(&server, token_b).await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
    assert_eq!(profile(&server, token_c).await.status(), StatusCode::OK);
    assert_eq!(
        profile(&server, alice["access_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn delete_own_account_previews_refuses_mismatch_deletes_and_stops_browsers() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let (ren, _) = join_ren(&server).await;
    let ren_tok = ren["access_token"].as_str().unwrap();

    assert_delete_preview_and_mismatch(&server, ren_tok).await;
    let key = Uuid::now_v7().to_string();
    let challenge =
        fresh_challenge(delete_account(&server, ren_tok, &key, "ren@example.com").await).await;
    let fresh = sign_in_ren_with_challenge(&server, challenge).await;
    let fresh_tok = fresh["access_token"].as_str().unwrap();

    let deleted = delete_account(&server, fresh_tok, &key, "ren@example.com").await;
    assert_eq!(deleted.status(), StatusCode::OK);
    let body: Value = deleted.json().await.unwrap();
    assert_eq!(body["outcome"], "done");
    assert!(body["deletion_started_at"].is_string());

    assert_deleted_refusals(&server, ren_tok, fresh_tok, &key).await;
    assert_eq!(
        profile(&server, alice["access_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    server.stop().await;
}

#[tokio::test]
async fn claim_returned_task_succeeds_after_sponsor_deletes_account() {
    let server = Server::start().await;
    let owner = server.tokens().await;
    let owner_web = create_password_session_ok(&server, DEVICE_A).await;
    let server = restart_on_database_accounts(server.stop().await, &[TEST_USERNAME]).await;
    let (ren, ren_id) = join_ren(&server).await;
    let path = returned_report(&server, &owner, &ren).await;
    let replacement = connect_report_agent(&server, &owner_web, "Replacement").await;
    let mut changes = events(
        &server,
        &owner_web,
        &format!("{}/changes", namespace_space_path(SPACE)),
    )
    .await
    .unwrap();

    let token = ren["access_token"].as_str().unwrap();
    let deletion_key = Uuid::now_v7().to_string();
    let challenge =
        fresh_challenge(delete_account(&server, token, &deletion_key, "ren@example.com").await)
            .await;
    let fresh = sign_in_ren_with_challenge(&server, challenge).await;
    let token = fresh["access_token"].as_str().unwrap();
    let deletion = delete_account(&server, token, &deletion_key, "ren@example.com").await;
    assert_eq!(deletion.status(), StatusCode::OK);
    assert_eq!(deletion.json::<Value>().await.unwrap()["outcome"], "done");

    wait_for_departure(&server, &owner_web, &mut changes, &ren_id).await;
    let task = web_page(&server, &owner_web, &path, &[]).await;
    assert_eq!(task["agent_active"], false);
    assert_eq!(task["sponsor_can_rework"], false);
    let claimed = request(
        &server,
        &replacement,
        Method::POST,
        &format!("{path}/claim"),
        json!({}),
    )
    .await;
    assert_eq!(claimed.status(), StatusCode::OK);
    assert_eq!(claimed.json::<Value>().await.unwrap()["attempt"], 2);
    server.stop().await;
}

async fn wait_for_departure(
    server: &Server,
    reader: &Value,
    changes: &mut Events,
    person_id: &str,
) {
    let people = namespace_path("/people");
    timeout(TEST_TIMEOUT, async {
        loop {
            let page = web_page(server, reader, &people, &[("former", "true")]).await;
            if page["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|person| person["id"] == person_id && person["left"] == true)
            {
                break;
            }
            changes.hint("space", "members").await.unwrap();
        }
    })
    .await
    .expect("the deleted sponsor is listed as a former member");
}

async fn returned_report(server: &Server, owner: &Value, ren: &Value) -> String {
    create_space(server, owner, "Team").await;
    let members = format!("{}/members", namespace_space_path(SPACE));
    let added = request(
        server,
        owner,
        Method::POST,
        &members,
        json!({"person":"ren","role":"contributor"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let agent = connect_report_agent(server, ren, "Research agent").await;
    let task = create(server, &agent, SPACE, "Check the report").await;
    let key = task["key"].as_str().unwrap();
    let path = format!("{}/{key}", tasks_path());
    let finished = request(
        server,
        &agent,
        Method::POST,
        &format!("{path}/finish"),
        json!({"state":"done","result":{"headline":"Report checked"}}),
    )
    .await;
    assert_eq!(finished.status(), StatusCode::OK);
    let returned = request(
        server,
        owner,
        Method::POST,
        &format!("{path}/return"),
        json!({"version":1,"review_revision":0,"reason":"Add the source"}),
    )
    .await;
    assert_eq!(returned.status(), StatusCode::OK);
    path
}

async fn connect_report_agent(server: &Server, sponsor: &Value, name: &str) -> Value {
    let client = server.register_client(name).await;
    let agent = exchange_client_with(server, &client, sponsor, REDIRECT_URI, Some(false)).await;
    join_agent_in_space(server, sponsor, &agent, server.space_id(), name).await;
    agent
}

#[tokio::test]
async fn disabled_account_deletion_checks_bearer_then_answers_501() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["account_deletion"] = json!(false);
    })
    .await;
    let bad = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth("bad")
        .body("{")
        .send()
        .await
        .unwrap();
    assert_problem(bad, StatusCode::UNAUTHORIZED, "auth.unauthorized").await;

    for token in [None, alice["access_token"].as_str()] {
        let mut req = server
            .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
            .header("Idempotency-Key", "not-a-key")
            .body("{");
        if let Some(bearer) = token {
            req = req.bearer_auth(bearer);
        }
        assert_problem(
            req.send().await.unwrap(),
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await;
    }
    server.stop().await;
}

async fn assert_delete_preview_and_mismatch(server: &Server, token: &str) {
    let preview = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    let preview = assert_problem(
        preview,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let items = preview["preview"].as_array().unwrap();
    assert!(items.iter().any(|item| item["kind"] == "namespace"));
    assert!(items.iter().any(|item| item["kind"] == "org"));
    assert_eq!(profile(server, token).await.status(), StatusCode::OK);

    let key = Uuid::now_v7().to_string();
    let mismatch = delete_account(server, token, &key, "wrong@example.com").await;
    let body = assert_problem(
        mismatch,
        StatusCode::UNPROCESSABLE_ENTITY,
        "account.confirm_mismatch",
    )
    .await;
    assert_eq!(body["address"], "ren@example.com");
    assert_eq!(profile(server, token).await.status(), StatusCode::OK);
}

async fn assert_deleted_refusals(server: &Server, old_tok: &str, fresh_tok: &str, key: &str) {
    assert_problem(
        profile(server, old_tok).await,
        StatusCode::UNAUTHORIZED,
        "caller.account_deleted",
    )
    .await;
    let replay = delete_account(server, fresh_tok, key, "ren@example.com").await;
    assert_problem(replay, StatusCode::UNAUTHORIZED, "caller.account_deleted").await;
    assert_eq!(sign_in_ren(server).await.status(), StatusCode::UNAUTHORIZED);
}

async fn fresh_challenge(response: reqwest::Response) -> String {
    let body = assert_problem(
        response,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await;
    body["challenge"].as_str().unwrap().to_owned()
}

async fn sign_in_ren_on(server: &Server, device: &str, password: &str) -> reqwest::Response {
    server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", device)
        .json(&json!({
            "method": "password",
            "login": "ren",
            "password": password,
        }))
        .send()
        .await
        .unwrap()
}

async fn sign_in_ren_json(server: &Server, device: &str, password: &str) -> Value {
    sign_in_ren_on(server, device, password)
        .await
        .json()
        .await
        .unwrap()
}

async fn sign_in_ren_with_challenge(server: &Server, challenge: String) -> Value {
    server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", DEVICE_A)
        .json(&json!({
            "method": "password",
            "login": "ren",
            "password": REN_PASSWORD,
            "fresh_challenge": challenge,
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn patch_password(
    server: &Server,
    token: &str,
    key: &str,
    password: &str,
) -> reqwest::Response {
    server
        .internal(Method::PATCH, "/v1/me/password", "127.0.0.1")
        .bearer_auth(token)
        .header("Idempotency-Key", key)
        .json(&json!({"password": password}))
        .send()
        .await
        .unwrap()
}

async fn delete_account(
    server: &Server,
    token: &str,
    key: &str,
    confirm: &str,
) -> reqwest::Response {
    server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(token)
        .header("Idempotency-Key", key)
        .json(&json!({"confirm": confirm}))
        .send()
        .await
        .unwrap()
}

async fn profile(server: &Server, token: &str) -> reqwest::Response {
    server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
}
