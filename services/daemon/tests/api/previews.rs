use std::time::Duration;

use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::agents::agent_files::helpers::{complete, prepare, registration};
use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem,
    create_password_session_ok, mcp_call, password_session, request,
};
use crate::tasks::helpers::SPACE;

const LOGO_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60">
<rect width="60" height="60" fill="#c00000"/>
<text x="62" y="30" font-size="12">Logo &#x4E2D;&#x6587;</text>
<image x="0" y="0" width="60" height="60" href="/srv/private/badge.png"/>
</svg>"##;

#[tokio::test]
async fn get_file_preview_reads_ready_for_images_and_svgs() {
    let server = Server::start().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    // turned.jpg is 80 × 40 with a quarter turn in its orientation tag; moving.gif repeats its first frame.
    let cases: [(&str, &[u8], u32, u32); 4] = [
        (
            "turned.jpg",
            include_bytes!("../fixtures/turned.jpg"),
            40,
            80,
        ),
        (
            "moving.gif",
            include_bytes!("../fixtures/moving.gif"),
            60,
            30,
        ),
        (
            "moving.webp",
            include_bytes!("../fixtures/moving.webp"),
            60,
            30,
        ),
        ("logo.svg", LOGO_SVG.as_bytes(), 120, 60),
    ];
    for (name, bytes, width, height) in cases {
        let file = store_inline(&server, &agent, &task, name, bytes).await;
        let id = file["id"].as_str().unwrap();
        let body = ready_state(&server, &browser, id).await;
        assert_eq!(body["state"], "ready", "{name}");
        assert!(body["reason"].is_null() && body["detail"].is_null());
        assert_eq!(
            body["renditions"],
            json!([
                {"kind":"still","state":"ready","reason":null,"parts":3},
                {"kind":"display","state":"ready","reason":null,"parts":1},
            ]),
            "{name}"
        );
        assert_eq!(
            body["facts"],
            json!({"width":width,"height":height,"pages":null,"slide_hashes":null,"duration_ms":null,"rows":null,"columns":null,"sheets":null,"entries":null,"frame_interval_ms":null,"plays_from_source":null}),
            "{name}"
        );
        assert!(body["changed_slides"].is_null());
        let version = body["version_id"].as_str().unwrap();
        Uuid::parse_str(version).unwrap();
        let response = preview(&server, &browser, id, version).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert!(!response.headers().contains_key("etag"));
        assert_eq!(response.json::<Value>().await.unwrap(), body);
    }
    server.stop().await;
}

#[tokio::test]
async fn store_file_and_read_preview_name_configured_limit_when_file_is_past_it() {
    let server = Server::start().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let old = large_image(&server, &agent, &task, ("old.png", 11_000_000)).await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |settings| {
        settings["files"]["largest_file"] = json!("10MB");
    })
    .await;

    let refused = registration(
        &server,
        &agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":"scan.png","size":11_000_000,"description":"Scan"}),
    )
    .await;

    let problem = assert_problem(refused, StatusCode::UNPROCESSABLE_ENTITY, "file.too_large").await;
    assert_eq!(
        problem["detail"],
        "scan.png is 11 MB; this server takes files up to 10 MB. Record a link instead."
    );
    let response = preview(&server, &browser, old["file"]["id"].as_str().unwrap(), "1").await;
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["detail"], "11 MB; previews stop at 10 MB");
    let token = agent["access_token"].as_str().unwrap();
    let response = mcp_call(&server, "tools/list", NEWEST_VERSION, token).await;
    let tools = response.text().await.unwrap();
    assert!(tools.contains("up to 10 MB"), "{tools}");
    server.stop().await;
}

#[tokio::test]
async fn get_file_preview_refuses_other_callers_namespaces_and_versions() {
    let server = Server::restart_with_users(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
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
    let path = preview_path(id, "1");
    assert_preview_namespaces(&server, &browser, &person, &path).await;
    server.stop().await;
}

#[tokio::test]
async fn preview_text_reads_plain_text_lines() {
    let server = Server::start().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let text = "one\r\ntwo\u{200B}x\nthree\n".as_bytes();
    let file = store_inline(&server, &agent, &task, "report.txt", text).await;
    let id = file["id"].as_str().unwrap();
    let body = text_state(&server, &browser, id, "ready").await;
    assert!(body["reason"].is_null() && body["detail"].is_null());
    let lines = json!({"form":"lines","language":null,"lines":[
        {"number":1,"spans":[{"text":"one","marks":[]}]},
        {"number":2,"spans":[{"text":"two","marks":[]},{"text":"\u{200B}","marks":["hidden"]},{"text":"x","marks":[]}]},
        {"number":3,"spans":[{"text":"three","marks":[]}]},
    ],"cut":null,"hidden_runs":1});
    for version in ["1", body["version_id"].as_str().unwrap()] {
        let response = preview_text(&server, &browser, id, version).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.json::<Value>().await.unwrap(), lines);
    }
    server.stop().await;
}

#[tokio::test]
async fn preview_text_refuses_unready_absent_and_other_callers() {
    let server = Server::restart_with_users(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
    )
    .await;
    let (person, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    // Each of the link's 8,000 spans repeats its address, so the blocks pass the rendition's bound.
    let text = format!(
        "[{}](https://example.com/{})",
        "`a`b".repeat(4_000),
        "c".repeat(200_000)
    );
    let markdown = store_inline(&server, &agent, &task, "notes.md", text.as_bytes()).await;
    let id = markdown["id"].as_str().unwrap();
    text_state(&server, &browser, id, "failed").await;
    let response = preview_text(&server, &browser, id, "1").await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "previews.not_ready");
    assert_eq!(body["state"], "failed");
    assert_eq!(body["reason"], "failed");
    assert_eq!(body["exit_code"], 1);
    let image = inline(&server, &agent, &task, "photo.png").await;
    let response = preview_text(&server, &browser, image["id"].as_str().unwrap(), "1").await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    let file = inline(&server, &agent, &task, "report.txt").await;
    let id = file["id"].as_str().unwrap();
    for caller in [&person, &agent] {
        let response = preview_text(&server, caller, id, "1").await;
        assert_problem(response, StatusCode::FORBIDDEN, "caller.browser_only").await;
    }
    let path = format!("{}/text", preview_path(id, "1"));
    assert_preview_namespaces(&server, &browser, &person, &path).await;
    server.stop().await;
}

pub(crate) async fn inline(server: &Server, agent: &Value, task: &Value, name: &str) -> Value {
    let bytes = match name {
        "empty.pdf" => {
            include_bytes!("../../../../libs/rust/core/tests/fixtures/empty.pdf").as_slice()
        }
        "photo.png" => include_bytes!("../fixtures/photo.png").as_slice(),
        _ => b"ok".as_slice(),
    };
    store_inline(server, agent, task, name, bytes).await
}

pub(crate) async fn store_inline(
    server: &Server,
    agent: &Value,
    task: &Value,
    name: &str,
    bytes: &[u8],
) -> Value {
    let response = registration(server, agent, SPACE, task["task_id"].as_str().unwrap(), json!({"name":name,"size":bytes.len(),"description":"Preview source","content":BASE64_STANDARD.encode(bytes),"encoding":"base64"})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

pub(crate) async fn preview(
    server: &Server,
    caller: &Value,
    file: &str,
    version: &str,
) -> Response {
    internal_get(server, caller, &preview_path(file, version)).await
}

pub(crate) async fn preview_text(
    server: &Server,
    caller: &Value,
    file: &str,
    version: &str,
) -> Response {
    let path = format!("{}/text", preview_path(file, version));
    internal_get(server, caller, &path).await
}

pub(crate) fn preview_path(file: &str, version: &str) -> String {
    format!("/v1/namespaces/team/spaces/{SPACE}/files/{file}/versions/{version}/preview")
}

pub(crate) async fn internal_get(server: &Server, caller: &Value, path: &str) -> Response {
    server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(caller["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

pub(crate) async fn text_state(server: &Server, browser: &Value, file: &str, state: &str) -> Value {
    rendition_state(server, browser, file, ("text", state)).await
}

/// Waits until the version's rendition of `kind` reads `state`.
pub(crate) async fn rendition_state(
    server: &Server,
    browser: &Value,
    file: &str,
    (kind, state): (&str, &str),
) -> Value {
    timeout(TEST_TIMEOUT, async {
        loop {
            let response = preview(server, browser, file, "1").await;
            let body: Value = response.json().await.unwrap();
            let renditions = body["renditions"].as_array().unwrap().iter();
            if renditions
                .filter(|rendition| rendition["kind"] == kind)
                .any(|rendition| rendition["state"] == state)
            {
                return body;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap()
}

/// Waits until the version's own state is no longer `preparing`.
pub(crate) async fn ready_state(server: &Server, browser: &Value, file: &str) -> Value {
    timeout(TEST_TIMEOUT, async {
        loop {
            let response = preview(server, browser, file, "1").await;
            let body: Value = response.json().await.unwrap();
            if body["state"] != "preparing" {
                return body;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap()
}

pub(crate) async fn upload_large_parts(
    server: &Server,
    agent: &Value,
    task: &Value,
    (name, size): (&str, usize),
) -> Value {
    let response = registration(
        server,
        agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":name,"size":size,"description":"Large image"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut store: Value = response.json().await.unwrap();
    let mut offset = 0;
    while offset < size {
        let count = (size - offset).min(8 * 1024 * 1024);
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
    store["declared_size"] = json!(size);
    store
}

pub(crate) async fn large_image(
    server: &Server,
    agent: &Value,
    task: &Value,
    (name, size): (&str, usize),
) -> Value {
    let store = upload_large_parts(server, agent, task, (name, size)).await;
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

pub(crate) async fn assert_preview_namespaces(
    server: &Server,
    browser: &Value,
    person: &Value,
    path: &str,
) {
    assert_problem(
        request(server, person, Method::GET, path, Value::Null).await,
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
        internal_get(server, &bob, path).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for caller in [browser, &bob] {
        let path = path.replacen("/namespaces/team/", "/namespaces/bob/", 1);
        let response = internal_get(server, caller, &path).await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
}
