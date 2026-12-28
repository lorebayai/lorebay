use crate::helpers as api_helpers;
use crate::idempotency;
use crate::tasks::helpers as task_helpers;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use api_helpers::{
    Server, TEST_TIMEOUT, assert_problem, authorize_for, create_space, grant_org_admin,
    held_upload, list_page, namespace_space_path, raw_upload, read_headers, request, upload,
};
use task_helpers::{SPACE, create, read, setup};
use tokio::time::{Duration, sleep, timeout};

use helpers::{complete, content, prepare, register, registration};

mod address;
mod deletion;
mod download;
pub(crate) mod helpers;
pub(crate) mod records;

const MIB: usize = 1024 * 1024;

#[tokio::test]
async fn restore_file_replays_recorded_version() {
    let (server, owner, agent) = setup().await;
    let file = restorable_file(&server, &agent).await;
    let path = format!(
        "{}/files/{}/restore",
        namespace_space_path(SPACE),
        file["id"].as_str().unwrap()
    );
    let (restored, _) = idempotency::replay(
        &server,
        &owner,
        (Method::POST, &path),
        (json!({"version":1}), Some(json!({"version":2}))),
        StatusCode::OK,
    )
    .await;
    assert_eq!(restored["version"], 2);
    let path = path.trim_end_matches("/restore");
    let latest = request(&server, &owner, Method::GET, path, Value::Null)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(latest["version"], 2);
    server.stop().await;
}

#[tokio::test]
async fn restore_file_refuses_contributor() {
    let (server, owner, agent) = setup().await;
    let file = restorable_file(&server, &agent).await;
    task_helpers::space_member(&server, &owner, Method::POST, "contributor").await;
    let contributor =
        api_helpers::create_password_session_for(&server, "bob", api_helpers::DEVICE_A).await;
    let path = format!(
        "{}/files/{}/restore",
        namespace_space_path(SPACE),
        file["id"].as_str().unwrap()
    );
    assert_problem(
        server
            .internal(Method::POST, &path, "127.0.0.1")
            .bearer_auth(contributor["access_token"].as_str().unwrap())
            .json(&json!({"version":1}))
            .send()
            .await
            .unwrap(),
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    server.stop().await;
}

async fn restorable_file(server: &Server, agent: &Value) -> Value {
    let task = create(server, agent, SPACE, "Prepare the handoff").await;
    let id = task["task_id"].as_str().unwrap();
    let space = namespace_space_path(SPACE);
    let uploaded = request(
        server,
        agent,
        Method::POST,
        &format!("{space}/tasks/{id}/upload"),
        json!({"name":"handoff.txt","description":"Handoff","size":5,"content":"Ready","encoding":"utf-8"}),
    )
    .await;
    assert_eq!(uploaded.status(), StatusCode::CREATED);
    let file = uploaded.json::<Value>().await.unwrap();
    let ended = request(
        server,
        agent,
        Method::POST,
        &format!("{space}/tasks/{id}/finish"),
        json!({"state":"done","result":{"headline":"Handoff ready"}}),
    )
    .await;
    assert_eq!(ended.status(), StatusCode::OK);
    file
}

#[tokio::test]
async fn upload_file_stores_parts_and_downloads_attachment() {
    let (server, person, agent) = setup().await;
    round_trip(&server, &person, &agent).await;
    server.stop().await;
}

#[tokio::test]
async fn upload_file_adds_separate_file_named_for_contributor() {
    let (server, owner, agent) = setup().await;
    task_helpers::space_member(&server, &owner, Method::POST, "contributor").await;
    let contributor =
        api_helpers::create_password_session_for(&server, "bob", api_helpers::DEVICE_A).await;
    let task = create(&server, &agent, SPACE, "Reference notes").await;
    let existing = register(&server, &agent, &task, 1).await;
    let path = person_task_upload_path(&server, &task).await;
    let key = uuid::Uuid::now_v7().to_string();
    let start = idempotency::send(
        &server,
        &contributor,
        (Method::POST, &path, &key),
        json!({"name":"report.txt", "size":4}),
    )
    .await;
    assert_eq!(start.status(), StatusCode::CREATED);
    let store = start.json::<Value>().await.unwrap();
    assert_ne!(store["file"]["id"], existing["file"]["id"]);
    let path = person_store_path(&server, &store).await;
    let part = server
        .internal(Method::POST, &format!("{path}&offset=0"), "127.0.0.1")
        .bearer_auth(contributor["access_token"].as_str().unwrap())
        .header("content-type", "application/octet-stream")
        .body("note")
        .send()
        .await
        .unwrap();
    assert_eq!(part.status(), StatusCode::OK);
    assert_eq!(part.json::<Value>().await.unwrap()["received"], 4);
    let response = person_report(&server, &contributor, &path, 4).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let file = response.json::<Value>().await.unwrap();
    assert_eq!(file["name"], "report-2.txt");
    assert_eq!(
        content(&server, &agent, &store)
            .await
            .bytes()
            .await
            .unwrap(),
        "note"
    );
    let seen = api_helpers::call(
        &server,
        &agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    let added = &seen["files"][0];
    assert_eq!(added["id"], file["id"]);
    assert_eq!(added["added_by"]["name"], "bob");
    assert!(added.get("agent_id").is_none());
    assert_eq!(
        read(&server, &owner, task["key"].as_str().unwrap()).await["files"][0]["added_by"],
        added["added_by"]
    );
    server.stop().await;
}

#[tokio::test]
async fn upload_file_refuses_viewer() {
    let (server, owner, agent) = setup().await;
    task_helpers::space_member(&server, &owner, Method::POST, "viewer").await;
    let viewer =
        api_helpers::create_password_session_for(&server, "bob", api_helpers::DEVICE_A).await;
    let task = create(&server, &agent, SPACE, "Reference notes").await;
    let path = person_task_upload_path(&server, &task).await;
    assert_problem(
        idempotency::send(
            &server,
            &viewer,
            (Method::POST, &path, &uuid::Uuid::now_v7().to_string()),
            json!({"name":"report.txt", "size":4}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn upload_file_replays_completed_person_store_after_task_ends() {
    let (server, _, agent) = setup().await;
    let session = api_helpers::create_password_session_ok(&server, api_helpers::DEVICE_A).await;
    for ending in [
        (
            "finish",
            json!({"state":"failed","reason":"Reference work paused"}),
        ),
        (
            "cancel",
            json!({"reason":{"code":"stopped","words":"Reference work stopped"}}),
        ),
    ] {
        assert_person_report_replays(&server, &session, &agent, ending).await;
    }
    server.stop().await;
}

async fn assert_person_report_replays(
    server: &Server,
    session: &Value,
    agent: &Value,
    (action, ending): (&str, Value),
) {
    let task = create(server, agent, SPACE, "Reference notes").await;
    let path = person_task_upload_path(server, &task).await;
    let upload = idempotency::send(
        server,
        session,
        (Method::POST, &path, &uuid::Uuid::now_v7().to_string()),
        json!({"name":"notes.txt","content":"note","encoding":"utf-8"}),
    )
    .await;
    assert_eq!(upload.status(), StatusCode::CREATED);
    let file = upload.json::<Value>().await.unwrap();
    let ended = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{}/tasks/{}/{action}",
            namespace_space_path(SPACE),
            task["key"].as_str().unwrap()
        ),
        ending,
    )
    .await;
    assert_eq!(ended.status(), StatusCode::OK);
    let path = format!(
        "/v1/namespaces/{}/spaces/{}/files/{}/upload?store={}&sent=4",
        server.team_id().await,
        server.space_id(),
        file["id"].as_str().unwrap(),
        file["store_id"].as_str().unwrap()
    );
    let replay = server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), StatusCode::CREATED);
    assert_eq!(replay.json::<Value>().await.unwrap(), file);
}

#[tokio::test]
async fn upload_file_hides_store_from_another_sign_in() {
    let (server, _, agent) = setup().await;
    let first = api_helpers::create_password_session_ok(&server, api_helpers::DEVICE_A).await;
    let second = api_helpers::create_password_session_ok(
        &server,
        "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI",
    )
    .await;
    let task = create(&server, &agent, SPACE, "Reference notes").await;
    let path = person_task_upload_path(&server, &task).await;
    let key = uuid::Uuid::now_v7().to_string();
    let body = json!({"name":"person.txt", "size":4});
    let first_answer =
        idempotency::send(&server, &first, (Method::POST, &path, &key), body.clone()).await;
    assert_eq!(first_answer.status(), StatusCode::CREATED);
    let store = first_answer.json::<Value>().await.unwrap();
    assert_problem(
        idempotency::send(&server, &second, (Method::POST, &path, &key), body).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let path = person_store_path(&server, &store).await;
    let progress = server
        .internal(Method::POST, &format!("{path}&offset=0"), "127.0.0.1")
        .bearer_auth(second["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_problem(progress, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_problem(
        person_report(&server, &second, &path, 4).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

async fn person_task_upload_path(server: &Server, task: &Value) -> String {
    format!(
        "/v1/namespaces/{}/spaces/{}/tasks/{}/upload",
        server.team_id().await,
        server.space_id(),
        task["task_id"].as_str().unwrap()
    )
}

async fn person_store_path(server: &Server, store: &Value) -> String {
    format!(
        "/v1/namespaces/{}/spaces/{}/files/{}/upload?store={}",
        server.team_id().await,
        server.space_id(),
        store["file"]["id"].as_str().unwrap(),
        store["id"].as_str().unwrap()
    )
}

async fn person_report(
    server: &Server,
    session: &Value,
    path: &str,
    size: usize,
) -> reqwest::Response {
    server
        .internal(Method::POST, &format!("{path}&sent={size}"), "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap())
        .header("Idempotency-Key", uuid::Uuid::now_v7().to_string())
        .send()
        .await
        .unwrap()
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one inline upload flow includes replay and refused-key reuse"
)]
async fn upload_file_stores_inline_content() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Inline files").await;
    let path = format!("{}/tasks/T-999/link", namespace_space_path("missing"));
    assert_problem(
        server
            .internal(Method::POST, &path, "127.0.0.1")
            .bearer_auth(person["access_token"].as_str().unwrap())
            .header("Idempotency-Key", uuid::Uuid::now_v7().to_string())
            .json(&json!({"address":"https://example.com/human"}))
            .send()
            .await
            .unwrap(),
        StatusCode::FORBIDDEN,
        "task.agent_only",
    )
    .await;
    assert_inline_files(&server, &agent, &task).await;
    assert_escaped_inline_file(&server, &agent, &task).await;
    assert_inline_refusals(&server, &agent, &task).await;
    assert_text_scan_refusals(&server, &agent, &task).await;
    assert_non_text_secret_refusals(&server, &agent, &task).await;
    let problem = assert_problem(
        registration(
            &server,
            &agent,
            SPACE,
            task["task_id"].as_str().unwrap(),
            json!({"name":"capture.png","size":0,"description":"Capture","capture":true}),
        )
        .await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    assert_eq!(problem["exit_code"], 7);
    assert_eq!(
        problem["detail"],
        "This Lorebay server doesn't support evidence copies."
    );
    let store = register(&server, &agent, &task, 1).await;
    assert_problem(
        server
            .client
            .post(format!("{}&sent=1", store["upload"].as_str().unwrap()))
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("content-type", "application/octet-stream")
            .body("x")
            .send()
            .await
            .unwrap(),
        StatusCode::BAD_REQUEST,
        "validation.malformed",
    )
    .await;
    let path = format!(
        "{}/tasks/{}/upload",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    idempotency::replay(&server, &agent, (Method::POST, &path), (json!({"name":"keyed.txt", "size":1, "description":"password=secret12", "content":"x", "encoding":"utf-8"}), Some(json!({"name":"other.txt", "size":1, "description":"Other", "content":"x", "encoding":"utf-8"}))), StatusCode::CREATED).await;
    let link_path = format!(
        "{}/tasks/{}/link",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    idempotency::replay(
        &server,
        &agent,
        (Method::POST, &link_path),
        (
            json!({"address":"https://example.com/keyed"}),
            Some(json!({"address":"https://example.com/other"})),
        ),
        StatusCode::CREATED,
    )
    .await;
    idempotency::replay(
        &server,
        &agent,
        (Method::POST, &link_path),
        (
            json!({"address":"https://example.com/keyed","title":"Updated","version":"v2"}),
            Some(json!({"address":"https://example.com/keyed","title":"Different","version":"v2"})),
        ),
        StatusCode::OK,
    )
    .await;
    let free = uuid::Uuid::now_v7().to_string();
    assert_problem(
        idempotency::send(
            &server,
            &agent,
            (Method::POST, &path, &free),
            json!({"name":"refused.txt","size":0,"description":"Refused","capture":true}),
        )
        .await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    assert_eq!(
        idempotency::send(
            &server,
            &agent,
            (Method::POST, &path, &free),
            json!({"name":"refused.txt","size":0,"description":"Refused"})
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    let bob = api_helpers::login(&server, "bob").await;
    let members = format!("{}/members", namespace_space_path(SPACE));
    assert_eq!(
        request(
            &server,
            &person,
            Method::POST,
            &members,
            json!({"person":"bob","role":"contributor"})
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    let agent = api_helpers::authorize_for(&server, &bob, "Lost file access").await;
    api_helpers::join_agent_in_space(&server, &bob, &agent, SPACE, "Lost file access").await;
    let task = create(&server, &agent, SPACE, "Lost access file").await;
    let path = format!(
        "{}/tasks/{}/upload",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    let upload_body = json!({"name":"access.txt","size":1,"description":"Access","content":"x","encoding":"utf-8"});
    let (_, access_key) = idempotency::replay(
        &server,
        &agent,
        (Method::POST, &path),
        (upload_body.clone(), None),
        StatusCode::CREATED,
    )
    .await;
    task_helpers::space_member(&server, &person, Method::PATCH, "viewer").await;
    assert_problem(
        idempotency::send(
            &server,
            &agent,
            (Method::POST, &path, &access_key),
            json!({"name":"other.txt","size":0,"description":"Denied"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_problem(
        idempotency::send(
            &server,
            &agent,
            (Method::POST, &path, &access_key),
            upload_body,
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn upload_part_refuses_fifth_open_upload() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Concurrent parts").await;
    let mut held = Vec::new();
    for _ in 0..4 {
        let store = register(&server, &agent, &task, 4).await;
        held.push(held_upload(&server, &agent, &store).await);
    }
    let store = register(&server, &agent, &task, 4).await;
    let response = upload(&server, &agent, &store, "next").await;
    assert_eq!(response.headers()["retry-after"], "1");
    assert_problem(
        response,
        StatusCode::TOO_MANY_REQUESTS,
        "request.too_many_uploads",
    )
    .await;
    let mut released = held.pop().unwrap();
    released.write_all(b"done").await.unwrap();
    assert!(
        read_headers(&mut released)
            .await
            .starts_with("HTTP/1.1 200 ")
    );
    assert_eq!(
        upload(&server, &agent, &store, "next").await.status(),
        StatusCode::OK
    );
    drop(held);
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API scenario keeps keyed refusal ordering beside its existing unkeyed flow"
)]
async fn upload_file_refuses_bad_parts_and_reports() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Refused stores").await;
    assert_problem(
        registration(
            &server,
            &agent,
            SPACE,
            task["task_id"].as_str().unwrap(),
            json!({"name":"huge.bin","size":100_000_001,"description":"Too large"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "file.too_large",
    )
    .await;
    assert_problem(
        idempotency::send(
            &server,
            &agent,
            (
                Method::POST,
                &format!("{}/tasks/T-999/upload", namespace_space_path("missing")),
                &uuid::Uuid::now_v7().to_string(),
            ),
            json!({"name":"","size":0,"description":"Bad"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let store = register(&server, &agent, &task, 20 * MIB).await;
    assert_part_limit(&server, &agent, &store).await;
    assert_problem(
        part(&server, &agent, &store, 0, vec![0; 65537]).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "file.part_misaligned",
    )
    .await;
    let small = register(&server, &agent, &task, 4).await;
    assert_problem(
        upload(&server, &agent, &small, "oversized").await,
        StatusCode::PAYLOAD_TOO_LARGE,
        "file.larger_than_declared",
    )
    .await;
    assert_problem(
        upload(&server, &agent, &small, "next").await,
        StatusCode::CONFLICT,
        "file.store_ended",
    )
    .await;
    let problem = assert_problem(
        complete(&server, &agent, &store).await,
        StatusCode::CONFLICT,
        "file.store_incomplete",
    )
    .await;
    assert!(problem["detail"].as_str().unwrap().contains("0 bytes"));
    assert!(problem.get("received").is_none());
    assert_wrong_store(&server, &agent, &task, &store).await;
    assert_pdf_scan(&server, &agent, &task).await;
    server.stop().await;
}

#[tokio::test]
async fn content_routes_take_namespace_callers_only() {
    let server = Server::start().await;
    let (person, agent, task) = prepare(&server).await;
    let store = register(&server, &agent, &task, 4).await;
    assert_eq!(
        upload(&server, &agent, &store, "next").await.status(),
        StatusCode::OK
    );
    assert_eq!(
        complete(&server, &agent, &store).await.status(),
        StatusCode::CREATED
    );
    for caller in [&person, &agent] {
        assert_eq!(
            content(&server, caller, &store).await.status(),
            StatusCode::OK
        );
    }
    assert_other_namespace(&server, &person, &task, &store).await;
    assert_eq!(
        server
            .client
            .get(
                store["upload"]
                    .as_str()
                    .unwrap()
                    .split('?')
                    .next()
                    .unwrap()
                    .replace("/upload", "/content")
            )
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.stop().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn round_trip(server: &Server, person: &Value, agent: &Value) {
    let task = create(server, agent, SPACE, "Multipart attachment").await;
    let mut bytes = (0..11 * MIB + 100)
        .map(|i| (i % 251) as u8)
        .collect::<Vec<_>>();
    bytes[..25].copy_from_slice(format!("sk-{}", "1234567890abcdefghijkl").as_bytes());
    let hidden_bytes = "<!-- keep -->\u{202E}".as_bytes();
    bytes[25..25 + hidden_bytes.len()].copy_from_slice(hidden_bytes);
    let key = uuid::Uuid::now_v7().to_string();
    let path = format!(
        "{}/tasks/{}/upload",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    let body = json!({"name":"report.bin", "size":bytes.len(), "description":"\u{200B}\u{2060}password=secret12"});
    let response =
        idempotency::send(server, agent, (Method::POST, &path, &key), body.clone()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let store = response.json::<Value>().await.unwrap();
    assert_eq!(
        store["removed"],
        json!([
            "1 secret removed from F-1's description; rotate it.",
            "Hidden text removed from F-1's description: 2 zero-width characters."
        ])
    );
    assert_eq!(store["outcome"], "done");
    assert_eq!(store["state"], "open");
    assert!(store.get("version").is_none());
    chrono::DateTime::parse_from_rfc3339(store["expires_at"].as_str().unwrap()).unwrap();
    assert!(
        store["upload"]
            .as_str()
            .unwrap()
            .contains("/api/v1/namespaces/team/spaces/")
    );
    let repeated =
        idempotency::send(server, agent, (Method::POST, &path, &key), body.clone()).await;
    assert_eq!(repeated.status(), StatusCode::CREATED);
    let repeated = repeated.json::<Value>().await.unwrap();
    assert_eq!(repeated["id"], store["id"]);
    assert!(repeated.get("removed").is_none());
    assert_problem(
        idempotency::send(
            server,
            agent,
            (Method::POST, &path, &key),
            json!({"name":"other.bin", "size":bytes.len(), "description":"Other"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    for offset in [0, 5 * MIB, 10 * MIB] {
        let end = (offset + 5 * MIB).min(bytes.len());
        let response = part(server, agent, &store, offset, bytes[offset..end].to_vec()).await;
        assert_eq!(response.status(), StatusCode::OK);
        let progress = response.json::<Value>().await.unwrap();
        assert_eq!(progress["outcome"], "done");
        assert_eq!(progress["file_id"], store["file"]["id"]);
        assert_eq!(progress["store_id"], store["id"]);
        assert_eq!(progress["received"], end);
    }
    let report_path = format!("{}&sent={}", store["upload"].as_str().unwrap(), bytes.len());
    assert_problem(
        server
            .client
            .post(&report_path)
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("Idempotency-Key", &key)
            .send()
            .await
            .unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    let report_key = uuid::Uuid::now_v7().to_string();
    let response = server
        .client
        .post(&report_path)
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("Idempotency-Key", &report_key)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let file = response.json::<Value>().await.unwrap();
    assert_eq!(file["task_id"], task["task_id"]);
    let repeated = server
        .client
        .post(&report_path)
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("Idempotency-Key", &report_key)
        .send()
        .await
        .unwrap();
    assert_eq!(repeated.status(), StatusCode::CREATED);
    assert_eq!(repeated.json::<Value>().await.unwrap(), file);
    let other = register(server, agent, &task, 1).await;
    for store_id in [
        "01900000-0000-7000-8000-000000000000",
        other["id"].as_str().unwrap(),
    ] {
        let changed = format!(
            "{}?store={store_id}&sent={}",
            report_path.split('?').next().unwrap(),
            bytes.len()
        );
        assert_problem(
            server
                .client
                .post(changed)
                .bearer_auth(agent["access_token"].as_str().unwrap())
                .header("Idempotency-Key", &report_key)
                .send()
                .await
                .unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency.key_reused",
        )
        .await;
    }
    let repeated_start = idempotency::send(server, agent, (Method::POST, &path, &key), body).await;
    assert_eq!(repeated_start.status(), StatusCode::CREATED);
    assert_eq!(
        repeated_start.json::<Value>().await.unwrap()["id"],
        file["id"]
    );
    assert_eq!(
        read(server, person, task["key"].as_str().unwrap()).await["files"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(file["description"], "password=[secret removed by Lorebay]");
    assert_eq!(file["size"], bytes.len());
    assert_eq!(file["scanned"], false);
    assert_eq!(file["version"], 1);
    assert_eq!(file["state"], "draft");
    assert_eq!(
        read(server, person, task["key"].as_str().unwrap()).await["files"][0]["id"],
        file["id"]
    );
    let response = content(server, person, &store).await;
    download::assert_attachment(&response, "application/octet-stream", bytes.len());
    assert_eq!(response.bytes().await.unwrap(), bytes);
}

async fn part(
    server: &Server,
    agent: &Value,
    store: &Value,
    offset: usize,
    bytes: Vec<u8>,
) -> reqwest::Response {
    server
        .client
        .post(format!(
            "{}&offset={offset}",
            store["upload"].as_str().unwrap()
        ))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .unwrap()
}

async fn assert_inline_files(server: &Server, agent: &Value, task: &Value) {
    let bearer = format!("Bearer {}", "abcdefghijklmnop");
    let mut files = Vec::new();
    for (name, bytes, encoding, text) in [
        ("report.txt", b"Clean bytes\0".to_vec(), "utf-8", ""),
        ("image.png", vec![7; MIB], "base64", bearer.as_str()),
        ("launch.env", b"clean".to_vec(), "utf-8", ""),
        ("data.tsv", b"a\tb".to_vec(), "utf-8", ""),
    ] {
        let encoded = if encoding == "utf-8" {
            String::from_utf8(bytes.clone()).unwrap()
        } else {
            BASE64_STANDARD.encode(&bytes)
        };
        let response = registration(server, agent, SPACE, task["task_id"].as_str().unwrap(),
            json!({"name":name,"size":bytes.len(),"description":"password=secret12","role":"supporting","text":text,"content":encoded,"encoding":encoding})).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let file = response.json::<Value>().await.unwrap();
        assert_eq!(file["task_id"], task["task_id"]);
        let scanned = matches!(name, "report.txt" | "launch.env" | "data.tsv");
        assert_eq!(file["scanned"], scanned);
        assert_eq!(file["role"], "supporting");
        assert_eq!(file["description"], "password=[secret removed by Lorebay]");
        assert_eq!(
            file["text"],
            if text.is_empty() {
                ""
            } else {
                "Bearer [secret removed by Lorebay]"
            }
        );
        let key = file["key"].as_str().unwrap();
        let mut removed = vec![format!(
            "1 secret removed from {key}'s description; rotate it."
        )];
        if !text.is_empty() {
            removed.push(format!(
                "1 secret removed from {key}'s image text; rotate it."
            ));
        }
        assert_eq!(file["removed"], json!(removed));
        let id = file["id"].as_str().unwrap();
        let path = format!("{}/files/{id}/content", namespace_space_path(SPACE));
        let response = request(server, agent, Method::GET, &path, Value::Null).await;
        assert_eq!(response.bytes().await.unwrap(), bytes);
        files.push((file, scanned));
    }
    assert_scan_reads(server, agent, task, &files).await;
}

async fn assert_escaped_inline_file(server: &Server, agent: &Value, task: &Value) {
    let path = format!(
        "{}/tasks/{}/upload",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    let body = format!(
        r#"{{"name":"escaped.txt","size":{MIB},"description":"Escaped text","content":"{}","encoding":"utf-8"}}"#,
        r"\u0078".repeat(MIB)
    );
    let response = server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("content-type", "application/json")
        .header("Idempotency-Key", uuid::Uuid::now_v7().to_string())
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let file = response.json::<Value>().await.unwrap();
    let response = request(
        server,
        agent,
        Method::GET,
        &format!(
            "{}/files/{}/content",
            namespace_space_path(SPACE),
            file["id"].as_str().unwrap()
        ),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.bytes().await.unwrap(), vec![b'x'; MIB]);
}

async fn assert_inline_refusals(server: &Server, agent: &Value, task: &Value) {
    for (fields, field) in [
        (json!({"name":"bad\0.txt"}), "name"),
        (json!({"description":"Bad\0summary"}), "description"),
        (json!({"text":"Bad\0text"}), "text"),
        (
            json!({"content":BASE64_STANDARD.encode(vec![0;MIB+1]),"encoding":"base64","size":MIB+1}),
            "content",
        ),
        (json!({"content":"?","encoding":"base64"}), "content"),
        (json!({"content":"x"}), "encoding"),
        (json!({"encoding":"utf-8"}), "content"),
        (json!({"content":"x","encoding":"hex"}), "encoding"),
    ] {
        let mut body = json!({"name":"bad.txt","size":1,"description":"Invalid inline"});
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        let problem = assert_problem(
            registration(
                server,
                agent,
                SPACE,
                task["task_id"].as_str().unwrap(),
                body,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
        if fields["size"] == json!(MIB + 1) {
            assert_eq!(problem["errors"][0]["code"], "too_large");
        }
    }
}

async fn assert_wrong_store(server: &Server, agent: &Value, task: &Value, store: &Value) {
    let other = registration(
        server,
        agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":"other.txt","size":4,"description":"Other file"}),
    )
    .await
    .error_for_status()
    .unwrap()
    .json::<Value>()
    .await
    .unwrap();
    let wrong = store["upload"].as_str().unwrap().replace(
        store["file"]["id"].as_str().unwrap(),
        other["file"]["id"].as_str().unwrap(),
    );
    assert_problem(
        server
            .client
            .post(format!("{wrong}&offset=0"))
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("content-type", "application/octet-stream")
            .body("next")
            .send()
            .await
            .unwrap(),
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

async fn assert_other_namespace(server: &Server, person: &Value, task: &Value, store: &Value) {
    let outside = store["upload"]
        .as_str()
        .unwrap()
        .replace("/namespaces/team/", "/namespaces/alice/");
    for (url, body) in [
        (format!("{outside}&offset=0"), Some("next")),
        (
            outside
                .split('?')
                .next()
                .unwrap()
                .replace("/upload", "/content"),
            None,
        ),
    ] {
        let response = if let Some(body) = body {
            server
                .client
                .post(url)
                .header("content-type", "application/octet-stream")
                .body(body)
        } else {
            server.client.get(url)
        }
        .bearer_auth(person["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    assert_problem(
        request(
            server,
            person,
            Method::POST,
            &format!(
                "/v1/namespaces/alice/spaces/{SPACE}/tasks/{}/upload",
                task["task_id"].as_str().unwrap()
            ),
            json!({"name":"x","size":0,"description":"Other namespace"}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

async fn assert_part_limit(server: &Server, agent: &Value, store: &Value) {
    let mut stream = raw_upload(
        server,
        agent,
        store["upload"].as_str().unwrap(),
        "Content-Length: 8388609\r\nConnection: close\r\n",
    )
    .await;
    let headers = read_headers(&mut stream).await;
    assert!(headers.starts_with("HTTP/1.1 413 "), "{headers}");
    let mut body = Vec::new();
    stream.read_to_end(&mut body).await.unwrap();
    let problem: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["code"], "validation.payload_too_large");
}

async fn assert_scan_reads(server: &Server, agent: &Value, task: &Value, files: &[(Value, bool)]) {
    let path = format!("{}/files", namespace_space_path(SPACE));
    let groups = request(server, agent, Method::GET, &path, Value::Null)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let task = read(server, agent, task["key"].as_str().unwrap()).await;
    for (file, scanned) in files {
        let detail = request(
            server,
            agent,
            Method::GET,
            &format!("{path}/{}", file["id"].as_str().unwrap()),
            Value::Null,
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
        assert_eq!(detail["scanned"], *scanned);
        let kind = match file["name"].as_str().unwrap() {
            "launch.env" => "code",
            "data.tsv" => "csv",
            "image.png" => "image",
            _ => "plain_text",
        };
        assert_eq!(detail["kind"], kind);
        for listed in [
            groups["items"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|group| group["files"].as_array().unwrap())
                .find(|f| f["id"] == file["id"])
                .unwrap(),
            task["files"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["id"] == file["id"])
                .unwrap(),
        ] {
            assert_eq!(listed["scanned"], *scanned);
        }
    }
}

async fn assert_text_scan_refusals(server: &Server, agent: &Value, task: &Value) {
    let before = read(server, agent, task["key"].as_str().unwrap()).await["files"].clone();
    let bytes = b"one\ntwo\nthree\npassword=secret12";
    let body = json!({"name":"launch.env","size":bytes.len(),"description":"Config"});
    for inline in [true, false] {
        let mut body = body.clone();
        if inline {
            body["content"] = json!(BASE64_STANDARD.encode(bytes));
            body["encoding"] = json!("base64");
        }
        let response = registration(
            server,
            agent,
            SPACE,
            task["task_id"].as_str().unwrap(),
            body,
        )
        .await;
        let (response, store) = if inline {
            (response, None)
        } else {
            let store = response.json::<Value>().await.unwrap();
            let response = part(server, agent, &store, 0, bytes.to_vec()).await;
            assert_eq!(response.status(), StatusCode::OK);
            (complete(server, agent, &store).await, Some(store))
        };
        let problem = assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "file.secret_found",
        )
        .await;
        assert_eq!(problem["exit_code"], 2);
        assert_eq!(problem["title"], "Secret found");
        assert_eq!(
            problem["detail"],
            "launch.env holds a secret on line 4; remove it and store again."
        );
        if let Some(store) = &store {
            assert_scan_report_repeats(server, agent, store).await;
        }
    }
    let problem = registration(server, agent, SPACE, task["task_id"].as_str().unwrap(), json!({"name":"bad.txt","size":1,"description":"Text","content":"/w==","encoding":"base64"})).await;
    let problem = assert_problem(
        problem,
        StatusCode::UNPROCESSABLE_ENTITY,
        "file.scan_unfinished",
    )
    .await;
    assert_eq!(problem["title"], "Scan unfinished");
    assert_eq!(problem["exit_code"], 2);
    assert_eq!(
        problem["detail"],
        "bad.txt isn't valid UTF-8, so Lorebay can't check it for secrets; store it as UTF-8 or record a link."
    );
    let task = read(server, agent, task["key"].as_str().unwrap()).await;
    assert_eq!(task["files"], before);
}

async fn assert_non_text_secret_refusals(server: &Server, agent: &Value, task: &Value) {
    let bytes = b"one\ntwo\nthree\npassword=secret12";
    for name in ["credentials", "id_rsa.custom", "deck.pptx"] {
        let body = json!({
            "name": name,
            "size": bytes.len(),
            "description": "Config",
            "content": BASE64_STANDARD.encode(bytes),
            "encoding": "base64",
        });
        let response = registration(
            server,
            agent,
            SPACE,
            task["task_id"].as_str().unwrap(),
            body,
        )
        .await;
        let problem = assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "file.secret_found",
        )
        .await;
        assert_eq!(
            problem["detail"],
            format!("{name} holds a secret on line 4; remove it and store again.")
        );
    }
}

async fn assert_pdf_scan(server: &Server, agent: &Value, task: &Value) {
    for (bytes, code, place) in [
        (
            include_bytes!("../../../../../libs/rust/renderer/tests/fixtures/locked.pdf")
                .as_slice(),
            "file.scan_unfinished",
            "encrypted",
        ),
        (
            include_bytes!("../../../../../libs/rust/core/tests/fixtures/secret.pdf").as_slice(),
            "file.secret_found",
            "page 2",
        ),
        (
            include_bytes!("../../../../../libs/rust/core/tests/fixtures/empty.pdf").as_slice(),
            "",
            "",
        ),
    ] {
        let response = registration(server, agent, SPACE, task["task_id"].as_str().unwrap(), json!({"name":"launch.pdf","size":bytes.len(),"description":"PDF","content":BASE64_STANDARD.encode(bytes),"encoding":"base64"})).await;
        if code.is_empty() {
            assert_eq!(response.status(), StatusCode::CREATED);
            assert_eq!(response.json::<Value>().await.unwrap()["scanned"], true);
        } else {
            let problem = assert_problem(response, StatusCode::UNPROCESSABLE_ENTITY, code).await;
            assert_eq!(problem["exit_code"], 2);
            assert_eq!(
                problem["title"],
                if code == "file.secret_found" {
                    "Secret found"
                } else {
                    "Scan unfinished"
                }
            );
            assert!(problem["detail"].as_str().unwrap().contains(place));
            assert!(!problem.to_string().contains("secret12"));
        }
    }
}

async fn assert_scan_report_repeats(server: &Server, agent: &Value, store: &Value) {
    assert_problem(
        complete(server, agent, store).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "file.secret_found",
    )
    .await;
    let peer = authorize_for(server, &server.tokens().await, "Other uploader").await;
    assert_problem(
        complete(server, &peer, store).await,
        StatusCode::CONFLICT,
        "file.store_ended",
    )
    .await;
    let original = content(server, agent, store).await;
    assert_eq!(original.status(), StatusCode::OK);
    assert_eq!(original.bytes().await.unwrap(), "clean");
}

#[tokio::test]
async fn link_file_records_audit_target_name() {
    let server = Server::configured(|config| config["audit"] = json!(true)).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Link agent").await;
    let task = create(&server, &agent, SPACE, "Audited link").await;
    let response = request(
        &server,
        &agent,
        Method::POST,
        &format!(
            "{}/tasks/{}/link",
            namespace_space_path(SPACE),
            task["task_id"].as_str().unwrap()
        ),
        json!({"address": "https://example.com/spec", "title": "Design link"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    grant_org_admin(&server, &owner, "alice").await;
    let audit = timeout(TEST_TIMEOUT, async {
        loop {
            let page = list_page(
                &server,
                &owner,
                "/v1/namespaces/team/audit-events",
                &[("kind", "file.linked")],
            )
            .await;
            if !page["items"].as_array().unwrap().is_empty() {
                break page;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    let event = &audit["items"][0];
    assert_eq!(event["kind"], "file.linked");
    assert_eq!(event["target"]["name"], "Design link");
    server.stop().await;
}

#[tokio::test]
async fn upload_file_refuses_non_inline_start_when_uploads_are_off() {
    let server = Server::configured(|config| config["release"]["uploads"] = json!(false)).await;
    let (_, agent, task) = prepare(&server).await;
    let space = namespace_space_path(SPACE);
    let path = format!("{space}/tasks/{}/upload", task["task_id"].as_str().unwrap());
    let key = uuid::Uuid::now_v7().to_string();
    for size in [1_u64, 1_048_577, 100_000_001] {
        let response = idempotency::send(
            &server,
            &agent,
            (Method::POST, &path, &key),
            json!({"name":"a.txt","description":"notes","size":size}),
        )
        .await;
        let problem = assert_problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await;
        assert_eq!(problem["exit_code"], 7);
        assert_eq!(
            problem["detail"],
            "This Lorebay server doesn't support uploads past 1 MiB. Record a link instead."
        );
    }
    let inline = idempotency::send(
        &server,
        &agent,
        (Method::POST, &path, &key),
        json!({"name":"b.txt","description":"notes","size":1,"content":"x","encoding":"utf-8"}),
    )
    .await;
    assert_eq!(inline.status(), StatusCode::CREATED);
    let file_key = inline.json::<Value>().await.unwrap()["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let downloaded = request(
        &server,
        &agent,
        Method::GET,
        &format!("{space}/files/{file_key}/content"),
        Value::Null,
    )
    .await;
    assert_eq!(downloaded.status(), StatusCode::OK);
    assert_eq!(downloaded.bytes().await.unwrap(), "x");
    let report = server
        .client
        .post(format!(
            "{}{space}/files/F-999/upload?store=01900000-0000-7000-8000-000000000000&sent=0",
            server.api_base()
        ))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_problem(report, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}
