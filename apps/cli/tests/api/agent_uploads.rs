use std::fs;

use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{header, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, ResponseTemplate};

use crate::agent_shell::{agent_shell, fake_agent_shell, find_agent_id, run_shell};
use crate::helpers::{
    CliHome, FakeServer, Server, api, assert_json_error, assert_success, body, create, list_items,
};

async fn setup_agent_task(session_id: &str) -> (Server, String, Vec<(String, String)>) {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        session_id,
    )
    .await;
    start_task(&server.cli_home, &env, &space).await;
    (server, space, env)
}

async fn start_task(home: &CliHome, env: &[(String, String)], space: &str) {
    let started = run_shell(
        home,
        env,
        &["task", "start", "--title", "Upload work", "--space", space],
    )
    .await;
    assert_success(&started);
}

#[tokio::test]
async fn file_upload_stores_large_file_in_parts_for_holder() {
    let (server, _, env) = setup_agent_task("upload-large").await;
    let payload: Vec<u8> = (0..(9 * 1024 * 1024)).map(|i| (i % 251) as u8).collect();
    let file_path = server.cli_home.directory.path().join("data.bin");
    fs::write(&file_path, &payload).unwrap();

    let uploaded = run_shell(
        &server.cli_home,
        &env,
        &[
            "file",
            "upload",
            "T-1",
            file_path.to_str().unwrap(),
            "--description",
            "Large data",
        ],
    )
    .await;
    assert_success(&uploaded);
    let stderr = String::from_utf8_lossy(&uploaded.stderr);
    assert!(stderr.contains("Uploading data.bin · 9MiB…"), "{stderr}");
    let stdout = String::from_utf8_lossy(&uploaded.stdout);
    assert!(
        stdout.contains("Saved: T-1/data.bin v1 · requested\n"),
        "{stdout}"
    );
    assert!(stdout.contains("Link: http"), "{stdout}");

    let shown = run_shell(
        &server.cli_home,
        &env,
        &["file", "show", "T-1/data.bin", "--json"],
    )
    .await;
    assert_success(&shown);
    let shown_json = body(&shown);
    let key = shown_json["key"].as_str().unwrap().to_owned();
    assert!(shown_json["short_link"].as_str().is_some(), "{shown_json}");

    let downloads = server.cli_home.directory.path().join("downloads");
    fs::create_dir(&downloads).unwrap();
    let downloaded = run_shell(
        &server.cli_home,
        &env,
        &[
            "file",
            "download",
            &key,
            "--to",
            downloads.to_str().unwrap(),
        ],
    )
    .await;
    assert_success(&downloaded);
    assert_eq!(fs::read(downloads.join("data.bin")).unwrap(), payload);
}

#[tokio::test]
async fn file_upload_resumes_from_received_with_same_key_after_cut_off() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let env = fake_agent_shell(
        &fake,
        Some("tok"),
        (Some(&agent_id), Some("ops")),
        "upload-resume",
    )
    .await;

    let file_size = 6_u64 * 1024 * 1024;
    let payload: Vec<u8> = (0..(file_size as usize)).map(|i| (i % 239) as u8).collect();
    let file_path = fake.home.directory.path().join("photo.png");
    fs::write(&file_path, &payload).unwrap();

    let ids = (
        Uuid::now_v7().to_string(),
        Uuid::now_v7().to_string(),
        Uuid::now_v7().to_string(),
    );
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let start_route = format!("{ns_path}/spaces/ops/tasks/T-1/upload");
    let upload_route = format!("{ns_path}/spaces/{}/files/{}/upload", ids.0, ids.1);
    let upload_url = format!("{}{upload_route}?store={}&key=addr-secret", fake.url, ids.2);

    mount_resume_start_mocks(&fake, &start_route, &upload_url, &ids, file_size).await;
    mount_resume_upload_mocks(&fake, &upload_route, &ids, file_size).await;

    let args = [
        "file",
        "upload",
        "T-1",
        file_path.to_str().unwrap(),
        "--space",
        "ops",
    ];
    let first = run_shell(&fake.home, &env, &args).await;
    assert_eq!(first.status.code(), Some(8), "{first:?}");

    let second = run_shell(&fake.home, &env, &args).await;
    assert_success(&second);
    let stdout = String::from_utf8_lossy(&second.stdout);
    assert!(
        stdout.contains("Saved: T-1/photo.png v1 · requested\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Missing: a description of photo.png\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Missing: a text rendition of photo.png, if its words matter\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("Link: {}/f/abcd1234\n", fake.url)),
        "{stdout}"
    );
    assert_resumed_requests(&fake, (&start_route, &upload_route), &payload, file_size).await;
}

async fn mount_resume_start_mocks(
    fake: &FakeServer,
    start_route: &str,
    upload_url: &str,
    (space_id, file_id, store_id): &(String, String, String),
    file_size: u64,
) {
    let store_body = |received: u64| {
        json!({
            "outcome": "done",
            "id": store_id,
            "namespace_id": fake.namespace_id,
            "space_id": space_id,
            "task_id": "01940000000000000000000000",
            "file": {"id": file_id, "key": "F-1", "short_link": format!("{}/f/abcd1234", fake.url)},
            "version": 1,
            "declared_size": file_size,
            "received": received,
            "upload": upload_url,
            "state": "open",
            "expires_at": "2026-11-18T11:00:00Z",
        })
    };
    Mock::given(method("POST"))
        .and(path(start_route))
        .respond_with(ResponseTemplate::new(201).set_body_json(store_body(0)))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    Mock::given(method("POST"))
        .and(path(start_route))
        .respond_with(ResponseTemplate::new(201).set_body_json(store_body(5 * 1024 * 1024)))
        .mount(&fake.server)
        .await;
}

async fn mount_resume_upload_mocks(
    fake: &FakeServer,
    upload_route: &str,
    (space_id, file_id, store_id): &(String, String, String),
    file_size: u64,
) {
    Mock::given(method("POST"))
        .and(path(upload_route))
        .and(query_param("store", store_id))
        .and(query_param("offset", "0"))
        .respond_with(ResponseTemplate::new(503).set_body_json(json!({
            "code": "server.timeout", "status": 503, "exit_code": 8, "detail": "Timed out."
        })))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    Mock::given(method("POST"))
        .and(path(upload_route))
        .and(query_param("store", store_id))
        .and(query_param("offset", "5242880"))
        .and(query_param_is_missing("key"))
        .and(header("authorization", "Bearer tok"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "outcome": "done",
            "namespace_id": fake.namespace_id,
            "space_id": space_id,
            "file_id": file_id,
            "store_id": store_id,
            "received": file_size,
        })))
        .mount(&fake.server)
        .await;
    Mock::given(method("POST"))
        .and(path(upload_route))
        .and(query_param("store", store_id))
        .and(query_param("sent", file_size.to_string()))
        .and(header("authorization", "Bearer tok"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "outcome": "done",
            "id": file_id,
            "namespace_id": fake.namespace_id,
            "space_id": space_id,
            "store_id": store_id,
            "key": "F-1",
            "short_link": format!("{}/f/abcd1234", fake.url),
            "name": "photo.png",
            "role": "requested",
            "text": null,
            "size": file_size,
            "scanned": true,
            "version": 1,
            "hash": "deadbeef",
            "state": "final",
            "created_at": "2026-11-18T10:00:00Z",
            "completed_at": "2026-11-18T10:00:01Z",
            "task_id": "01940000000000000000000000",
            "task_title": "Task",
            "missing": [
                "a description of photo.png",
                "a text rendition of photo.png, if its words matter"
            ]
        })))
        .mount(&fake.server)
        .await;
}

async fn assert_resumed_requests(
    fake: &FakeServer,
    (start_route, upload_route): (&str, &str),
    payload: &[u8],
    file_size: u64,
) {
    let requests = fake.server.received_requests().await.unwrap();
    let starts: Vec<_> = requests
        .iter()
        .filter(|req| req.url.path() == start_route)
        .collect();
    assert_eq!(starts.len(), 2, "{starts:?}");
    let start_key = starts[0].headers.get("idempotency-key").unwrap();
    assert_eq!(start_key, starts[1].headers.get("idempotency-key").unwrap());

    let resumed_part = requests
        .iter()
        .find(|req| {
            req.url.path() == upload_route
                && req
                    .url
                    .query()
                    .is_some_and(|q| q.contains("offset=5242880"))
        })
        .unwrap();
    assert_eq!(
        resumed_part.headers.get("authorization").unwrap(),
        "Bearer tok"
    );
    assert!(!resumed_part.url.query().unwrap().contains("key="));
    assert_eq!(resumed_part.body, payload[5 * 1024 * 1024..]);

    let report = requests
        .iter()
        .find(|req| {
            req.url.path() == upload_route
                && req
                    .url
                    .query()
                    .is_some_and(|q| q.contains(&format!("sent={file_size}")))
        })
        .unwrap();
    assert_ne!(report.headers.get("idempotency-key").unwrap(), start_key);
    assert!(report.body.is_empty());
}

#[tokio::test]
async fn file_upload_refuses_secret_with_mcp_code_and_stores_nothing() {
    let (server, _, env) = setup_agent_task("upload-secret").await;
    let env_file = server.cli_home.directory.path().join(".env");
    fs::write(&env_file, b"password=secret12\n").unwrap();

    let refused = run_shell(
        &server.cli_home,
        &env,
        &[
            "file",
            "upload",
            "T-1",
            env_file.to_str().unwrap(),
            "--description",
            "Env file",
            "--json",
        ],
    )
    .await;
    assert!(!refused.status.success(), "{refused:?}");
    let err: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(err["code"], "file.secret_found", "{err}");
    assert_eq!(
        refused.status.code(),
        err["exit_code"].as_u64().map(|n| n as i32)
    );

    let listed = run_shell(
        &server.cli_home,
        &env,
        &["file", "list", "--task", "T-1", "--json"],
    )
    .await;
    assert_success(&listed);
    assert!(list_items(&listed).is_empty(), "{listed:?}");
}

#[tokio::test]
async fn file_link_with_copy_shows_copy_as_of() {
    let (server, _, env) = setup_agent_task("link-copy").await;
    let copy_path = server.cli_home.directory.path().join("page.txt");
    fs::write(&copy_path, b"Snapshot of external doc\n").unwrap();

    let linked = run_shell(
        &server.cli_home,
        &env,
        &[
            "file",
            "link",
            "T-1",
            "https://example.com/doc",
            "--copy",
            copy_path.to_str().unwrap(),
            "--taken-at",
            "2026-11-18T10:30:00Z",
        ],
    )
    .await;
    assert_success(&linked);
    let link_stdout = String::from_utf8_lossy(&linked.stdout);
    let key = link_stdout
        .lines()
        .find_map(|line| line.strip_prefix("Key: "))
        .unwrap()
        .to_owned();
    assert!(
        link_stdout.contains("Address: https://example.com/doc\n"),
        "{link_stdout}"
    );
    assert!(link_stdout.contains("Omitted: "), "{link_stdout}");
    assert!(
        link_stdout.contains("Copy: as of Nov 18, 10:30 AM UTC"),
        "{link_stdout}"
    );

    let shown = run_shell(&server.cli_home, &env, &["file", "show", &key]).await;
    assert_success(&shown);
    let show_stdout = String::from_utf8_lossy(&shown.stdout);
    assert!(
        show_stdout.contains("Copy: as of Nov 18, 10:30 AM UTC"),
        "{show_stdout}"
    );
}

#[tokio::test]
async fn file_upload_and_link_refuse_agent_not_holding_task() {
    let (server, space, _) = setup_agent_task("holder").await;
    let beacon = server.agent("Beacon").await;
    let beacon_id = find_agent_id(&server, "Beacon").await;
    let beacon_env = agent_shell(
        &server,
        Some(&beacon),
        (Some(&beacon_id), Some(&space)),
        "other-agent",
    )
    .await;

    let path = server.cli_home.directory.path().join("note.txt");
    fs::write(&path, b"sample text").unwrap();
    let upload_args = [
        "file",
        "upload",
        "T-1",
        path.to_str().unwrap(),
        "--description",
        "Note",
        "--json",
    ];
    let link_args = ["file", "link", "T-1", "https://example.com/other", "--json"];
    for args in [&upload_args[..], &link_args[..]] {
        let refused = run_shell(&server.cli_home, &beacon_env, args).await;
        assert_json_error(&refused, 1, "task.not_holder");
    }
}
