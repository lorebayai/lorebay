use std::fs;
use std::os::unix::fs::PermissionsExt;

use base64::{Engine, prelude::BASE64_STANDARD};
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
            "create_task",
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
        let inline = call_version(&server, &agent, "upload_file", json!({"task_id":task["task_id"],"name":"inline.txt","description":"password=secret12","text":format!("Bearer {}", "abcdefghijklmnop"),"content":"Clean inline file content","encoding":"utf-8","size":25}), version).await;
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
    assert_mcp_scan_refusals(&server, &agent).await;
    server.stop().await;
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
        file_key(3)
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
        "update_task",
        json!({"task_id":task["task_id"],"title":"Paused upload","state":"done"}),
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
            json!({"file_id":store["id"]}),
            version,
        )
        .await;
        let url = download["download"].as_str().unwrap();
        assert!(url.contains("/api/v1/namespaces/team/spaces/"));
        assert!(url.ends_with("/content"));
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
        store["id"].clone(),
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
    let fetched = tasks::read(server, person, task["key"].as_str().unwrap()).await;
    let mut expected = file.clone();
    expected.as_object_mut().unwrap().remove("task_title");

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
                "update_task",
                json!({"task_id":task["task_id"],"state":"done"}),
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
