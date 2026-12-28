use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::time::timeout;

use crate::helpers::{
    AGENT_FILE_BYTES, SECOND_USERNAME, Server, assert_json_error, assert_success, assert_usage,
    body, create, create_task, file_key, list_items, output_args, space_path,
    task_with_agent_files, upload_task_agent_file,
};
use crate::network::{FILE_DELETE_WITHOUT_PREVIEW, Proxy};

#[tokio::test]
async fn agent_file_download_saves_authenticated_uploaded_bytes() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = task_with_agent_files(server, &space, &agent, "Download file", "Report ready").await;
    let file = &task["files"][0];
    assert_file_scan_output(server, &space, &agent, &task).await;
    assert_link_record_output(server, &space, &agent, &task).await;
    assert_storage_totals(server).await;
    let key = file["key"].as_str().unwrap();
    let anonymous = server
        .client
        .get(format!(
            "{}/api{}/files/{key}/content",
            server.url,
            space_path(&space)
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let directory = server.directory.path().join("downloads");
    fs::create_dir(&directory).unwrap();
    assert_download_targets(server, &space, file, &directory).await;
    assert_download_destinations(&proxy, &space, file, &directory).await;
    assert_download_names(&proxy, &space, file, &directory).await;
    assert_download_failures(&proxy, &space, key, &directory).await;
    assert_download_redirect(&proxy, &space, key, &directory).await;
    assert_download_refusals(server, &space, key, &directory).await;
    assert_version_downloads(server, &space, &agent, &task, &directory).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates version-specific file downloads."
)]
async fn assert_version_downloads(
    server: &Server,
    space: &str,
    agent: &Value,
    task: &Value,
    directory: &Path,
) {
    let key = task["files"][0]["key"].as_str().unwrap();
    let id = task["task_id"].as_str().unwrap();
    let revised = "Updated report contents";
    let saved = server.json(Method::POST, &format!("{}/tasks/{id}/upload", space_path(space)),
        json!({"name":"report.txt", "description":"Updated report", "content":revised, "encoding":"utf-8", "size":revised.len()}), agent["access_token"].as_str()).await;
    assert_eq!(saved["key"], key);
    assert_eq!(saved["version"], 2);
    let destination = directory.join("versions");
    fs::create_dir(&destination).unwrap();
    let args = [
        "file",
        "download",
        key,
        "--space",
        space,
        "--to",
        destination.to_str().unwrap(),
        "--replace",
        "--json",
    ];
    for (version, bytes) in [
        (Some("1"), AGENT_FILE_BYTES),
        (Some("2"), revised),
        (None, revised),
    ] {
        let mut arguments = args.to_vec();
        if let Some(version) = version {
            arguments.extend(["--version", version]);
        }
        assert_success(&server.run(&arguments).await);
        assert_eq!(
            fs::read(destination.join("report.txt")).unwrap(),
            bytes.as_bytes()
        );
    }
    assert_named_version_downloads(server, space, task, &destination).await;
    for (version, exit) in [
        ("0", 2),
        ("01", 2),
        ("+1", 2),
        ("1.0", 2),
        ("9223372036854775808", 2),
        ("9223372036854775807", 4),
    ] {
        let output = server
            .run(&[args.as_slice(), &["--version", version]].concat())
            .await;
        assert_eq!(output.status.code(), Some(exit));
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates its own downloaded file and task fixture."
)]
async fn assert_named_version_downloads(
    server: &Server,
    space: &str,
    task: &Value,
    destination: &Path,
) {
    let task_path = format!("{}/report.txt", task["key"].as_str().unwrap());
    let credentials = server.credentials();
    let web = credentials["bases"]["web"].as_str().unwrap();
    let address = format!("{web}/team/{space}/files/{task_path}");
    let address_v1 = format!("{address}?v=1");
    for (target, scope, version) in [
        (task_path.as_str(), &["--space", space][..], Some("1")),
        (address.as_str(), &[][..], Some("1")),
        (address_v1.as_str(), &[][..], None),
    ] {
        fs::write(destination.join("report.txt"), b"stale").unwrap();
        let mut args = vec![
            "file",
            "download",
            target,
            "--to",
            destination.to_str().unwrap(),
            "--replace",
        ];
        if let Some(version) = version {
            args.extend(["--version", version]);
        }
        assert_success(&server.run(&[args.as_slice(), scope].concat()).await);
        assert_eq!(
            fs::read(destination.join("report.txt")).unwrap(),
            AGENT_FILE_BYTES.as_bytes()
        );
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates download refusals from the daemon."
)]
async fn assert_download_refusals(server: &Server, space: &str, key: &str, directory: &Path) {
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let denied = server
        .run_as(
            SECOND_USERNAME,
            &[
                "file",
                "download",
                key,
                "--space",
                space,
                "--to",
                directory.to_str().unwrap(),
                "--json",
            ],
        )
        .await;
    assert_eq!(denied.status.code(), Some(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&denied.stderr).unwrap()["status"],
        404
    );
    let other = create(server, "Other space").await;
    for (space, target) in [
        (space, file_key(3)),
        (space, file_key(999)),
        (&other, key.to_owned()),
    ] {
        let output = server
            .run(&[
                "file",
                "download",
                &target,
                "--space",
                space,
                "--to",
                directory.to_str().unwrap(),
                "--json",
            ])
            .await;
        assert_eq!(output.status.code(), Some(4));
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], "not_found.generic");
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates complete downloaded bytes and file safety."
)]
async fn assert_download_targets(server: &Server, space: &str, file: &Value, directory: &Path) {
    let key = file["key"].as_str().unwrap();
    let name = file["file_name"].as_str().unwrap();
    let credentials = server.credentials();
    let web = credentials["bases"]["web"].as_str().unwrap();
    for (index, target) in [
        key,
        file["id"].as_str().unwrap(),
        &format!("team/{space}#{key}"),
        &format!("{web}/team/{space}/files/{key}"),
        &format!("{web}/team/{space}/files/T-1/{name}"),
    ]
    .into_iter()
    .enumerate()
    {
        let destination = directory.join(index.to_string());
        fs::create_dir(&destination).unwrap();
        let mut arguments = vec![
            "file",
            "download",
            target,
            "--to",
            destination.to_str().unwrap(),
            "--json",
        ];
        if index < 2 {
            arguments.extend(["--space", space]);
        }
        let output = server.run(&arguments).await;
        assert_success(&output);
        assert_eq!(body(&output)["detail"], "File downloaded.");
        assert_eq!(
            fs::read(destination.join(name)).unwrap(),
            AGENT_FILE_BYTES.as_bytes()
        );
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 1);
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates complete downloaded bytes and file safety."
)]
async fn assert_download_destinations(proxy: &Proxy, space: &str, file: &Value, directory: &Path) {
    let server = &proxy.server;
    let regular = directory.join("regular-file");
    fs::write(&regular, b"keep bytes").unwrap();
    for invalid in [directory.join("missing"), regular] {
        let before = proxy.calls.load(Ordering::SeqCst);
        assert_usage(
            &server
                .run(&[
                    "file",
                    "download",
                    file["key"].as_str().unwrap(),
                    "--space",
                    space,
                    "--to",
                    invalid.to_str().unwrap(),
                    "--json",
                ])
                .await,
        );
        assert_eq!(proxy.calls.load(Ordering::SeqCst), before);
    }
    let key = file["key"].as_str().unwrap();
    let name = file["file_name"].as_str().unwrap();
    for mode in ["human", "json"] {
        let arguments = output_args(mode, &["file", "download", key, "--space", space]);
        let output = server
            .cli(&arguments)
            .current_dir(directory)
            .output()
            .await
            .unwrap();
        assert_success(&output);
        let target = directory.join(name);
        assert_eq!(fs::read(&target).unwrap(), AGENT_FILE_BYTES.as_bytes());
        fs::write(&target, b"keep old bytes").unwrap();
        let refused = server
            .cli(&arguments)
            .current_dir(directory)
            .output()
            .await
            .unwrap();
        assert_eq!(refused.status.code(), Some(2));
        assert_eq!(fs::read(&target).unwrap(), b"keep old bytes");
        let mut replace = arguments.clone();
        replace.push("--replace");
        assert_success(
            &server
                .cli(&replace)
                .current_dir(directory)
                .output()
                .await
                .unwrap(),
        );
        assert_eq!(fs::read(&target).unwrap(), AGENT_FILE_BYTES.as_bytes());
        fs::remove_file(&target).unwrap();
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates complete downloaded bytes and file safety."
)]
async fn assert_download_names(proxy: &Proxy, space: &str, file: &Value, directory: &Path) {
    let server = &proxy.server;
    let key = file["key"].as_str().unwrap();
    let name = file["file_name"].as_str().unwrap();
    for (fault, name) in [
        (20, "é report.txt"),
        (21, "quoted\";report.txt"),
        (22, "safe.txt"),
        (26, "fallback.txt"),
    ] {
        proxy.fault.store(fault, Ordering::SeqCst);
        let output = server
            .run(&[
                "file",
                "download",
                key,
                "--space",
                space,
                "--to",
                directory.to_str().unwrap(),
                "--json",
            ])
            .await;
        assert_success(&output);
        assert_eq!(
            fs::read(directory.join(name)).unwrap(),
            AGENT_FILE_BYTES.as_bytes()
        );
    }
    let outside = server.directory.path().join("outside.txt");
    fs::write(&outside, b"do not follow link").unwrap();
    let link = directory.join(name);
    symlink(&outside, &link).unwrap();
    let refused = server
        .run(&[
            "file",
            "download",
            key,
            "--space",
            space,
            "--to",
            directory.to_str().unwrap(),
            "--replace",
            "--json",
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(fs::read(&outside).unwrap(), b"do not follow link");
    fs::remove_file(link).unwrap();
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates complete downloaded bytes and file safety."
)]
async fn assert_download_failures(proxy: &Proxy, space: &str, key: &str, directory: &Path) {
    let server = &proxy.server;
    for fault in [23, 24, 25, 27, 28, 29, 30] {
        let temporary = tempfile::tempdir_in(directory).unwrap();
        let previous = temporary.path().join("truncated.txt");
        fs::write(&previous, b"old complete bytes").unwrap();
        proxy.fault.store(fault, Ordering::SeqCst);
        let output = server
            .run(&[
                "file",
                "download",
                key,
                "--space",
                space,
                "--to",
                temporary.path().to_str().unwrap(),
                "--replace",
                "--json",
            ])
            .await;
        assert_eq!(output.status.code(), Some(8));
        if fault == 25 {
            let error: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(error["code"], "cli.connection");
            assert_eq!(
                error["detail"],
                "Could not connect to 127.0.0.1 or verify its certificate."
            );
        }
        assert_eq!(fs::read(previous).unwrap(), b"old complete bytes");
        assert_eq!(fs::read_dir(temporary.path()).unwrap().count(), 1);
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario observes an untouched redirect destination."
)]
async fn assert_download_redirect(proxy: &Proxy, space: &str, key: &str, directory: &Path) {
    let trap = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = trap.local_addr().unwrap();
    fs::write(
        proxy.server.directory.path().join("redirect"),
        format!("http://{address}/trap"),
    )
    .unwrap();
    proxy.fault.store(31, Ordering::SeqCst);
    let output = proxy
        .server
        .run(&[
            "file",
            "download",
            key,
            "--space",
            space,
            "--to",
            directory.to_str().unwrap(),
            "--json",
        ])
        .await;
    assert_eq!(output.status.code(), Some(8));
    assert!(
        timeout(Duration::from_millis(100), trap.accept())
            .await
            .is_err()
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates file scan metadata from the daemon."
)]
async fn assert_file_scan_output(server: &Server, space: &str, agent: &Value, task: &Value) {
    let binary = server.json(Method::POST, &format!("{}/tasks/{}/upload", space_path(space), task["task_id"].as_str().unwrap()),
        json!({"name":"raw.bin","description":"Binary","size":3,"content":"raw","encoding":"utf-8"}), agent["access_token"].as_str()).await;
    for (file, scanned) in [(&task["files"][0], true), (&binary, false)] {
        let key = file["key"].as_str().unwrap();
        let target = format!("team/{space}#{key}");
        let shown = server.run(&["open", &target, "--json"]).await;
        assert_success(&shown);
        assert_eq!(body(&shown)["scanned"], scanned);
        let human = server.run(&["open", &target]).await;
        assert_success(&human);
        assert_eq!(
            String::from_utf8_lossy(&human.stdout).contains("Not scanned for secrets"),
            !scanned
        );
    }
    server.json(Method::POST, &format!("{}/tasks/{}/upload", space_path(space), task["task_id"].as_str().unwrap()),
        json!({"name":"raw.bin","description":"Binary","size":5,"content":"newer","encoding":"utf-8"}), agent["access_token"].as_str()).await;
    let human = server
        .run(&[
            "file",
            "show",
            binary["key"].as_str().unwrap(),
            "--space",
            space,
        ])
        .await;
    assert_success(&human);
    assert!(
        String::from_utf8_lossy(&human.stdout)
            .lines()
            .any(|line| line.contains("v1 · ") && line.contains("Not scanned for secrets"))
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates the storage totals of its own uploads."
)]
async fn assert_storage_totals(server: &Server) {
    let space = create(server, "Stored").await;
    let agent = server.agent("Storage agent").await;
    let task = create_task(server, &space, &agent, "Store two versions").await;
    let id = task["task_id"].as_str().unwrap();
    for content in ["first", "second draft"] {
        server.json(Method::POST, &format!("{}/tasks/{id}/upload", space_path(&space)),
            json!({"name":"notes.txt","description":"Notes","size":content.len(),"content":content,"encoding":"utf-8"}), agent["access_token"].as_str()).await;
    }
    let args = ["file", "storage", "--space", &space];
    let shown = server.run(&[&args[..], &["--json"]].concat()).await;
    assert_success(&shown);
    let totals = body(&shown);
    assert!(totals["space_id"].is_string());
    assert_eq!(
        [&totals["current"], &totals["older"], &totals["total"]],
        [12, 5, 17]
    );
    let human = server.run(&args).await;
    assert_success(&human);
    assert!(String::from_utf8_lossy(&human.stdout).contains("Older versions"));
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates CLI link record display from the daemon."
)]
async fn assert_link_record_output(server: &Server, space: &str, agent: &Value, task: &Value) {
    let task_id = task["task_id"].as_str().unwrap();
    let link_path = format!("{}/tasks/{task_id}/link", space_path(space));
    let titled = server
        .json(
            Method::POST,
            &link_path,
            json!({
                "address": "https://example.com/pr/42",
                "source": "GitHub",
                "source_kind": "pull_request",
                "title": "Add link records",
                "summary": "Implementation PR",
                "role": "produced",
                "version": "abc1234",
                "status": "open",
                "status_at": "2026-12-16T12:00:00Z",
                "audience": {"kind": "people", "people": ["Sam", "Ana"]}
            }),
            agent["access_token"].as_str(),
        )
        .await;
    let untitled = server
        .json(
            Method::POST,
            &link_path,
            json!({"address": "https://example.com/untitled"}),
            agent["access_token"].as_str(),
        )
        .await;
    assert_link_show(server, space, &titled).await;
    let task_show = server
        .run(&[
            "task",
            "show",
            task["key"].as_str().unwrap(),
            "--space",
            space,
        ])
        .await;
    assert_success(&task_show);
    let task_text = String::from_utf8_lossy(&task_show.stdout);
    assert!(task_text.contains("Add link records"));
    assert!(task_text.contains(untitled["link"]["address"].as_str().unwrap()));
    assert!(task_text.contains("link"));
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates CLI link record display from the daemon."
)]
async fn assert_link_show(server: &Server, space: &str, titled: &Value) {
    let target = format!("team/{space}#{}", titled["key"].as_str().unwrap());
    let human = server.run(&["open", &target]).await;
    assert_success(&human);
    let text = String::from_utf8_lossy(&human.stdout);
    for expected in [
        "Address: https://example.com/pr/42",
        "Source: GitHub",
        "Source kind: pull_request",
        "Role: produced",
        "Version: abc1234",
        "Status: open",
        "Audience: people: Sam, Ana",
        "Recorded for: ",
    ] {
        assert!(text.contains(expected), "missing {expected} in:\n{text}");
    }
    assert!(!text.contains("Size:"));
    assert!(!text.contains("Not scanned for secrets"));
}

#[tokio::test]
async fn file_search_prints_task_match_by_key() {
    let server = Server::signed_in_with(json!({"release": {"file_search": true}})).await;
    let space = create(&server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = create_task(&server, &space, &agent, "Launch materials").await;
    let file = upload_task_agent_file(&server, &space, &task, &agent, "report.txt").await;
    let key = file["key"].as_str().unwrap();
    let found = server
        .run(&["file", "search", key, "--space", &space])
        .await;
    assert_success(&found);
    let text = String::from_utf8_lossy(&found.stdout);
    let task_key = task["key"].as_str().unwrap();
    assert!(
        text.contains(&format!("Tasks with matches: {task_key} · 1")),
        "{text}"
    );
    assert!(
        text.contains(&format!("{key} report.txt v1 · in the file key")),
        "{text}"
    );
}

#[tokio::test]
async fn file_list_prints_files_of_each_task() {
    let (server, space) = two_tasks_with_files().await;
    let files = listed_files(&server, &space).await;
    let tasks: Vec<_> = files
        .iter()
        .map(|file| file["task"]["key"].clone())
        .collect();
    assert_eq!(tasks, ["T-2", "T-2", "T-1", "T-1"]);
    let text = server.run(&["file", "list", "--space", &space]).await;
    assert_success(&text);
    assert_eq!(String::from_utf8_lossy(&text.stdout), file_table(&files));
    let json = server
        .run(&["file", "list", "--space", &space, "--json"])
        .await;
    assert_success(&json);
    assert_eq!(list_items(&json), files);
    let narrowed = server
        .run(&["file", "list", "--space", &space, "--task", "T-1", "--json"])
        .await;
    assert_success(&narrowed);
    assert_eq!(list_items(&narrowed), files[2..]);
    server.login_as(SECOND_USERNAME).await;
    let refused = server
        .run_as(
            SECOND_USERNAME,
            &["file", "list", "--space", &space, "--json"],
        )
        .await;
    assert_json_error(&refused, 4, "not_found.generic");
}

#[tokio::test]
async fn file_show_prints_file_by_key_and_reference() {
    let (server, space) = two_tasks_with_files().await;
    let record = server
        .json(
            Method::GET,
            &format!("{}/files/F-1", space_path(&space)),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    let json = server
        .run(&["file", "show", "F-1", "--space", &space, "--json"])
        .await;
    assert_success(&json);
    assert_eq!(body(&json), record);
    let reference = format!("team/{space}#F-1");
    let shown = server.run(&["file", "show", &reference]).await;
    assert_success(&shown);
    let opened = server.run(&["open", &reference]).await;
    assert_success(&opened);
    assert_eq!(shown.stdout, opened.stdout);
    let named = server
        .run(&[
            "file",
            "show",
            "T-1/report.txt",
            "--space",
            &space,
            "--json",
        ])
        .await;
    assert_success(&named);
    assert_eq!(body(&named), record);
    server.login_as(SECOND_USERNAME).await;
    let refused = server
        .run_as(SECOND_USERNAME, &["file", "show", &reference, "--json"])
        .await;
    assert_json_error(&refused, 4, "not_found.generic");
}

async fn two_tasks_with_files() -> (Server, String) {
    let server = Server::start().await;
    server.login().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("File agent").await;
    for title in ["First", "Second"] {
        task_with_agent_files(&server, &space, &agent, title, "Report ready").await;
    }
    (server, space)
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's grouped files."
)]
async fn listed_files(server: &Server, space: &str) -> Vec<Value> {
    let page = server
        .json(
            Method::GET,
            &format!("{}/files", space_path(space)),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| {
            group["files"].as_array().unwrap().iter().map(|file| {
                let mut file = file.clone();
                file["task"] = group["task"].clone();
                file
            })
        })
        .collect()
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require each file's row fields."
)]
fn file_table(files: &[Value]) -> String {
    let mut table = "Key\tName\tKind\tTask\tVersion\tState\tShort link\n".to_owned();
    for file in files {
        table.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            file["key"].as_str().unwrap(),
            file["name"].as_str().unwrap(),
            file["kind"].as_str().unwrap(),
            file["task"]["key"].as_str().unwrap(),
            file["version"],
            file["state"].as_str().unwrap(),
            file["short_link"].as_str().unwrap_or_default(),
        ));
    }
    table
}

#[tokio::test]
async fn open_file_version_names_later_version() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("File agent").await;
    let task =
        task_with_agent_files(&server, &space, &agent, "Versioned file", "Report ready").await;
    let file = &task["files"][0];
    let key = file["key"].as_str().unwrap();
    let id = task["task_id"].as_str().unwrap();
    let revised = "Updated report";
    server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/upload", space_path(&space)),
            json!({"name":"report.txt","description":"Updated report","content":revised,"encoding":"utf-8","size":revised.len()}),
            agent["access_token"].as_str(),
        )
        .await;
    let expected = server
        .json(
            Method::GET,
            &format!("{}/files/{key}?v=1", space_path(&space)),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    let mut opened_expected = expected.clone();
    opened_expected["notice"] = json!("A later version exists: version 2.");
    opened_expected["latest_version"] = json!(2);
    let web = server.credentials()["bases"]["web"]
        .as_str()
        .unwrap()
        .to_owned();
    let short = format!("{}?v=1", file["short_link"].as_str().unwrap());
    let by_key = format!("{web}/team/{space}/files/{key}?v=1");
    let by_name = format!(
        "{web}/team/{space}/files/{}/report.txt?v=1",
        task["key"].as_str().unwrap()
    );
    for link in [&by_key, &by_name, &short] {
        let opened = server.run(&["open", link, "--json"]).await;
        assert_success(&opened);
        assert_eq!(body(&opened), opened_expected);
    }
    let human = server.run(&["open", &short]).await;
    assert_success(&human);
    assert!(String::from_utf8_lossy(&human.stdout).contains("A later version exists: version 2."));
    let shown = server.run(&["file", "show", &short, "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown), expected);
}

#[tokio::test]
async fn file_delete_preview_uses_separate_lines() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = task_with_agent_files(&server, &space, &agent, "Delete file", "Report ready").await;
    let output = server
        .run(&[
            "file",
            "delete",
            task["files"][0]["key"].as_str().unwrap(),
            "--space",
            &space,
            "--version",
            "1",
            "--reason",
            "Outdated",
        ])
        .await;
    assert_eq!(output.status.code(), Some(2));
    let preview = String::from_utf8_lossy(&output.stderr);
    for label in ["Version v1", "Checks:", "Results:", "Pins:"] {
        assert!(
            preview
                .lines()
                .any(|line| line.trim_start().starts_with(label)),
            "{preview}"
        );
    }
    assert!(!preview.contains("\\n"), "{preview}");
}

#[tokio::test]
async fn file_delete_prints_preview_and_tombstone() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = task_with_agent_files(server, &space, &agent, "Delete file", "Report ready").await;
    let file = &task["files"][0];
    let key = file["key"].as_str().unwrap();
    let output = server
        .run(&[
            "file",
            "delete",
            key,
            "--space",
            &space,
            "--version",
            "1",
            "--reason",
            "Outdated",
            "--yes",
            "--json",
        ])
        .await;
    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stderr).contains("for good"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("pins"));
    assert_eq!(body(&output)["tombstone_code"], "file_gone.deleted");
    let key = task["files"][1]["key"].as_str().unwrap();
    proxy.requests.lock().await.clear();
    assert_agent_delete_waits(server, &space, &agent, key).await;
    let requests = proxy.requests.lock().await;
    let deletes: Vec<_> = requests
        .iter()
        .filter(|request| {
            request["path"]
                .as_str()
                .unwrap_or_default()
                .starts_with("DELETE ")
        })
        .collect();
    assert_eq!(deletes.len(), 1);
    assert!(!deletes[0]["key"].as_str().unwrap().is_empty());
    assert_eq!(
        serde_json::from_str::<Value>(deletes[0]["body"].as_str().unwrap()).unwrap(),
        json!({"reason":"Outdated"})
    );
}

async fn assert_agent_delete_waits(server: &Server, space: &str, agent: &Value, key: &str) {
    let id = find_agent_id(server, "File agent").await;
    let env = agent_shell(server, Some(agent), (Some(&id), Some(space)), "file-delete").await;
    let output = run_shell(
        server,
        &env,
        &[
            "file",
            "delete",
            key,
            "--version",
            "1",
            "--reason",
            "Outdated",
            "--json",
        ],
    )
    .await;
    assert_eq!(
        output.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(body(&output)["outcome"], "waiting");
}

#[tokio::test]
async fn open_file_version_not_kept() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = task_with_agent_files(&server, &space, &agent, "Linked file", "Report ready").await;
    let file = &task["files"][0];
    let web = server.credentials()["bases"]["web"]
        .as_str()
        .unwrap()
        .to_owned();
    let short = format!("{}?v=9", file["short_link"].as_str().unwrap());
    let by_key = format!(
        "{web}/team/{space}/files/{}?v=9",
        file["key"].as_str().unwrap()
    );
    let by_name = format!(
        "{web}/team/{space}/files/{}/report.txt?v=9",
        task["key"].as_str().unwrap()
    );
    let notice = "v9 isn't kept. You're reading v1, the current version.";
    for link in [&by_key, &by_name, &short] {
        let opened = server.run(&["open", link, "--json"]).await;
        assert_success(&opened);
        let opened = body(&opened);
        assert_eq!(opened["id"], file["id"]);
        assert_eq!(opened["version"], 1);
        assert_eq!(opened["latest_version"], 1);
        assert_eq!(opened["notice"], notice);
    }
    let human = server.run(&["open", &short]).await;
    assert_success(&human);
    assert!(String::from_utf8_lossy(&human.stdout).contains(notice));
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let refused = server
        .run_as(SECOND_USERNAME, &["open", &by_key, "--json"])
        .await;
    assert_json_error(&refused, 4, "not_found.generic");
}

#[tokio::test]
async fn open_link_file_refuses_version() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = create_task(&server, &space, &agent, "Linked report").await;
    let task_id = task["task_id"].as_str().unwrap();
    let linked = server
        .json(
            Method::POST,
            &format!("{}/tasks/{task_id}/link", space_path(&space)),
            json!({"address": "https://example.com/report"}),
            agent["access_token"].as_str(),
        )
        .await;
    let web = server.credentials()["bases"]["web"]
        .as_str()
        .unwrap()
        .to_owned();
    let address = format!(
        "{web}/team/{space}/files/{}",
        linked["key"].as_str().unwrap()
    );
    let opened = server.run(&["open", &address, "--json"]).await;
    assert_success(&opened);
    assert_eq!(body(&opened)["id"], linked["id"]);
    for link in [&address, linked["short_link"].as_str().unwrap()] {
        let versioned = format!("{link}?v=9");
        let refused = server.run(&["open", &versioned, "--json"]).await;
        assert_json_error(&refused, 4, "not_found.generic");
    }
}

#[tokio::test]
async fn open_deleted_file_versions_uses_newest_kept_version() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let agent = server.agent("File agent").await;
    for deleted in [1, 2] {
        let task =
            task_with_agent_files(server, &space, &agent, "Deleted links", "Report ready").await;
        let file = &task["files"][0];
        let upload = format!(
            "{}/tasks/{}/upload",
            space_path(&space),
            task["task_id"].as_str().unwrap()
        );
        server.json(Method::POST, &upload, json!({"name":"report.txt", "description":"Revised report", "content":"revised", "encoding":"utf-8"}), agent["access_token"].as_str()).await;
        delete_link_version(server, &space, file, deleted).await;
        assert_deleted_cli_links(server, (&space, file), (deleted, 3 - deleted)).await;
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "Completed upload fixtures must include the file keys and links used by this scenario."
)]
async fn assert_deleted_cli_links(
    server: &Server,
    (space, file): (&str, &Value),
    (asked, current): (i64, i64),
) {
    let address = format!(
        "{}/team/{space}/files/{}?v={asked}",
        server.credentials()["bases"]["web"].as_str().unwrap(),
        file["key"].as_str().unwrap()
    );
    let short = format!("{}?v={asked}", file["short_link"].as_str().unwrap());
    for link in [&address, &short] {
        let opened = server.run(&["open", link, "--json"]).await;
        assert_success(&opened);
        let opened = body(&opened);
        assert_eq!(opened["id"], file["id"]);
        assert_eq!(opened["version"], current);
        assert_eq!(opened["latest_version"], current);
        assert_eq!(
            opened["notice"],
            format!("v{asked} isn't kept. You're reading v{current}, the current version.")
        );
    }
    let human = server.run(&["open", &short]).await;
    assert_success(&human);
    assert!(
        String::from_utf8_lossy(&human.stdout)
            .contains(&format!("You're reading v{current}, the current version."))
    );
    assert_kept_cli_links(server, (space, file), current).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "Completed upload fixtures must include the file keys and links used by this scenario."
)]
async fn assert_kept_cli_links(server: &Server, (space, file): (&str, &Value), current: i64) {
    for link in [
        &format!(
            "{}/team/{space}/files/{}?v={current}",
            server.credentials()["bases"]["web"].as_str().unwrap(),
            file["key"].as_str().unwrap()
        ),
        &format!("{}?v={current}", file["short_link"].as_str().unwrap()),
    ] {
        let opened = server.run(&["open", link, "--json"]).await;
        assert_success(&opened);
        let opened = body(&opened);
        assert_eq!(opened["latest_version"], current);
        assert!(opened.get("notice").is_none());
        let human = server.run(&["open", link]).await;
        assert_success(&human);
        let text = String::from_utf8_lossy(&human.stdout);
        assert!(!text.contains("A later version exists"));
        assert!(!text.contains("isn't kept"));
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "Completed upload fixtures must include the file keys and links used by this scenario."
)]
async fn delete_link_version(server: &Server, space: &str, file: &Value, version: i64) {
    let output = server
        .run(&[
            "file",
            "delete",
            file["key"].as_str().unwrap(),
            "--space",
            space,
            "--version",
            &version.to_string(),
            "--reason",
            "Outdated",
            "--yes",
            "--json",
        ])
        .await;
    assert_success(&output);
}

#[tokio::test]
async fn file_delete_refuses_success_without_preview() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let agent = server.agent("Report writer").await;
    let task =
        task_with_agent_files(server, &space, &agent, "Release report", "Report ready").await;
    let file = &task["files"][0];
    proxy
        .fault
        .store(FILE_DELETE_WITHOUT_PREVIEW, Ordering::SeqCst);
    let output = server
        .run(&[
            "file",
            "delete",
            file["key"].as_str().unwrap(),
            "--space",
            &space,
            "--version",
            "1",
            "--reason",
            "Outdated",
            "--yes",
            "--json",
        ])
        .await;
    assert_json_error(&output, 8, "cli.connection");
    let shown = server
        .run(&[
            "file",
            "show",
            file["key"].as_str().unwrap(),
            "--space",
            &space,
            "--json",
        ])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["version"], 1);
}
