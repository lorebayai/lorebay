use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use crate::agent_files::helpers::{complete, prepare, registration};
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, create_password_session_ok,
    password_session, request,
};
use crate::tasks::helpers::SPACE;

#[tokio::test]
async fn get_file_preview_reads_preparing_for_plain_kinds() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    for (name, kinds) in [
        ("notes.md", vec!["still", "text"]),
        ("report.txt", vec!["still", "text"]),
        ("main.rs", vec!["still", "text"]),
        ("data.json", vec!["still", "text"]),
        ("data.csv", vec!["text"]),
        ("photo.png", vec!["still", "display"]),
        ("anim.gif", vec!["still", "display"]),
        ("logo.svg", vec!["still", "display"]),
    ] {
        let file = inline(&server, &agent, &task, name).await;
        let response = preview(&server, &browser, file["id"].as_str().unwrap(), "1").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert!(!response.headers().contains_key("etag"));
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["state"], "preparing");
        assert!(body["reason"].is_null() && body["detail"].is_null());
        assert_eq!(
            body["renditions"],
            json!(
                kinds
                    .into_iter()
                    .map(|kind| json!({"kind":kind,"state":"preparing","reason":null,"parts":0}))
                    .collect::<Vec<_>>()
            )
        );
        assert_eq!(
            body["facts"],
            json!({"width":null,"height":null,"pages":null,"slide_hashes":null,"duration_ms":null,"rows":null,"columns":null,"sheets":null,"entries":null,"frame_interval_ms":null,"plays_from_source":null})
        );
        assert!(body["changed_slides"].is_null());
        let id = body["version_id"].as_str().unwrap();
        Uuid::parse_str(id).unwrap();
        assert_eq!(
            preview(&server, &browser, file["id"].as_str().unwrap(), id)
                .await
                .json::<Value>()
                .await
                .unwrap(),
            body
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn get_file_preview_reads_failed_when_over_limit_or_without_preview() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let big = large_image(&server, &agent, &task).await;
    let response = preview(&server, &browser, big["file"]["id"].as_str().unwrap(), "1").await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["state"], "failed");
    assert_eq!(body["reason"], "over_limit");
    assert_eq!(body["detail"], "52 MB; previews stop at 40 MB");
    assert_eq!(body["renditions"], json!([]));
    for name in ["empty.pdf", "clip.mp4", "song.mp3", "blob.bin"] {
        let file = inline(&server, &agent, &task, name).await;
        let response = preview(&server, &browser, file["id"].as_str().unwrap(), "1").await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["state"], "failed");
        assert_eq!(body["reason"], "no_preview");
        assert_eq!(body["detail"], "no preview for this kind");
        assert_eq!(body["renditions"], json!([]));
    }
    server.stop().await;
}

#[tokio::test]
async fn get_file_preview_refuses_other_callers_namespaces_and_versions() {
    let server = Server::restart_with_users_configured(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| settings["release"]["previews"] = json!(true),
    )
    .await;
    let (person, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = inline(&server, &agent, &task, "notes.md").await;
    let id = file["id"].as_str().unwrap();
    for caller in [&person, &agent] {
        assert_problem(
            preview(&server, caller, id, "1").await,
            StatusCode::FORBIDDEN,
            "caller.browser_only",
        )
        .await;
    }
    assert_preview_versions(&server, &browser, id).await;
    assert_preview_namespaces(&server, &browser, &person, id).await;
    server.stop().await;
}

async fn inline(server: &Server, agent: &Value, task: &Value, name: &str) -> Value {
    let bytes = if name == "empty.pdf" {
        include_bytes!("../../../../libs/rust/core/tests/fixtures/empty.pdf").as_slice()
    } else {
        b"ok".as_slice()
    };
    let response = registration(server, agent, SPACE, task["task_id"].as_str().unwrap(), json!({"name":name,"size":bytes.len(),"description":"Preview source","content":BASE64_STANDARD.encode(bytes),"encoding":"base64"})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

async fn preview(server: &Server, caller: &Value, file: &str, version: &str) -> Response {
    server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/team/spaces/{SPACE}/files/{file}/versions/{version}/preview"),
            "127.0.0.1",
        )
        .bearer_auth(caller["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

async fn large_image(server: &Server, agent: &Value, task: &Value) -> Value {
    let response = registration(
        server,
        agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":"big.png","size":52_000_000,"description":"Large image"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut store: Value = response.json().await.unwrap();
    let mut offset = 0;
    while offset < 52_000_000 {
        let count = (52_000_000 - offset).min(8 * 1024 * 1024);
        let response = server
            .client
            .post(format!(
                "{}&offset={offset}",
                store["upload"].as_str().unwrap()
            ))
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("content-type", "application/octet-stream")
            .body(vec![0_u8; count])
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        offset += count;
    }
    store["declared_size"] = json!(52_000_000);
    let response = complete(server, agent, &store).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    store
}

async fn assert_preview_versions(server: &Server, browser: &Value, id: &str) {
    let current: Value = preview(server, browser, id, "1")
        .await
        .json()
        .await
        .unwrap();
    let uppercase = current["version_id"].as_str().unwrap().to_ascii_uppercase();
    for version in [
        "2",
        "0",
        "01",
        "abc",
        &uppercase,
        "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
    ] {
        assert_problem(
            preview(server, browser, id, version).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
}

async fn assert_preview_namespaces(server: &Server, browser: &Value, person: &Value, id: &str) {
    let path = format!("/v1/namespaces/team/spaces/{SPACE}/files/{id}/versions/1/preview");
    assert_problem(
        request(server, person, Method::GET, &path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let response = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let bob: Value = response.json().await.unwrap();
    assert_problem(
        preview(server, &bob, id, "1").await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for caller in [browser, &bob] {
        let path = path.replacen("/namespaces/team/", "/namespaces/bob/", 1);
        let response = server
            .internal(Method::GET, &path, "127.0.0.1")
            .bearer_auth(caller["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
}
