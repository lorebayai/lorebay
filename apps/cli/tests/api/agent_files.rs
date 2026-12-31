use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, Local};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::time::timeout;

use crate::helpers::{
    AGENT_FILE_BYTES, SECOND_USERNAME, Server, WAIT, assert_json_error, assert_success,
    assert_usage, body, create, create_task, file_key, list_items, output_args, run_confirmed,
    space_path, task_with_agent_files, terminal, upload_task_agent_file,
};
use crate::network::{FILE_DELETE_WITHOUT_PREVIEW, LOSE_FILE_TRIM, Proxy, REFUSE_ENCODED_SLASH};

#[tokio::test]
async fn open_compares_file_versions() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("File agent").await;
    let task =
        task_with_agent_files(&server, &space, &agent, "Compare report", "Report ready").await;
    let file = &task["files"][0];
    let key = file["key"].as_str().unwrap();
    let path = format!(
        "{}/tasks/{}/upload",
        space_path(&space),
        task["task_id"].as_str().unwrap()
    );
    server.json(Method::POST, &path, json!({"name":"report.txt", "description":"Updated report", "content":"Updated report", "encoding":"utf-8", "size":14}), agent["access_token"].as_str()).await;
    let shown = server
        .run(&["file", "show", key, "--space", &space, "--json"])
        .await;
    assert_success(&shown);
    let record = body(&shown);
    let base = format!("{}/team/{space}/files", server.url);
    let links = [
        format!("{base}/{key}"),
        format!("{base}/{}/report.txt", task["key"].as_str().unwrap()),
        record["short_link"].as_str().unwrap().to_owned(),
    ];
    for mode in ["human", "json"] {
        let expected = server
            .run(&output_args(
                mode,
                &["file", "compare", key, "1", "2", "--space", &space],
            ))
            .await;
        assert_success(&expected);
        for link in &links {
            let opened = server
                .run(&output_args(
                    mode,
                    &["open", &format!("{link}?compare=1..2")],
                ))
                .await;
            assert_success(&opened);
            assert_eq!(opened.stdout, expected.stdout);
        }
    }
    assert_comparison_link_refusals(&server, &space, &links).await;
    assert_comparison_agent_refusal(&server, &space, (&agent, key), &links[0]).await;
}

async fn assert_comparison_agent_refusal(
    server: &Server,
    space: &str,
    (agent, key): (&Value, &str),
    link: &str,
) {
    let id = find_agent_id(server, "File agent").await;
    let env = agent_shell(
        server,
        Some(agent),
        (Some(&id), Some(space)),
        "file-compare",
    )
    .await;
    let expected = run_shell(
        server,
        &env,
        &["file", "compare", key, "1", "2", "--space", space, "--json"],
    )
    .await;
    let opened = run_shell(
        server,
        &env,
        &["open", &format!("{}?compare=1..2", link), "--json"],
    )
    .await;
    assert!(!expected.status.success());
    assert_eq!(opened.status.code(), expected.status.code());
    assert_eq!(opened.stderr, expected.stderr);
}

async fn assert_comparison_link_refusals(server: &Server, space: &str, links: &[String]) {
    for link in links {
        for query in ["compare=1", "compare=1..2&compare=2..3", "compare=1..2&v=1"] {
            let output = server
                .run(&["open", &format!("{link}?{query}"), "--json"])
                .await;
            let error = assert_json_error(&output, 2, "cli.usage");
            assert!(
                error["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains("compare"))
            );
        }
    }
    let output = server
        .run(&["file", "show", &format!("{}?compare=1", links[2]), "--json"])
        .await;
    assert_json_error(&output, 7, "server.feature_unsupported");
    let base = format!("{}/team/{space}", server.url);
    for suffix in ["", "/tasks/T-1"] {
        let output = server
            .run(&["open", &format!("{base}{suffix}?compare=1..2"), "--json"])
            .await;
        assert_json_error(&output, 4, "not_found.generic");
    }
    let output = server
        .run(&[
            "open",
            &format!("{base}/knowledge/K-1?compare=1..2"),
            "--json",
        ])
        .await;
    assert_json_error(&output, 7, "server.feature_unsupported");
}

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
    assert_named_file_forms(&proxy, &space, file, &directory).await;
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
    reason = "The scenario validates file references and downloaded fixture bytes."
)]
async fn assert_named_file_forms(proxy: &Proxy, space: &str, file: &Value, directory: &Path) {
    let server = &proxy.server;
    let key = file["key"].as_str().unwrap();
    let shown = server
        .run(&["file", "show", key, "--space", space, "--json"])
        .await;
    assert_success(&shown);
    let record = body(&shown);
    let link = record["short_link"].as_str().unwrap();
    proxy.fault.store(REFUSE_ENCODED_SLASH, Ordering::SeqCst);
    let shown = server.run(&["file", "show", link, "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["id"], file["id"]);
    let destination = directory.join("short-link");
    fs::create_dir(&destination).unwrap();
    let downloaded = server
        .run(&[
            "file",
            "download",
            link,
            "--to",
            destination.to_str().unwrap(),
        ])
        .await;
    assert_success(&downloaded);
    let name = file["file_name"].as_str().unwrap();
    assert_eq!(
        fs::read(destination.join(name)).unwrap(),
        AGENT_FILE_BYTES.as_bytes()
    );
    let path = format!("T-1/{name}");
    let shown = server
        .run(&["file", "show", &path, "--space", space, "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["id"], file["id"]);
    proxy.fault.store(0, Ordering::SeqCst);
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
    let task_short = files[2]["task"]["short_link"].as_str().unwrap();
    let by_link = server
        .run(&["file", "list", "--task", task_short, "--json"])
        .await;
    assert_success(&by_link);
    assert_eq!(list_items(&by_link), files[2..]);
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
    assert_eq!(body(&output)["id"], file["id"]);
    assert_eq!(body(&output)["tombstone_code"], "file_gone.deleted");
    let second = &task["files"][1];
    let key = second["key"].as_str().unwrap();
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
    drop(requests);
    assert_human_last_version_delete_prints_id(server, &space, second).await;
}

async fn assert_human_last_version_delete_prints_id(server: &Server, space: &str, file: &Value) {
    let key = file["key"].as_str().unwrap_or_default();
    let id = file["id"].as_str().unwrap_or_default();
    assert!(!key.is_empty() && !id.is_empty());
    let human = server
        .run(&[
            "file",
            "delete",
            key,
            "--space",
            space,
            "--version",
            "1",
            "--reason",
            "Outdated",
            "--yes",
        ])
        .await;
    assert_success(&human);
    let human_out = String::from_utf8_lossy(&human.stdout);
    assert!(human_out.contains(&format!("ID: {id}")), "{human_out}");
    let shown = server.run(&["file", "show", key, "--space", space]).await;
    assert_success(&shown);
    let shown_out = String::from_utf8_lossy(&shown.stdout);
    assert!(!shown_out.contains("ID:"), "{shown_out}");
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

#[tokio::test]
async fn file_delete_superseded_prints_progress() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = task_with_agent_files(server, &space, &agent, "Trim files", "Report ready").await;
    let id = task["task_id"].as_str().unwrap();
    server.json(Method::POST, &format!("{}/tasks/{id}/upload", space_path(&space)),
        json!({"name":"report.txt", "description":"New report", "content":"New report", "encoding":"utf-8"}), agent["access_token"].as_str()).await;
    let args = [
        "file",
        "delete",
        "--superseded",
        "--space",
        &space,
        "--reason",
        "Old drafts",
        "--yes",
    ];
    let output = server.run(&args).await;
    assert_success(&output);
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Trimming deletes 1 older version in Team"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Deleted 1 older version in Team"));
    let output = server.run(&args).await;
    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("Nothing to trim in Team"));
}

#[tokio::test]
async fn file_delete_superseded_recovers_confirmed_plan_after_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = task_with_agent_files(server, &space, &agent, "Trim retry", "Report ready").await;
    let id = task["task_id"].as_str().unwrap();
    let upload = format!("{}/tasks/{id}/upload", space_path(&space));
    let v2 = json!({"name":"report.txt", "description":"New report", "content":"New report", "encoding":"utf-8"});
    server
        .json(Method::POST, &upload, v2, agent["access_token"].as_str())
        .await;
    let args = [
        "file",
        "delete",
        "--superseded",
        "--space",
        &space,
        "--reason",
        "Old drafts",
        "--yes",
    ];
    proxy.fault.store(LOSE_FILE_TRIM, Ordering::SeqCst);
    assert_eq!(server.run(&args).await.status.code(), Some(8));

    let v3 = json!({"name":"report.txt", "description":"Third report", "content":"Third report", "encoding":"utf-8"});
    server
        .json(Method::POST, &upload, v3, agent["access_token"].as_str())
        .await;
    let retried = server.run(&args).await;
    assert_success(&retried);
    assert!(String::from_utf8_lossy(&retried.stdout).contains("Deleted 1 older version in Team"));
    let second_version = server
        .run(&["file", "show", "F-1", "--space", &space, "--json"])
        .await;
    assert_success(&second_version);
    assert!(
        body(&second_version)["versions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["number"] == 2 && row["tombstone"].is_null())
    );
}

#[tokio::test]
async fn file_delete_returns_not_found_when_previewed_space_is_replaced() {
    let server = Server::signed_in().await;
    let space = create(&server, "General").await;
    assert_eq!(space, "general");
    let agent = server.agent("File agent").await;
    task_with_agent_files(&server, &space, &agent, "Original", "Report ready").await;

    let (mut child, mut input) = terminal(
        &server,
        &[
            "--json",
            "file",
            "delete",
            "F-1",
            "--space",
            "general",
            "--version",
            "1",
            "--reason",
            "Outdated",
        ],
    );
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let (mut preview, mut prompt) = (String::new(), String::new());
    timeout(WAIT, async {
        stderr.read_line(&mut preview).await.unwrap();
        stderr.read_line(&mut prompt).await.unwrap();
    })
    .await
    .expect("file delete did not show its confirmation prompt");
    assert!(preview.contains("for good"), "{preview}");
    assert_eq!(prompt, "Delete F-1 v1? [y/N]\n");

    assert_success(&run_confirmed(&server, &["space", "archive", "general"]).await);
    let delete = ["space", "delete", "general", "--name", "General", "--yes"];
    assert_success(&server.run(&delete).await);
    let replacement = create(&server, "General").await;
    assert_eq!(replacement, "general");
    let second_agent = server.agent("Replacement agent").await;
    let task = ("Replacement", "Keep me");
    task_with_agent_files(&server, &replacement, &second_agent, task.0, task.1).await;

    input.write_all(b"y\n").unwrap();
    let mut output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    stderr.read_to_end(&mut output.stderr).await.unwrap();
    assert_json_error(&output, 4, "not_found.generic");

    let shown = server
        .run(&["file", "show", "F-1", "--space", "general", "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["version"], 1);
    assert!(body(&shown)["tombstone"].is_null());
}

#[expect(
    clippy::unwrap_used,
    reason = "The test helper reads the created task ID from the daemon."
)]
async fn setup_link_report_scenario() -> (Server, String, Value, Value, Value) {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = create_task(&server, &space, &agent, "Launch materials").await;
    let link_path = format!(
        "{}/tasks/{}/link",
        space_path(&space),
        task["task_id"].as_str().unwrap()
    );
    let link = server
        .json(
            Method::POST,
            &link_path,
            json!({"address": "https://example.com/pr/99", "title": "Release checklist"}),
            agent["access_token"].as_str(),
        )
        .await;
    (server, space, agent, task, link)
}

#[tokio::test]
async fn file_report_shows_reporters_and_withdraw_leaves_other() {
    let (server, space, _agent, task, link) = setup_link_report_scenario().await;
    let key = link["key"].as_str().unwrap();
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--role",
                "viewer",
                "--space",
                &space,
            ])
            .await,
    );
    let first = server
        .run(&["file", "report", key, "--space", &space, "--json"])
        .await;
    assert_success(&first);
    let second = server
        .run_as(
            SECOND_USERNAME,
            &["file", "report", key, "--space", &space, "--json"],
        )
        .await;
    assert_success(&second);
    let reports = body(&second)["link"]["reports"].as_array().unwrap().clone();
    assert_eq!(reports.len(), 2);
    let owner = reports[0]["name"].as_str().unwrap();
    let viewer = reports[1]["name"].as_str().unwrap();
    let days = local_report_days(&reports);
    let expected = format!(
        "{owner} and {viewer} can't open this · reported {}",
        days.join(", ")
    );
    let task_key = task["key"].as_str().unwrap();
    assert_report_views(&server, &space, (key, task_key), &expected).await;
    let withdrawn = server
        .run_as(
            SECOND_USERNAME,
            &["file", "withdraw-report", key, "--space", &space],
        )
        .await;
    assert_success(&withdrawn);
    let text = String::from_utf8_lossy(&withdrawn.stdout);
    let line = text.lines().find(|l| l.starts_with("Reports: ")).unwrap();
    assert_eq!(
        line,
        format!("Reports: {owner} can't open this · {}", days[0])
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The test helper formats reported_at timestamps from the daemon."
)]
fn local_report_days(reports: &[Value]) -> Vec<String> {
    let mut days = Vec::new();
    for report in reports {
        let day = DateTime::parse_from_rfc3339(report["reported_at"].as_str().unwrap())
            .unwrap()
            .with_timezone(&Local)
            .format("%b %-d")
            .to_string();
        if !days.contains(&day) {
            days.push(day);
        }
    }
    days
}

async fn assert_report_views(
    server: &Server,
    space: &str,
    (file_key, task_key): (&str, &str),
    expected: &str,
) {
    let show = server
        .run(&["file", "show", file_key, "--space", space])
        .await;
    assert_success(&show);
    let show_text = String::from_utf8_lossy(&show.stdout);
    let line = format!("Reports: {expected}");
    assert!(
        show_text.lines().any(|row| row == line),
        "missing {line} in:\n{show_text}"
    );
    let cell = format!("({expected})");
    for args in [
        vec!["file", "list", "--space", space],
        vec!["task", "show", task_key, "--space", space],
    ] {
        let out = server.run(&args).await;
        assert_success(&out);
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains(&cell), "missing {cell} in:\n{text}");
    }
}

#[tokio::test]
async fn file_report_refuses_agent_and_outsider() {
    let (server, space, agent, _task, link) = setup_link_report_scenario().await;
    let key = link["key"].as_str().unwrap();
    let id = find_agent_id(&server, "File agent").await;
    let env = agent_shell(
        &server,
        Some(&agent),
        (Some(&id), Some(&space)),
        "file-report",
    )
    .await;
    let refused = run_shell(
        &server,
        &env,
        &["file", "report", key, "--space", &space, "--json"],
    )
    .await;
    assert_json_error(&refused, 1, "caller.person_only");
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let outsider = server
        .run_as(
            SECOND_USERNAME,
            &["file", "report", key, "--space", &space, "--json"],
        )
        .await;
    assert_json_error(&outsider, 4, "not_found.generic");
    let short = format!("{}?v=9", link["short_link"].as_str().unwrap());
    let versioned = server.run(&["file", "report", &short, "--json"]).await;
    let error = assert_json_error(&versioned, 2, "cli.usage");
    assert!(
        error["detail"].as_str().unwrap().contains("whole link"),
        "{error}"
    );
}

#[tokio::test]
async fn file_delete_and_restore_use_versioned_short_link() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("File agent").await;
    let task = task_with_agent_files(&server, &space, &agent, "Done task", "Report ready").await;
    let task_id = task["task_id"].as_str().unwrap();
    let path = format!("{}/tasks/{task_id}", space_path(&space));
    server
        .json(
            Method::POST,
            &format!("{path}/upload"),
            json!({"name":"report.txt", "description":"v2", "content":"v2", "encoding":"utf-8", "size":2}),
            agent["access_token"].as_str(),
        )
        .await;
    server
        .json(
            Method::POST,
            &format!("{path}/finish"),
            json!({"state":"done", "result":{"headline":"Done"}}),
            agent["access_token"].as_str(),
        )
        .await;
    let key = task["files"][0]["key"].as_str().unwrap();
    let shown = server
        .run(&["file", "show", key, "--space", &space, "--json"])
        .await;
    assert_success(&shown);
    let versioned = format!("{}?v=1", body(&shown)["short_link"].as_str().unwrap());
    let restored = server.run(&["file", "restore", &versioned, "--json"]).await;
    assert_success(&restored);
    assert_eq!(body(&restored)["version"], 3);
    let deleted = server
        .run(&[
            "file", "delete", &versioned, "--reason", "Old", "--yes", "--json",
        ])
        .await;
    assert_success(&deleted);
    let deleted_body = body(&deleted);
    assert_eq!(deleted_body["version"], 3);
    assert!(
        deleted_body["versions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["number"] == 1 && v["tombstone_code"] == "file_gone.deleted"),
        "{deleted_body}"
    );
}
