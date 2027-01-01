use crate::helpers as api_helpers;
use crate::idempotency;
use crate::tasks::helpers as task_helpers;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use api_helpers::{
    Server, assert_problem, held_upload, namespace_space_path, read_headers, request, upload,
};
use task_helpers::{SPACE, create, read, setup};

use helpers::{complete, content, prepare, register};

mod address;
mod deletion;
mod download;
pub(crate) mod helpers;
mod link_reports;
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
    let task = create(&server, &agent, SPACE, "Multipart attachment").await;
    let mut bytes: Vec<u8> = (0..11 * MIB + 100).map(|i| (i % 251) as u8).collect();
    bytes[..25].copy_from_slice(format!("sk-{}", "1234567890abcdefghijkl").as_bytes());
    let hidden_bytes = "<!-- keep -->\u{202E}".as_bytes();
    bytes[25..25 + hidden_bytes.len()].copy_from_slice(hidden_bytes);
    let tid = task["task_id"].as_str().unwrap();
    let path = format!("{}/tasks/{tid}/upload", namespace_space_path(SPACE));
    let body = json!({"name":"report.bin", "size":bytes.len(), "description":"Report"});
    let store = request(&server, &agent, Method::POST, &path, body)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(store["outcome"], "done");
    assert_eq!(store["state"], "open");
    assert!(store.get("version").is_none());
    for offset in [0, 5 * MIB, 10 * MIB] {
        let end = (offset + 5 * MIB).min(bytes.len());
        let resp = part(&server, &agent, &store, offset, bytes[offset..end].to_vec()).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let progress = resp.json::<Value>().await.unwrap();
        assert_eq!(progress["file_id"], store["file"]["id"]);
        assert_eq!(progress["store_id"], store["id"]);
        assert_eq!(progress["received"], end);
    }
    let report_path = format!("{}&sent={}", store["upload"].as_str().unwrap(), bytes.len());
    let auth = agent["access_token"].as_str().unwrap();
    let completed = server
        .client
        .post(&report_path)
        .bearer_auth(auth)
        .send()
        .await
        .unwrap();
    assert_eq!(completed.status(), StatusCode::CREATED);
    let file = completed.json::<Value>().await.unwrap();
    assert_eq!(file["task_id"], task["task_id"]);
    assert_eq!(file["size"], bytes.len());
    assert_eq!(file["scanned"], false);
    assert_eq!(file["version"], 1);
    assert_eq!(file["state"], "draft");
    let files = &read(&server, &person, task["key"].as_str().unwrap()).await["files"];
    assert_eq!(files.as_array().unwrap().len(), 1);
    assert_eq!(files[0]["id"], file["id"]);
    let content = content(&server, &person, &store).await;
    download::assert_attachment(&content, "application/octet-stream", bytes.len());
    assert_eq!(content.bytes().await.unwrap(), bytes);
    server.stop().await;
}

#[tokio::test]
async fn upload_multipart_file_removes_secrets_from_description() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Secret description").await;
    let path = format!(
        "{}/tasks/{}/upload",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    let body =
        json!({"name":"report.bin", "size":64, "description":"\u{200B}\u{2060}password=secret12"});
    let store = request(&server, &agent, Method::POST, &path, body)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        store["removed"],
        json!([
            "1 secret removed from F-1's description; rotate it.",
            "Hidden text removed from F-1's description: 2 zero-width characters."
        ])
    );
    assert_eq!(
        part(&server, &agent, &store, 0, vec![1_u8; 64])
            .await
            .status(),
        StatusCode::OK
    );
    let report_path = format!("{}&sent=64", store["upload"].as_str().unwrap());
    let file = server
        .client
        .post(&report_path)
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(file["description"], "password=[secret removed by Lorebay]");
    server.stop().await;
}

#[tokio::test]
async fn upload_multipart_file_replays_start_and_completion() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Multipart replay").await;
    let key = uuid::Uuid::now_v7().to_string();
    let path = format!(
        "{}/tasks/{}/upload",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    let body = json!({"name":"report.bin", "size":64, "description":"Replay"});
    let store = idempotency::send(&server, &agent, (Method::POST, &path, &key), body.clone())
        .await
        .json::<Value>()
        .await
        .unwrap();
    let repeated = idempotency::send(&server, &agent, (Method::POST, &path, &key), body.clone())
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        (&repeated["id"], repeated.get("removed").is_none()),
        (&store["id"], true)
    );
    assert_eq!(
        part(&server, &agent, &store, 0, vec![1_u8; 64])
            .await
            .status(),
        StatusCode::OK
    );
    let report_path = format!("{}&sent=64", store["upload"].as_str().unwrap());
    let report_key = uuid::Uuid::now_v7().to_string();
    let auth = agent["access_token"].as_str().unwrap();
    let complete = || {
        server
            .client
            .post(&report_path)
            .bearer_auth(auth)
            .header("Idempotency-Key", &report_key)
            .send()
    };
    let first = complete().await.unwrap();
    assert_eq!(first.status(), StatusCode::CREATED);
    let file = first.json::<Value>().await.unwrap();
    let repeated_done = complete().await.unwrap();
    assert_eq!(repeated_done.status(), StatusCode::CREATED);
    assert_eq!(repeated_done.json::<Value>().await.unwrap(), file);
    let repeated_start =
        idempotency::send(&server, &agent, (Method::POST, &path, &key), body).await;
    assert_eq!(
        (
            repeated_start.status(),
            &repeated_start.json::<Value>().await.unwrap()["id"]
        ),
        (StatusCode::CREATED, &file["id"])
    );
    server.stop().await;
}

#[tokio::test]
async fn complete_multipart_upload_refuses_reused_key_for_other_store() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Multipart conflict").await;
    let tid = task["task_id"].as_str().unwrap();
    let path = format!("{}/tasks/{tid}/upload", namespace_space_path(SPACE));
    let body = json!({"name":"a.bin","size":64,"description":"A"});
    let store = request(&server, &agent, Method::POST, &path, body)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        part(&server, &agent, &store, 0, vec![1_u8; 64])
            .await
            .status(),
        StatusCode::OK
    );
    let report_path = format!("{}&sent=64", store["upload"].as_str().unwrap());
    let auth = agent["access_token"].as_str().unwrap();
    let report_key = uuid::Uuid::now_v7().to_string();
    let created = server
        .client
        .post(&report_path)
        .bearer_auth(auth)
        .header("Idempotency-Key", &report_key)
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let other = register(&server, &agent, &task, 1).await;
    for store_id in [
        "01900000-0000-7000-8000-000000000000",
        other["id"].as_str().unwrap(),
    ] {
        let changed = format!(
            "{}?store={store_id}&sent=64",
            report_path.split('?').next().unwrap()
        );
        let resp = server
            .client
            .post(changed)
            .bearer_auth(auth)
            .header("Idempotency-Key", &report_key)
            .send()
            .await
            .unwrap();
        assert_problem(
            resp,
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency.key_reused",
        )
        .await;
    }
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

async fn person_report(server: &Server, session: &Value, path: &str, size: usize) -> Response {
    server
        .internal(Method::POST, &format!("{path}&sent={size}"), "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap())
        .header("Idempotency-Key", uuid::Uuid::now_v7().to_string())
        .send()
        .await
        .unwrap()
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

async fn part(
    server: &Server,
    agent: &Value,
    store: &Value,
    offset: usize,
    bytes: Vec<u8>,
) -> Response {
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
