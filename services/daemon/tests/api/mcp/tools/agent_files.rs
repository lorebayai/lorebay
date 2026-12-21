use std::fs;
use std::os::unix::fs::PermissionsExt;

use base64::{Engine, prelude::BASE64_STANDARD};
use lorebay_http::ApiTime;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::join_agent_in_space;
use crate::helpers::{
    NEWEST_VERSION, Server, authorize_for, call, call_error, call_version, create_space, file_key,
    initialize, login, task_key, upload_ok, with_millis,
};
use crate::tasks::helpers::{self as tasks, SPACE};

#[tokio::test]
async fn upload_agent_file_completes_with_private_directories_under_any_umask() {
    for umask in [0o277, 0o000, 0o022, 0o077, 0o777] {
        let server = Server::executable_with_umask(Some(umask)).await;
        let person = server.tokens().await;
        create_space(&server, &person, "Team").await;
        let agent = authorize_for(&server, &person, "Upload agent").await;
        let task = tasks::create(&server, &agent, SPACE, "Private upload").await;
        let store = register(&server, &agent, &task, 8).await;
        assert_eq!(
            fs::metadata(server.directory.path().join("data/blobs"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        upload_ok(&server, &agent, &store, "The file").await;
        let file = complete(&server, &agent, &store).await;
        assert_eq!(file["size"], 8);
        assert_completed(&server, &person, &agent, &task, (&file, true)).await;
        let download = call(
            &server,
            &agent,
            "get_file_url",
            json!({"file_id":file["id"]}),
        )
        .await;
        let response = server
            .client
            .get(download["download"].as_str().unwrap())
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "umask {umask:03o}");
        assert_eq!(response.bytes().await.unwrap(), "The file");
        server.stop().await;
    }
}

#[tokio::test]
async fn call_upload_agent_file_starts_then_completes_and_lists_agent_file() {
    let (server, person, agent) = tasks::setup().await;
    for version in [NEWEST_VERSION, "2025-03-26", "2025-06-18", "2025-11-25"] {
        if version != NEWEST_VERSION {
            initialize(&server, &agent, version).await;
        }
        let task = call_version(
            &server,
            &agent,
            "start_task",
            json!({"space_id":server.space_id(),"title":version}),
            version,
        )
        .await;
        let store = call_version(&server,&agent,"upload_file",json!({"task_id":task["task_id"],"name":"report.txt","description":"password=secret12", "text":format!("Bearer {}", "abcdefghijklmnop"),"size":8}),version).await;
        let key = store["key"].as_str().unwrap();
        assert_eq!(
            store["removed"],
            json!([
                format!("1 secret removed from {key}'s description; rotate it."),
                format!("1 secret removed from {key}'s image text; rotate it.")
            ])
        );
        assert_eq!(store["task_title"], version);
        assert!(store["key"].as_str().unwrap().starts_with("F-"));
        assert!(store["expires_at"].as_i64().unwrap() > 0);
        let before = read_task(&server, &agent, &task).await;
        assert_eq!(before["files"], json!([]));
        upload_ok(&server, &agent, &store, "The file").await;
        assert_eq!(read_task(&server, &agent, &task).await, before);
        let file = call_version(
            &server,
            &agent,
            "upload_file",
            json!({"store_id":store["id"],"sent":8}),
            version,
        )
        .await;
        assert_eq!(file["key"], store["key"]);
        assert_eq!(file["task_title"], version);
        assert_eq!(file["file_name"], "report.txt");
        assert_eq!(file["summary"], "password=[secret removed by Lorebay]");
        assert_eq!(file["size"], 8);
        assert!(file["completed_at"].as_i64().unwrap() >= file["created_at"].as_i64().unwrap());
        assert_completed(&server, &person, &agent, &task, (&file, true)).await;
        assert_store_id_part5_once(&server, &agent, &store, version).await;
        let inline = call_version(&server, &agent, "upload_file", json!({"task_id":task["task_id"],"name":"inline.txt","description":"password=secret12","text":format!("Bearer {}", "abcdefghijklmnop"),"content":"Clean inline file content","encoding":"utf-8","size":25}), version).await;
        assert_inline_secret_scan(&inline);
    }
    assert_mcp_scan_refusals(&server, &agent).await;
    server.stop().await;
}

async fn assert_store_id_part5_once(server: &Server, agent: &Value, store: &Value, version: &str) {
    let store_id = store["id"].as_str().unwrap();
    let session_id = format!("s-store-{version}");
    let first = call_version(
        server,
        agent,
        "upload_file",
        json!({"store_id": store_id, "sent": 8, "session_id": session_id}),
        version,
    )
    .await;
    assert!(
        first["space_context"]["rules"].is_array() && first["space_context"]["map"].is_object()
    );
    let second = call_version(
        server,
        agent,
        "upload_file",
        json!({"store_id": store_id, "sent": 8, "session_id": session_id}),
        version,
    )
    .await;
    assert!(second.get("space_context").is_none() && second.get("session_start").is_none());
}

fn assert_inline_secret_scan(inline: &Value) {
    let inline_key = inline["key"].as_str().unwrap();
    assert_eq!(
        inline["removed"],
        json!([
            format!("1 secret removed from {inline_key}'s description; rotate it."),
            format!("1 secret removed from {inline_key}'s image text; rotate it.")
        ])
    );
    assert_eq!(inline["scanned"], true);
    assert_eq!(inline["summary"], "password=[secret removed by Lorebay]");
    assert_eq!(inline["text"], "Bearer [secret removed by Lorebay]");
}

#[tokio::test]
async fn call_upload_agent_file_fails_with_error_result_when_name_is_empty() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Validated file").await;
    for field in ["name", "description", "text"] {
        let mut arguments =
            json!({"task_id":task["task_id"],"name":"report.txt","description":"Valid","size":0});
        arguments[field] = json!("Bad\0text");
        let error = call_error(&server, &agent, "upload_file", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], field);
        assert_eq!(error["errors"][0]["code"], "invalid");
    }
    for body in [
        json!({"name":"","description":"Valid"}),
        json!({"name":"   ","description":"Valid"}),
        json!({"name":"x".repeat(256),"description":"Valid"}),
        json!({"name":"界".repeat(86),"description":"Valid"}),
        json!({"name":"report.txt","description":""}),
        json!({"name":"report.txt","description":"x".repeat(501)}),
        json!({"name":"report.txt","description":"Valid","unknown":"private-sentinel"}),
        json!({"name":false,"description":"Valid"}),
        json!({"name":null,"description":"Valid"}),
        json!({"name":"report.txt"}),
        json!({"description":"Valid"}),
        json!({"name":"report.txt","description":"Valid","size":-1}),
        json!({"name":"report.txt","description":"Valid","size":0.5}),
    ] {
        let mut arguments = json!({"task_id":task["task_id"],"size":0});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        let error = call_error(&server, &agent, "upload_file", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert!(!error["errors"].as_array().unwrap().is_empty());
        assert!(!error.to_string().contains("private-sentinel"));
    }
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await["files"],
        json!([])
    );
    let store = call(&server,&agent,"upload_file",json!({"task_id":task["task_id"],"name":"界".repeat(85),"description":"界".repeat(500),"size":0})).await;
    assert_eq!(store["key"], file_key(1));
    let file = complete(&server, &agent, &store).await;
    assert_eq!(file["size"], 0);
    assert_completed(&server, &person, &agent, &task, (&file, false)).await;
    server.stop().await;
}

#[tokio::test]
async fn call_upload_agent_file_succeeds_when_part_is_resent() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Retry upload").await;
    let store = register(&server, &agent, &task, 8).await;
    upload_ok(&server, &agent, &store, "Original").await;
    upload_ok(&server, &agent, &store, "Original").await;
    let file = complete(&server, &agent, &store).await;
    assert_eq!(file["size"], 8);
    assert_completed(&server, &person, &agent, &task, (&file, true)).await;
    let before = read_task(&server, &agent, &task).await;
    assert_eq!(complete(&server, &agent, &store).await, file);
    assert_eq!(read_task(&server, &agent, &task).await, before);
    server.stop().await;
}

#[tokio::test]
async fn call_upload_agent_file_refuses_incomplete_store() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Pending upload").await;
    let store = register(&server, &agent, &task, 9).await;
    for (id, code) in [
        (store["id"].as_str().unwrap(), "file.store_incomplete"),
        ("unknown", "not_found.generic"),
        ("F-1", "not_found.generic"),
    ] {
        assert_eq!(
            call_error(
                &server,
                &agent,
                "upload_file",
                json!({"store_id":id,"sent":9})
            )
            .await["code"],
            code
        );
    }
    for arguments in [
        json!({"store_id":store["id"]}),
        json!({"store_id":false,"sent":9}),
        json!({"store_id":store["id"],"sent":-1}),
        json!({"store_id":store["id"],"sent":0.5}),
        json!({"store_id":store["id"],"sent":9,"unknown":"private-sentinel"}),
    ] {
        let error = call_error(&server, &agent, "upload_file", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert!(!error.to_string().contains("private-sentinel"));
    }
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await["files"],
        json!([])
    );
    upload_ok(&server, &agent, &store, "Recovered").await;
    let file = complete(&server, &agent, &store).await;
    assert_eq!(file["size"], 9);
    assert_completed(&server, &person, &agent, &task, (&file, true)).await;
    server.stop().await;
}

#[tokio::test]
async fn call_upload_agent_file_fails_when_task_is_outside_writable_party() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Alice task").await;
    register(&server, &agent, &task, 8).await;
    let bob = login(&server, "bob").await;
    let outsider = authorize_for(&server, &bob, "Bob agent").await;
    for id in ["unknown", &task_key(1), task["task_id"].as_str().unwrap()] {
        assert_refused_start(&server, &outsider, id, "not_found.generic").await;
    }
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    join_agent_in_space(&server, &bob, &outsider, server.space_id(), "Bob agent").await;
    assert_refused_start(
        &server,
        &outsider,
        task["task_id"].as_str().unwrap(),
        "task.not_holder",
    )
    .await;
    let own = tasks::create(&server, &outsider, SPACE, "Bob task").await;
    let own_store = register(&server, &outsider, &own, 1).await;
    tasks::space_member(&server, &person, Method::PATCH, "viewer").await;
    assert_refused_start(
        &server,
        &outsider,
        own["task_id"].as_str().unwrap(),
        "space.permission_required",
    )
    .await;
    assert_eq!(
        call_error(
            &server,
            &outsider,
            "upload_file",
            json!({"store_id":own_store["id"],"sent":1})
        )
        .await["code"],
        "space.permission_required"
    );
    tasks::space_member(&server, &person, Method::DELETE, "").await;
    assert_refused_start(
        &server,
        &outsider,
        own["task_id"].as_str().unwrap(),
        "space.sponsor_removed",
    )
    .await;
    for key in [task_key(1), task_key(2)] {
        assert_eq!(
            tasks::read(&server, &person, &key).await["files"],
            json!([])
        );
    }
    assert_eq!(
        register(&server, &agent, &task, 8).await["key"],
        file_key(1)
    );
    server.stop().await;
}

#[tokio::test]
async fn call_upload_agent_file_refuses_publication_when_task_is_done() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Before ending").await;
    let store = register(&server, &agent, &task, 7).await;
    let peer = authorize_for(&server, &person, "Other reporter").await;
    let refused = call_error(
        &server,
        &peer,
        "upload_file",
        json!({"store_id":store["id"],"sent":7}),
    )
    .await;
    assert_eq!(refused["code"], "task.not_holder");
    let ended = call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":task["task_id"],"state":"done","result":{"headline":"Done"}}),
    )
    .await;
    let error = call_error(
        &server,
        &agent,
        "upload_file",
        json!({"task_id":task["task_id"],"name":"rejected.txt","description":"Rejected","size":0}),
    )
    .await;
    assert_eq!(error["code"], "task.state_invalid");
    assert_eq!(
        error["detail"],
        "Operation is not allowed while the task is done; create a new task"
    );
    upload_ok(&server, &agent, &store, "Pending").await;
    let refused = call_error(
        &server,
        &agent,
        "upload_file",
        json!({"store_id":store["id"],"sent":7}),
    )
    .await;
    assert_eq!(refused["code"], "task.state_invalid");
    let after = read_task(&server, &agent, &task).await;
    assert_eq!(after["state"], "done");
    assert_eq!(after["ended_at"], ended["ended_at"]);
    assert_eq!(after["files"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn call_get_agent_file_url_returns_address_that_serves_file() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Shared file").await;
    let store = register(&server, &agent, &task, 15).await;
    upload_ok(&server, &agent, &store, "Download bytes\0").await;
    complete(&server, &agent, &store).await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "viewer").await;
    let reader = authorize_for(&server, &bob, "File reader").await;
    let before = tasks::read(&server, &person, &task_key(1)).await;
    for version in [NEWEST_VERSION, "2025-03-26", "2025-06-18", "2025-11-25"] {
        if version != NEWEST_VERSION {
            initialize(&server, &reader, version).await;
        }
        let download = call_version(
            &server,
            &reader,
            "get_file_url",
            json!({"file_id":store["file_id"]}),
            version,
        )
        .await;
        let url = download["download"].as_str().unwrap();
        assert!(url.contains("/api/v1/namespaces/team/spaces/"));
        assert!(url.ends_with("/content?v=1"));
        let response = server
            .client
            .get(url)
            .bearer_auth(reader["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.bytes().await.unwrap(), "Download bytes\0");
    }
    assert_eq!(
        read_task(&server, &reader, &task).await,
        tasks::mcp_task(before.clone())
    );
    assert_eq!(tasks::read(&server, &person, &task_key(1)).await, before);
    server.stop().await;
}

#[tokio::test]
async fn call_get_agent_file_url_fails_when_agent_file_is_not_readable() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Pending file").await;
    let store = register(&server, &agent, &task, 1).await;
    for file_id in [
        store["file_id"].clone(),
        json!("unknown"),
        json!(file_key(1)),
        json!(task_key(1)),
    ] {
        assert_eq!(
            call_error(&server, &agent, "get_file_url", json!({"file_id":file_id})).await["code"],
            "not_found.generic"
        );
    }
    let bob = login(&server, "bob").await;
    let outsider = authorize_for(&server, &bob, "Outsider").await;
    upload_ok(&server, &agent, &store, "x").await;
    let file = complete(&server, &agent, &store).await;
    assert_eq!(
        call_error(
            &server,
            &outsider,
            "get_file_url",
            json!({"file_id":file["id"]})
        )
        .await["code"],
        "not_found.generic"
    );
    for arguments in [
        json!({}),
        json!({"file_id":false}),
        json!({"file_id":null}),
        json!({"file_id":file["id"],"task_id":task["task_id"]}),
    ] {
        let error = call_error(&server, &agent, "get_file_url", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert!(!error["errors"].as_array().unwrap().is_empty());
    }
    assert_completed(&server, &person, &agent, &task, (&file, true)).await;
    server.stop().await;
}

async fn register(server: &Server, agent: &Value, task: &Value, size: usize) -> Value {
    call(server,agent,"upload_file",json!({"task_id":task["task_id"],"name":"report.txt","description":"The report","size":size})).await
}

async fn complete(server: &Server, agent: &Value, store: &Value) -> Value {
    call(
        server,
        agent,
        "upload_file",
        json!({"store_id":store["id"],"sent":store["declared_size"]}),
    )
    .await
}

async fn read_task(server: &Server, agent: &Value, task: &Value) -> Value {
    call(
        server,
        agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await
}

async fn assert_completed(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    (file, scanned): (&Value, bool),
) {
    assert_eq!(file["scanned"], scanned);
    assert_eq!(file["task_id"], task["task_id"]);
    let fetched = tasks::read(server, person, task["key"].as_str().unwrap()).await;
    let mut expected = file.clone();
    let expected_obj = expected.as_object_mut().unwrap();
    expected_obj.remove("task_id");
    expected_obj.remove("task_title");

    assert_eq!(with_millis(fetched)["files"][0], expected);
    assert_eq!(read_task(server, agent, task).await["files"][0], expected);
}

async fn assert_refused_start(server: &Server, agent: &Value, task: &str, code: &str) {
    assert_eq!(
        call_error(
            server,
            agent,
            "upload_file",
            json!({"task_id":task,"name":"a","description":"b","size":0})
        )
        .await["code"],
        code
    );
}

async fn assert_mcp_scan_refusals(server: &Server, agent: &Value) {
    let task = &tasks::create(server, agent, SPACE, "Scanned uploads").await;
    let text = "one\ntwo\nthree\npassword=secret12";
    let arguments = json!({"task_id":task["task_id"],"name":"launch.env","description":"Config","content":text,"encoding":"utf-8","size":text.len(),"idempotency_key":uuid::Uuid::now_v7()});
    for _ in 0..2 {
        let error = call_error(server, agent, "upload_file", arguments.clone()).await;
        assert_eq!(error["code"], "file.secret_found");
        assert_eq!(
            error["detail"],
            "launch.env holds a secret on line 4; remove it and store again."
        );
        assert!(!error.to_string().contains("secret12"));
    }
    let store = call(server, agent, "upload_file", json!({"task_id":task["task_id"],"name":"launch.env","description":"Config","size":text.len()})).await;
    upload_ok(server, agent, &store, text).await;
    let bytes = include_bytes!("../../../../../../libs/rust/renderer/tests/fixtures/locked.pdf");
    let error = call_error(server, agent, "upload_file", json!({"task_id":task["task_id"],"name":"locked.pdf","description":"PDF","content":BASE64_STANDARD.encode(bytes),"encoding":"base64","size":bytes.len()})).await;
    assert_eq!(error["code"], "file.scan_unfinished");
    let binary = call(server, agent, "upload_file", json!({"task_id":task["task_id"],"name":"data.bin","description":"Binary","content":text,"encoding":"utf-8","size":text.len()})).await;
    assert_eq!(binary["scanned"], false);
    let read = read_task(server, agent, task).await;
    assert_eq!(read["files"].as_array().unwrap().len(), 1);
    assert_eq!(read["files"][0]["scanned"], false);
    for ended in [false, true] {
        if ended {
            call(
                server,
                agent,
                "finish_task",
                json!({"task_id":task["task_id"],"state":"done","result":{"headline":"Done"}}),
            )
            .await;
        }
        let error = call_error(
            server,
            agent,
            "upload_file",
            json!({"store_id":store["id"],"sent":text.len()}),
        )
        .await;
        assert_eq!(error["code"], "file.secret_found");
        assert!(error["detail"].as_str().unwrap().contains("line 4"));
    }
}

#[tokio::test]
async fn call_list_files_pages_library_and_task_for_viewer_and_refuses_other_space() {
    let (server, person, agent) = tasks::setup().await;
    let (first, second, supporting, requested, second_file) =
        setup_list_files_data(&server, &agent).await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "viewer").await;
    let viewer = authorize_for(&server, &bob, "Viewer reader").await;
    assert_list_files_library(&server, &viewer, &first, &second, &second_file).await;
    assert_list_files_task(&server, &viewer, &first, &requested, &supporting).await;
    assert_list_files_refusals(&server, &person, &viewer).await;
    server.stop().await;
}

#[tokio::test]
async fn call_get_file_returns_text_or_metadata_and_enforces_versions_and_access() {
    let (server, person, agent) = tasks::setup().await;
    let (raw_md, text_file, image_file, bin_file, incomplete) =
        upload_get_file_fixtures(&server, &agent).await;
    let updated = upload_inline_text(
        &server,
        &agent,
        &json!({"task_id": text_file["task_id"]}),
        (
            "notes.md",
            "Updated notes",
            "supporting",
            "Revised Markdown",
        ),
    )
    .await;
    assert_eq!(updated["id"], text_file["id"]);
    assert_eq!(updated["version"], 2);
    assert_ne!(updated["hash"], text_file["hash"]);
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "viewer").await;
    let viewer = authorize_for(&server, &bob, "Viewer reader").await;
    assert_get_file_versions(&server, &viewer, &text_file, raw_md).await;
    let first_file = call(
        &server,
        &viewer,
        "get_file",
        json!({"file_id": text_file["id"], "session_id": "s-file"}),
    )
    .await;
    assert!(
        first_file["space_context"]["rules"].is_array()
            && first_file["space_context"]["map"].is_object()
    );
    let second_file = call(
        &server,
        &viewer,
        "get_file",
        json!({"file_id": text_file["id"], "session_id": "s-file"}),
    )
    .await;
    assert!(
        second_file.get("space_context").is_none() && second_file.get("session_start").is_none()
    );
    assert_get_file_nontext(&server, &viewer, &image_file, &bin_file).await;
    assert_get_file_refusals(&server, &person, &viewer, (&text_file, &incomplete)).await;
    server.stop().await;
}

async fn setup_list_files_data(
    server: &Server,
    agent: &Value,
) -> (Value, Value, Value, Value, Value) {
    let first = tasks::create(server, agent, SPACE, "First task").await;
    let supporting = upload_inline_text(
        server,
        agent,
        &first,
        (
            "notes.txt",
            "Supporting notes",
            "supporting",
            "Supporting body",
        ),
    )
    .await;
    let requested = upload_inline_text(
        server,
        agent,
        &first,
        ("summary.md", "Requested summary", "requested", "# Summary"),
    )
    .await;
    register(server, agent, &first, 8).await;
    let secret = "password=secret12";
    let _ = call_error(
        server,
        agent,
        "upload_file",
        json!({
            "task_id": first["task_id"],
            "name": "secret.env",
            "description": "Secret",
            "content": secret,
            "encoding": "utf-8",
            "size": secret.len(),
        }),
    )
    .await;
    let second = tasks::create(server, agent, SPACE, "Second task").await;
    let second_file = upload_inline_text(
        server,
        agent,
        &second,
        ("report.md", "Second report", "requested", "Report body"),
    )
    .await;
    (first, second, supporting, requested, second_file)
}

async fn upload_inline_text(
    server: &Server,
    agent: &Value,
    task: &Value,
    (name, description, role, content): (&str, &str, &str, &str),
) -> Value {
    call(
        server,
        agent,
        "upload_file",
        json!({
            "task_id": task["task_id"],
            "name": name,
            "description": description,
            "role": role,
            "content": content,
            "encoding": "utf-8",
            "size": content.len(),
        }),
    )
    .await
}

async fn assert_list_files_library(
    server: &Server,
    viewer: &Value,
    first: &Value,
    second: &Value,
    second_file: &Value,
) {
    let lib_page_1 = call(
        server,
        viewer,
        "list_files",
        json!({"space_id": server.space_id(), "limit": 1}),
    )
    .await;
    assert_eq!(lib_page_1["items"].as_array().unwrap().len(), 1);
    assert_eq!(lib_page_1["items"][0]["task"]["task_id"], second["task_id"]);
    assert_eq!(lib_page_1["items"][0]["files"][0]["id"], second_file["id"]);
    assert_eq!(lib_page_1["items"][0]["files"][0]["version"], 1);
    let lib_page_2 = call(
        server,
        viewer,
        "list_files",
        json!({
            "space_id": server.space_id(),
            "limit": 1,
            "cursor": lib_page_1["next_cursor"],
        }),
    )
    .await;
    assert_eq!(lib_page_2["items"].as_array().unwrap().len(), 1);
    assert_eq!(lib_page_2["items"][0]["task"]["task_id"], first["task_id"]);
    assert_eq!(lib_page_2["items"][0]["files"].as_array().unwrap().len(), 2);
    assert_eq!(lib_page_2["next_cursor"], Value::Null);
}

async fn assert_list_files_task(
    server: &Server,
    viewer: &Value,
    first: &Value,
    requested: &Value,
    supporting: &Value,
) {
    let task_page_1 = call(
        server,
        viewer,
        "list_files",
        json!({
            "space_id": server.space_id(),
            "task_id": first["task_id"],
            "limit": 1,
        }),
    )
    .await;
    assert_eq!(task_page_1["items"].as_array().unwrap().len(), 1);
    assert_eq!(task_page_1["items"][0]["id"], requested["id"]);
    assert_eq!(task_page_1["items"][0]["role"], "requested");
    assert_eq!(task_page_1["items"][0]["version"], 1);
    assert_eq!(task_page_1["items"][0]["size"], 9);
    assert_eq!(task_page_1["items"][0]["scanned"], true);
    let task_page_2 = call(
        server,
        viewer,
        "list_files",
        json!({
            "space_id": server.space_id(),
            "task_id": first["task_id"],
            "limit": 1,
            "cursor": task_page_1["next_cursor"],
        }),
    )
    .await;
    assert_eq!(task_page_2["items"].as_array().unwrap().len(), 1);
    assert_eq!(task_page_2["items"][0]["id"], supporting["id"]);
    assert_eq!(task_page_2["items"][0]["role"], "supporting");
    assert_eq!(task_page_2["next_cursor"], Value::Null);
}

async fn create_other_space_task(server: &Server, person: &Value) -> (Value, Value, Value) {
    let other_space = create_space(server, person, "Other").await;
    let other_agent = authorize_for(server, person, "Other agent").await;
    let other_task = call(
        server,
        &other_agent,
        "start_task",
        json!({"space_id": other_space["id"], "title": "Other task"}),
    )
    .await;
    (other_space, other_agent, other_task)
}

async fn assert_list_files_refusals(server: &Server, person: &Value, viewer: &Value) {
    let (other_space, _, other_task) = create_other_space_task(server, person).await;
    let other_space_id = other_space["id"].as_str().unwrap();
    for args in [
        json!({"space_id": other_space_id}),
        json!({"space_id": server.space_id(), "task_id": other_task["task_id"]}),
        json!({"space_id": SPACE}),
        json!({"space_id": server.space_id(), "task_id": task_key(1)}),
        json!({"space_id": server.space_id(), "task_id": "unknown"}),
    ] {
        assert_eq!(
            call_error(server, viewer, "list_files", args).await["code"],
            "not_found.generic"
        );
    }
    let bad_cursor = call_error(
        server,
        viewer,
        "list_files",
        json!({"space_id": server.space_id(), "cursor": "bad-cursor"}),
    )
    .await;
    assert_eq!(bad_cursor["code"], "validation.failed");
    assert_eq!(bad_cursor["errors"][0]["field"], "cursor");
    assert_eq!(
        call_error(
            server,
            viewer,
            "list_files",
            json!({"space_id": server.space_id(), "limit": 0}),
        )
        .await["code"],
        "validation.failed"
    );
}

async fn upload_get_file_fixtures(
    server: &Server,
    agent: &Value,
) -> (&'static str, Value, Value, Value, Value) {
    let task = tasks::create(server, agent, SPACE, "Read files").await;
    let raw_md = "Lead <!--secret-->\u{200B}mid\u{202E}end";
    let text_file = upload_inline_text(
        server,
        agent,
        &task,
        ("notes.md", "Markdown with hidden runs", "requested", raw_md),
    )
    .await;
    let png_bytes = vec![137_u8, 80, 78, 71, 13, 10, 26, 10];
    let image_file = call(
        server,
        agent,
        "upload_file",
        json!({
            "task_id": task["task_id"],
            "name": "chart.png",
            "description": "Quarterly revenue chart",
            "text": "Q1 1.2M, Q2 1.5M",
            "content": BASE64_STANDARD.encode(&png_bytes),
            "encoding": "base64",
            "size": png_bytes.len(),
        }),
    )
    .await;
    let bin_bytes = vec![0_u8, 1, 2, 3];
    let bin_file = call(
        server,
        agent,
        "upload_file",
        json!({
            "task_id": task["task_id"],
            "name": "data.bin",
            "description": "Raw binary data",
            "content": BASE64_STANDARD.encode(&bin_bytes),
            "encoding": "base64",
            "size": bin_bytes.len(),
        }),
    )
    .await;
    let incomplete = register(server, agent, &task, 4).await;
    (raw_md, text_file, image_file, bin_file, incomplete)
}

async fn assert_get_file_versions(
    server: &Server,
    viewer: &Value,
    text_file: &Value,
    raw_md: &str,
) {
    for version in [NEWEST_VERSION, "2025-03-26", "2025-06-18", "2025-11-25"] {
        if version != NEWEST_VERSION {
            initialize(server, viewer, version).await;
        }
        let read_md = call_version(
            server,
            viewer,
            "get_file",
            json!({"file_id": text_file["id"], "v": 1}),
            version,
        )
        .await;
        assert_eq!(read_md["text"], "Lead midend");
        assert_eq!(read_md["hidden_runs"], 3);
        assert!(read_md.get("text_cut").is_none());
        assert_eq!(read_md["version"], 1);
        assert_eq!(read_md["state"], "superseded");
        assert_eq!(read_md["hash"], text_file["hash"]);
        assert_eq!(read_md["agent_id"], text_file["agent_id"]);
        assert_eq!(read_md["kind"], "markdown");
        assert_eq!(read_md["scanned"], true);
        let download_response = server
            .client
            .get(read_md["download"].as_str().unwrap())
            .bearer_auth(viewer["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(download_response.status(), StatusCode::OK);
        assert_eq!(download_response.bytes().await.unwrap(), raw_md);
    }
    let latest = call(
        server,
        viewer,
        "get_file",
        json!({"file_id": text_file["id"]}),
    )
    .await;
    assert_eq!(latest["text"], "Revised Markdown");
    assert_eq!(latest["version"], 2);
    assert_eq!(latest["state"], "draft");
    assert!(
        latest["download"]
            .as_str()
            .unwrap()
            .ends_with("/content?v=2")
    );
    assert_eq!(latest["versions"][0]["number"], 2);
    assert_eq!(latest["versions"][1]["number"], 1);
    assert_eq!(latest["versions"][1]["hash"], text_file["hash"]);
    let created_at = ApiTime::from_millis(latest["completed_at"].as_i64().unwrap());
    assert_eq!(latest["versions"][0]["created_at"], json!(created_at));
    assert_version_downloads(server, viewer, text_file, raw_md).await;
}

async fn assert_version_downloads(server: &Server, viewer: &Value, file: &Value, earlier: &str) {
    for (number, expected) in [(1, earlier), (2, "Revised Markdown")] {
        let value = call(
            server,
            viewer,
            "get_file_url",
            json!({"file_id":file["id"], "v":number}),
        )
        .await;
        let url = value["download"].as_str().unwrap();
        assert!(url.ends_with(&format!("/content?v={number}")));
        let response = server
            .client
            .get(url)
            .bearer_auth(viewer["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.bytes().await.unwrap(), expected);
    }
    for (number, code) in [
        (99, "not_found.generic"),
        (9223372036854775808_u64, "validation.failed"),
    ] {
        let error = call_error(
            server,
            viewer,
            "get_file_url",
            json!({"file_id":file["id"], "v":number}),
        )
        .await;
        assert_eq!(error["code"], code);
    }
}

async fn assert_get_file_nontext(
    server: &Server,
    viewer: &Value,
    image_file: &Value,
    bin_file: &Value,
) {
    let read_img = call(
        server,
        viewer,
        "get_file",
        json!({"file_id": image_file["id"]}),
    )
    .await;
    assert_eq!(read_img["text"], "Q1 1.2M, Q2 1.5M");
    assert_eq!(read_img["summary"], "Quarterly revenue chart");
    assert_eq!(read_img["kind"], "image");
    assert_eq!(read_img["size"], 8);
    assert_eq!(read_img["scanned"], false);
    assert!(read_img.get("hidden_runs").is_none());
    assert!(read_img.get("text_cut").is_none());
    assert!(
        read_img["download"]
            .as_str()
            .unwrap()
            .ends_with("/content?v=1")
    );
    let read_bin = call(
        server,
        viewer,
        "get_file",
        json!({"file_id": bin_file["id"]}),
    )
    .await;
    assert_eq!(read_bin["text"], Value::Null);
    assert_eq!(read_bin["summary"], "Raw binary data");
    assert_eq!(read_bin["kind"], "other");
    assert_eq!(read_bin["scanned"], false);
    assert!(read_bin.get("hidden_runs").is_none());
    assert!(read_bin.get("text_cut").is_none());
}

async fn assert_get_file_refusals(
    server: &Server,
    person: &Value,
    viewer: &Value,
    (text_file, incomplete): (&Value, &Value),
) {
    let (_, other_agent, other_task) = create_other_space_task(server, person).await;
    let other_file = upload_inline_text(
        server,
        &other_agent,
        &other_task,
        ("secret.txt", "Private", "requested", "private"),
    )
    .await;
    for args in [
        json!({"file_id": text_file["id"], "v": 3}),
        json!({"file_id": other_file["id"]}),
        json!({"file_id": incomplete["id"]}),
        json!({"file_id": file_key(1)}),
        json!({"file_id": "unknown"}),
    ] {
        assert_eq!(
            call_error(server, viewer, "get_file", args).await["code"],
            "not_found.generic"
        );
    }
    for args in [
        json!({"file_id": text_file["id"], "v": 0}),
        json!({"file_id": text_file["id"], "v": -1}),
        json!({"file_id": text_file["id"], "v": "1"}),
        json!({"file_id": text_file["id"], "v": null}),
        json!({}),
        json!({"file_id": text_file["id"], "extra": true}),
    ] {
        let error = call_error(server, viewer, "get_file", args).await;
        assert_eq!(error["code"], "validation.failed");
        assert!(!error["errors"].as_array().unwrap().is_empty());
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one MCP link_file scenario verifies working and waiting tasks, reads, sanitization, and refusals"
)]
async fn call_link_file_records_updates_reads_sanitizes_and_refuses() {
    let (server, person, agent) = tasks::setup().await;
    let working = tasks::create(&server, &agent, SPACE, "Link work").await;
    let stored = upload_inline_text(
        &server,
        &agent,
        &working,
        ("notes.txt", "Stored note", "requested", "hello"),
    )
    .await;
    let recorded = call(
        &server,
        &agent,
        "link_file",
        json!({
            "task_id": working["task_id"],
            "address": "https://example.com/pr/42",
            "source": "GitHub",
            "source_kind": "pull_request",
            "title": "<!--hidden-->PR password=secret12",
            "summary": format!("Token Bearer {}", "abcdefghijklmnop"),
            "role": "produced",
            "version": "v1 \u{200B}sk-1234567890abcdefghijkl",
            "status": "open <!--comment-->",
            "status_at": "2026-12-16T12:00:00Z",
            "audience": {"kind": "people", "people": ["Sam", "Ana"]}
        }),
    )
    .await;
    let key = recorded["key"].as_str().unwrap();
    assert_eq!(recorded["outcome"], "done");
    assert_eq!(recorded["omitted"], json!([]));
    assert!(recorded.get("version_prompt").is_none());
    assert_eq!(
        recorded["removed"],
        json!([
            format!("1 secret removed from {key}'s title; rotate it."),
            format!("Hidden text removed from {key}'s title: 1 HTML comment."),
            format!("1 secret removed from {key}'s summary; rotate it."),
            format!("1 secret removed from {key}'s version; rotate it."),
            format!("Hidden text removed from {key}'s version: 1 zero-width character."),
            format!("Hidden text removed from {key}'s status: 1 HTML comment."),
        ])
    );
    assert_eq!(
        recorded["link"]["audience"],
        json!({"kind": "people", "people": ["Sam", "Ana"]})
    );
    assert!(!recorded.to_string().contains("secret12"));
    assert!(!recorded.to_string().contains("abcdefghijklmnop"));
    let updated = call(
        &server,
        &agent,
        "link_file",
        json!({
            "task_id": working["task_id"],
            "address": "https://example.com/pr/42"
        }),
    )
    .await;
    assert_eq!(updated["id"], recorded["id"]);
    assert_eq!(updated["key"], recorded["key"]);
    assert_eq!(updated["created_at"], recorded["created_at"]);
    assert!(updated["version_prompt"].is_string());
    assert_eq!(
        updated["omitted"],
        json!([
            "source",
            "source_kind",
            "title",
            "summary",
            "role",
            "version",
            "status",
            "status_at",
            "audience"
        ])
    );
    let people = call(&server, &agent, "list_people", json!({})).await;
    let alice_id = people["items"][0]["id"].as_str().unwrap();
    let waiting = tasks::create(&server, &agent, SPACE, "Waiting link").await;
    call(
        &server,
        &agent,
        "ask_question",
        json!({
            "space_id": server.space_id(),
            "task_id": waiting["task_id"],
            "to": alice_id,
            "question": "Ready?",
            "wait": true
        }),
    )
    .await;
    let waiting_link = call(
        &server,
        &agent,
        "link_file",
        json!({
            "task_id": waiting["task_id"],
            "address": "https://example.com/waiting",
            "version": "live"
        }),
    )
    .await;
    assert_eq!(waiting_link["link"]["version"], "live");
    let lib_page = call(
        &server,
        &agent,
        "list_files",
        json!({"space_id": server.space_id()}),
    )
    .await;
    assert_eq!(lib_page["items"].as_array().unwrap().len(), 2);
    let task_page = call(
        &server,
        &agent,
        "list_files",
        json!({"space_id": server.space_id(), "task_id": working["task_id"]}),
    )
    .await;
    let task_items = task_page["items"].as_array().unwrap();
    assert_eq!(task_items.len(), 2);
    assert_eq!(task_items[0]["id"], stored["id"]);
    assert_eq!(task_items[1]["id"], updated["id"]);
    assert_eq!(task_items[1]["kind"], "link");
    assert!(task_items[1].get("version").is_none());
    let fetched = call(
        &server,
        &agent,
        "get_file",
        json!({"file_id": updated["id"]}),
    )
    .await;
    assert_eq!(fetched["kind"], "link");
    assert!(fetched.get("download").is_none());
    assert!(fetched.get("size").is_none());
    assert!(fetched.get("scanned").is_none());
    assert_eq!(
        read_task(&server, &agent, &working).await["files"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        call_error(
            &server,
            &agent,
            "get_file_url",
            json!({"file_id": updated["id"]})
        )
        .await["code"],
        "not_found.generic"
    );
    assert_eq!(
        call_error(
            &server,
            &agent,
            "get_file",
            json!({"file_id": updated["id"], "v": 1})
        )
        .await["code"],
        "not_found.generic"
    );
    for bad in ["javascript:alert(1)", "https://user:secret12@example.com/p"] {
        let error = call_error(
            &server,
            &agent,
            "link_file",
            json!({"task_id": working["task_id"], "address": bad}),
        )
        .await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], "address");
    }
    let peer = authorize_for(&server, &person, "Peer agent").await;
    assert_eq!(
        call_error(
            &server,
            &peer,
            "link_file",
            json!({"task_id": working["task_id"], "address": "https://example.com/peer"})
        )
        .await["code"],
        "task.not_holder"
    );
    let planned = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id": server.space_id(), "parent": working["task_id"], "title": "Planned"}),
    )
    .await;
    let done_task = tasks::create(&server, &agent, SPACE, "Done task").await;
    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id": done_task["task_id"], "state": "done", "result": {"headline": "Done"}}),
    )
    .await;
    let failed_task = tasks::create(&server, &agent, SPACE, "Failed task").await;
    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id": failed_task["task_id"], "state": "failed", "reason": "Stopped"}),
    )
    .await;
    let canceled_task = tasks::create(&server, &agent, SPACE, "Canceled task").await;
    call(
        &server,
        &agent,
        "cancel_task",
        json!({
            "task_id": canceled_task["task_id"],
            "reason": {"code": "not_needed", "words": "Dropped"}
        }),
    )
    .await;
    for invalid in [&planned, &done_task, &failed_task, &canceled_task] {
        assert_eq!(
            call_error(
                &server,
                &agent,
                "link_file",
                json!({"task_id": invalid["task_id"], "address": "https://example.com/invalid"})
            )
            .await["code"],
            "task.state_invalid"
        );
    }
    let (_, _, other_task) = create_other_space_task(&server, &person).await;
    for target in [other_task["task_id"].as_str().unwrap(), "unknown"] {
        assert_eq!(
            call_error(
                &server,
                &agent,
                "link_file",
                json!({"task_id": target, "address": "https://example.com/missing"})
            )
            .await["code"],
            "not_found.generic"
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn upload_file_completion_by_another_session_returns_task_id() {
    let (server, _, agent) = tasks::setup().await;
    let task = call(
        &server,
        &agent,
        "start_task",
        json!({"space_id": server.space_id(), "title": "Cross-session upload", "session_id": "session-a"}),
    )
    .await;
    let store = call(
        &server,
        &agent,
        "upload_file",
        json!({"task_id": task["task_id"], "name": "out.txt", "description": "Output", "size": 8, "session_id": "session-a"}),
    )
    .await;
    upload_ok(&server, &agent, &store, "The file").await;
    let file = call(
        &server,
        &agent,
        "upload_file",
        json!({"store_id": store["id"], "sent": 8, "session_id": "session-b"}),
    )
    .await;
    assert_eq!(file["task_id"], task["task_id"]);
    assert_eq!(file["task_title"], "Cross-session upload");
    let read = call(
        &server,
        &agent,
        "get_task",
        json!({"task_id": file["task_id"]}),
    )
    .await;
    assert_eq!(read["state"], "working");
    server.stop().await;
}
