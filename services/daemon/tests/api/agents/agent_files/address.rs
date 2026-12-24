use std::time::{Duration, SystemTime};

use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Alias, Query};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{complete, register, registration};
use crate::helpers::{
    Server, assert_problem, authorize_for, list_page, login, namespace_path, request,
};
use crate::tasks::helpers::{SPACE, create, setup, space_member};

#[tokio::test]
async fn upload_file_counts_inline_content_and_ignores_size() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Counted content").await;
    let task_id = task["task_id"].as_str().unwrap();
    for body in [
        json!({"name":"none.txt", "description":"Counted", "content":"four", "encoding":"utf-8"}),
        json!({"name":"wrong.txt", "description":"Counted", "content":"four", "encoding":"utf-8", "size":99}),
    ] {
        let response = registration(&server, &agent, SPACE, task_id, body).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(response.json::<Value>().await.unwrap()["size"], 4);
    }
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_takes_part_by_address_without_token() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Tokenless parts").await;
    let store = register(&server, &agent, &task, 4).await;
    let response = part(&server, store["upload"].as_str().unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.json::<Value>().await.unwrap()["received"], 4);
    assert_eq!(
        complete(&server, &agent, &store).await.status(),
        StatusCode::CREATED
    );
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_returns_unauthorized_when_key_is_for_another_store() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Another store").await;
    let store = register(&server, &agent, &task, 4).await;
    let other = register(&server, &agent, &task, 4).await;
    let (_, key) = store["upload"]
        .as_str()
        .unwrap()
        .split_once("&key=")
        .unwrap();
    let (others, _) = other["upload"]
        .as_str()
        .unwrap()
        .split_once("&key=")
        .unwrap();
    assert_refused(part(&server, &format!("{others}&key={key}")).await).await;
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_returns_unauthorized_when_address_names_another_file_or_space() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Another path").await;
    let store = register(&server, &agent, &task, 4).await;
    let address = store["upload"].as_str().unwrap();
    for own in [server.space_id(), store["file"]["id"].as_str().unwrap()] {
        let elsewhere = address.replace(own, &Uuid::now_v7().to_string());
        assert_refused(part(&server, &elsewhere).await).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_returns_unauthorized_when_store_is_finished() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Finished store").await;
    let store = register(&server, &agent, &task, 4).await;
    let address = store["upload"].as_str().unwrap();
    assert_eq!(part(&server, address).await.status(), StatusCode::OK);
    let finished = complete(&server, &agent, &store).await;
    assert_eq!(finished.status(), StatusCode::CREATED);
    assert_refused(part(&server, address).await).await;
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_returns_unauthorized_when_store_is_ended() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Ended store").await;
    let store = register(&server, &agent, &task, 3).await;
    let address = store["upload"].as_str().unwrap();
    let oversized = part(&server, address).await;
    assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_refused(part(&server, address).await).await;
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_returns_unauthorized_when_person_was_removed_from_space() {
    let (server, person, _) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let task = create(&server, &agent, SPACE, "Removed sponsor").await;
    let store = register(&server, &agent, &task, 4).await;
    space_member(&server, &person, Method::DELETE, "").await;
    assert_refused(part(&server, store["upload"].as_str().unwrap()).await).await;
    // The part's answer may go unread, so the departure notice waits for the agent's next call.
    assert_problem(
        complete(&server, &agent, &store).await,
        StatusCode::FORBIDDEN,
        "space.sponsor_removed",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_returns_unauthorized_when_report_has_only_key() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Keyed report").await;
    let store = register(&server, &agent, &task, 4).await;
    let address = store["upload"].as_str().unwrap();
    assert_eq!(part(&server, address).await.status(), StatusCode::OK);
    let report = server.client.post(format!("{address}&sent=4"));
    assert_refused(report.send().await.unwrap()).await;
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_returns_unauthorized_when_store_is_expired() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Expired address").await;
    let store = register(&server, &agent, &task, 4).await;
    let address = store["upload"].as_str().unwrap();
    assert_eq!(part(&server, address).await.status(), StatusCode::OK);
    let database = server.open_database().await;
    let past: DateTimeUtc = (SystemTime::now() - Duration::from_secs(60)).into();
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_agent_file_version"))
                .value(Alias::new("expires_at"), past.fixed_offset())
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
    assert_refused(part(&server, address).await).await;
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_returns_unauthorized_when_agent_is_disconnected() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Disconnected agent").await;
    let store = register(&server, &agent, &task, 4).await;
    let agents = list_page(&server, &person, &namespace_path("/agents"), &[]).await;
    let id = agents["items"][0]["id"].as_str().unwrap();
    let path = namespace_path(&format!("/agents/{id}/disconnect"));
    let confirm = json!({"confirm":true});
    let disconnected = request(&server, &person, Method::POST, &path, confirm).await;
    assert_eq!(disconnected.status(), StatusCode::OK);
    assert_refused(part(&server, store["upload"].as_str().unwrap()).await).await;
    server.stop().await;
}

#[tokio::test]
async fn upload_file_content_returns_unauthorized_when_namespace_is_another() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Other namespace").await;
    let store = register(&server, &agent, &task, 4).await;
    let outside = store["upload"]
        .as_str()
        .unwrap()
        .replace("/namespaces/team/", "/namespaces/alice/");
    assert_refused(part(&server, &outside).await).await;
    server.stop().await;
}

/// Sends four bytes to `address` with no token, as an agent's own shell does.
async fn part(server: &Server, address: &str) -> Response {
    server
        .client
        .post(format!("{address}&offset=0"))
        .header("content-type", "application/octet-stream")
        .body("next")
        .send()
        .await
        .unwrap()
}

async fn assert_refused(response: Response) {
    assert_problem(response, StatusCode::UNAUTHORIZED, "auth.unauthorized").await;
}
