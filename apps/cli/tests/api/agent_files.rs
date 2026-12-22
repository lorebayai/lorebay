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
    AGENT_FILE_BYTES, SECOND_USERNAME, Server, assert_success, assert_usage, body, create,
    file_key, output_args, space_path, task_with_agent_files,
};
use crate::network::Proxy;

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
    for (target, scope) in [
        (task_path.as_str(), &["--space", space][..]),
        (address.as_str(), &[][..]),
    ] {
        let args = [
            "file",
            "download",
            target,
            "--to",
            destination.to_str().unwrap(),
            "--replace",
            "--version",
            "1",
        ];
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
