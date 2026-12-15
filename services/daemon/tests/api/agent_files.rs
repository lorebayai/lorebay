use crate::helpers as api_helpers;
use crate::idempotency;
use crate::tasks::helpers as task_helpers;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use lorebay_testkit::object_store::object_store;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use api_helpers::{
    Server, assert_problem, held_upload, namespace_space_path, raw_upload, read_headers, request,
    upload,
};
use task_helpers::{SPACE, create, read, setup};

use helpers::{complete, content, prepare, register, registration};

mod download;
pub(crate) mod helpers;
mod records;

const MIB: usize = 1024 * 1024;

#[tokio::test]
async fn upload_file_stores_parts_and_downloads_attachment() {
    let (server, person, agent) = setup().await;
    round_trip(&server, &person, &agent).await;
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one inline upload flow includes replay and refused-key reuse"
)]
async fn upload_file_stores_inline_content() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Inline files").await;
    let mut observed = Vec::new();
    let mut expected = Vec::new();
    for suffix in [
        "/tasks/T-999/upload",
        "/files/F-999/upload?store=01900000-0000-7000-8000-000000000000&sent=0",
    ] {
        let path = format!("{}{suffix}", namespace_space_path("missing"));
        let response = server
            .internal(Method::POST, &path, "127.0.0.1")
            .bearer_auth(person["access_token"].as_str().unwrap())
            .header("Idempotency-Key", uuid::Uuid::now_v7().to_string());
        let response = if suffix.starts_with("/tasks") {
            response.json(&json!({"name":"file.txt","size":0,"description":"File"}))
        } else {
            response
        };
        let response = response.send().await.unwrap();
        let status = response.status();
        let problem = response.json::<Value>().await.unwrap();
        observed.push((path.clone(), status, problem["code"].clone()));
        expected.push((path, StatusCode::FORBIDDEN, json!("task.agent_only")));
    }
    assert_eq!(observed, expected);
    assert_inline_files(&server, &agent, &task).await;
    assert_inline_refusals(&server, &agent, &task).await;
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

#[tokio::test]
async fn upload_file_round_trips_on_s3() {
    let object = object_store().await.unwrap();
    let server = Server::configured(|config| {
        config["storage"] = json!({"blob_store":"s3","s3":{"bucket":object.bucket(),"endpoint":object.endpoint(),
            "region":object.region(),"access_key_id":object.access_key_id(),"secret_access_key":object.secret_access_key()}});
    }).await;
    let (person, agent, _) = prepare(&server).await;
    round_trip(&server, &person, &agent).await;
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
    assert_eq!(store["version"], 1);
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
        assert_eq!(response.json::<Value>().await.unwrap()["received"], end);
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
    for (name, bytes, encoding, text) in [
        (
            "report.txt",
            format!("sk-{}\0", "1234567890abcdefghijkl").into_bytes(),
            "utf-8",
            "",
        ),
        ("image.png", vec![7; MIB], "base64", bearer.as_str()),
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
        assert_eq!(response.bytes().await.unwrap(), bytes);
    }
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
        (json!({"content":"long","encoding":"utf-8"}), "content"),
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
    }
}

async fn assert_wrong_store(server: &Server, agent: &Value, task: &Value, store: &Value) {
    let other = register(server, agent, task, 4).await;
    let wrong = store["upload"]
        .as_str()
        .unwrap()
        .replace(store["id"].as_str().unwrap(), other["id"].as_str().unwrap());
    let wrong = wrong.replace(
        &format!("store={}", other["id"].as_str().unwrap()),
        &format!("store={}", store["id"].as_str().unwrap()),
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
