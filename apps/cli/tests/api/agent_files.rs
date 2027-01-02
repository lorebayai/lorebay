use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Output;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{method, path, query_param, query_param_is_missing};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    AGENT_FILE_BYTES, FakeServer, WAIT, api, assert_json_error, assert_success, assert_usage, body,
    output_args, terminal,
};
use crate::network::{FILE_DELETE_WITHOUT_PREVIEW, LOSE_FILE_TRIM, Proxy, REFUSE_ENCODED_SLASH};

#[tokio::test]
async fn agent_file_download_saves_authenticated_uploaded_bytes() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let file_id = Uuid::now_v7().to_string();
    let space_id = Uuid::now_v7().to_string();
    let file = json!({"id": file_id, "key": "F-1", "file_name": "report.txt"});
    mount_download_routes(&proxy.server, &proxy.url, &file_id, &space_id).await;

    let directory = proxy.server.home.directory.path().join("downloads");
    fs::create_dir(&directory).unwrap();
    assert_named_file_forms(&proxy, "team", &file, &directory).await;
    assert_download_targets(&proxy.server, "team", &file, &directory).await;
    assert_download_destinations(&proxy, "team", &file, &directory).await;
    assert_download_names(&proxy, "team", &file, &directory).await;
    assert_download_failures(&proxy, "team", "F-1", &directory).await;
    assert_download_redirect(&proxy, "team", "F-1", &directory).await;
    assert_download_refusals(&proxy.server, "team", "F-1", &directory).await;
    assert_version_downloads(&proxy.server, "team", "F-1", &directory).await;
}

async fn mount_download_routes(fake: &FakeServer, proxy_url: &str, file_id: &str, space_id: &str) {
    let short_link = format!("{proxy_url}/f/fileabcd");
    let file_record = json!({"id": file_id, "key": "F-1", "name": "report.txt", "file_name": "report.txt", "short_link": short_link, "version": 1});
    for ns_ref in ["team", fake.namespace_id.as_str()] {
        let ns_path = format!("/api{}", api(&format!("/namespaces/{ns_ref}")));
        let space_path = format!("{ns_path}/spaces/team");
        fake.mount_json(
            "GET",
            &space_path,
            200,
            json!({"id": space_id, "slug": "team"}),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("{ns_path}/spaces/other"),
            200,
            json!({"id": Uuid::now_v7(), "slug": "other"}),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("{ns_path}/links/fileabcd"),
            200,
            json!({"kind": "file", "id": file_id, "key": "F-1", "address": format!("{proxy_url}/team/team/files/F-1"), "space": {"id": space_id, "slug": "team"}, "namespace": {"id": fake.namespace_id, "slug": "team"}}),
        )
        .await;
        for key_or_id in ["F-1", file_id] {
            fake.mount_json(
                "GET",
                &format!("{space_path}/files/{key_or_id}"),
                200,
                file_record.clone(),
            )
            .await;
            mount_content_versions(fake, &format!("{space_path}/files/{key_or_id}/content")).await;
        }
        fake.mount_json(
            "GET",
            &format!("{space_path}/files"),
            200,
            json!({"items": [{"task": {"key": "T-1"}, "files": [file_record.clone()]}]}),
        )
        .await;
        let not_found = json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."});
        for route in [
            format!("{space_path}/files/F-3/content"),
            format!("{space_path}/files/F-999/content"),
            format!("{ns_path}/spaces/other/files/F-1/content"),
        ] {
            fake.mount_json("GET", &route, 404, not_found.clone()).await;
        }
    }
}

async fn mount_content_versions(fake: &FakeServer, route: &str) {
    let disp = "attachment; filename=\"report.txt\"";
    for (ver, body) in [("1", AGENT_FILE_BYTES), ("2", "Updated report contents")] {
        Mock::given(method("GET"))
            .and(path(route))
            .and(query_param("v", ver))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Content-Disposition", disp)
                    .set_body_bytes(body),
            )
            .mount(&fake.server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path(route))
        .and(query_param("v", "9223372036854775807"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."})))
        .mount(&fake.server)
        .await;
    Mock::given(method("GET"))
        .and(path(route))
        .and(query_param_is_missing("v"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Disposition", disp)
                .set_body_bytes(AGENT_FILE_BYTES),
        )
        .mount(&fake.server)
        .await;
}

async fn assert_named_file_forms(proxy: &Proxy, space: &str, file: &Value, directory: &Path) {
    let server = &proxy.server;
    let shown = server
        .run(&["file", "show", "F-1", "--space", space, "--json"])
        .await;
    assert_success(&shown);
    let link = body(&shown)["short_link"].as_str().unwrap().to_owned();
    proxy.fault.store(REFUSE_ENCODED_SLASH, Ordering::SeqCst);
    let shown = server.run(&["file", "show", &link, "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["id"], file["id"]);
    let destination = directory.join("short-link");
    fs::create_dir(&destination).unwrap();
    let downloaded = server
        .run(&[
            "file",
            "download",
            &link,
            "--to",
            destination.to_str().unwrap(),
        ])
        .await;
    assert_success(&downloaded);
    assert_eq!(
        fs::read(destination.join("report.txt")).unwrap(),
        AGENT_FILE_BYTES.as_bytes()
    );
    let shown = server
        .run(&["file", "show", "T-1/report.txt", "--space", space, "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["id"], file["id"]);
    proxy.fault.store(0, Ordering::SeqCst);
}

async fn assert_version_downloads(fake: &FakeServer, space: &str, key: &str, directory: &Path) {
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
        (Some("2"), "Updated report contents"),
        (None, AGENT_FILE_BYTES),
    ] {
        let mut arguments = args.to_vec();
        if let Some(version) = version {
            arguments.extend(["--version", version]);
        }
        assert_success(&fake.run(&arguments).await);
        assert_eq!(
            fs::read(destination.join("report.txt")).unwrap(),
            bytes.as_bytes()
        );
    }
    assert_named_version_downloads(fake, space, &destination).await;
    for (version, exit) in [
        ("0", 2),
        ("01", 2),
        ("+1", 2),
        ("1.0", 2),
        ("9223372036854775808", 2),
        ("9223372036854775807", 4),
    ] {
        let output = fake
            .run(&[args.as_slice(), &["--version", version]].concat())
            .await;
        assert_eq!(output.status.code(), Some(exit));
    }
}

async fn assert_named_version_downloads(fake: &FakeServer, space: &str, destination: &Path) {
    let credentials = fake.credentials();
    let web = credentials["bases"]["web"].as_str().unwrap();
    let address = format!("{web}/team/{space}/files/T-1/report.txt");
    let address_v1 = format!("{address}?v=1");
    for (target, scope, version) in [
        ("T-1/report.txt", &["--space", space][..], Some("1")),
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
        assert_success(&fake.run(&[args.as_slice(), scope].concat()).await);
        assert_eq!(
            fs::read(destination.join("report.txt")).unwrap(),
            AGENT_FILE_BYTES.as_bytes()
        );
    }
}

async fn assert_download_refusals(fake: &FakeServer, space: &str, key: &str, directory: &Path) {
    for (sp, target) in [(space, "F-3"), (space, "F-999"), ("other", key)] {
        let output = fake
            .run(&[
                "file",
                "download",
                target,
                "--space",
                sp,
                "--to",
                directory.to_str().unwrap(),
                "--json",
            ])
            .await;
        assert_eq!(output.status.code(), Some(4));
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stderr).unwrap()["code"],
            "not_found.generic"
        );
    }
}

async fn assert_download_targets(fake: &FakeServer, space: &str, file: &Value, directory: &Path) {
    let key = file["key"].as_str().unwrap();
    let web = fake.credentials()["bases"]["web"]
        .as_str()
        .unwrap()
        .to_owned();
    for (index, target) in [
        key,
        file["id"].as_str().unwrap(),
        &format!("team/{space}#{key}"),
        &format!("{web}/team/{space}/files/{key}"),
        &format!("{web}/team/{space}/files/T-1/report.txt"),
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
        let output = fake.run(&arguments).await;
        assert_success(&output);
        assert_eq!(body(&output)["detail"], "File downloaded.");
        assert_eq!(
            fs::read(destination.join("report.txt")).unwrap(),
            AGENT_FILE_BYTES.as_bytes()
        );
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 1);
    }
}

async fn run_in_dir(server: &FakeServer, directory: &Path, arguments: &[&str]) -> Output {
    server
        .cli(arguments)
        .current_dir(directory)
        .output()
        .await
        .unwrap()
}

async fn assert_download_destinations(proxy: &Proxy, space: &str, file: &Value, directory: &Path) {
    let server = &proxy.server;
    let key = file["key"].as_str().unwrap();
    let regular = directory.join("regular-file");
    fs::write(&regular, b"keep bytes").unwrap();
    for invalid in [directory.join("missing"), regular] {
        let before = proxy.calls.load(Ordering::SeqCst);
        let to = invalid.to_str().unwrap();
        assert_usage(
            &server
                .run(&[
                    "file", "download", key, "--space", space, "--to", to, "--json",
                ])
                .await,
        );
        assert_eq!(proxy.calls.load(Ordering::SeqCst), before);
    }
    let target = directory.join("report.txt");
    for mode in ["human", "json"] {
        let arguments = output_args(mode, &["file", "download", key, "--space", space]);
        assert_success(&run_in_dir(server, directory, &arguments).await);
        assert_eq!(fs::read(&target).unwrap(), AGENT_FILE_BYTES.as_bytes());
        fs::write(&target, b"keep old bytes").unwrap();
        assert_eq!(
            run_in_dir(server, directory, &arguments)
                .await
                .status
                .code(),
            Some(2)
        );
        assert_eq!(fs::read(&target).unwrap(), b"keep old bytes");
        let replace = [arguments.as_slice(), &["--replace"]].concat();
        assert_success(&run_in_dir(server, directory, &replace).await);
        assert_eq!(fs::read(&target).unwrap(), AGENT_FILE_BYTES.as_bytes());
        fs::remove_file(&target).unwrap();
    }
}

async fn assert_download_names(proxy: &Proxy, space: &str, file: &Value, directory: &Path) {
    let server = &proxy.server;
    let key = file["key"].as_str().unwrap();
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
    let outside = server.home.directory.path().join("outside.txt");
    fs::write(&outside, b"do not follow link").unwrap();
    let link = directory.join("report.txt");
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

async fn assert_download_redirect(proxy: &Proxy, space: &str, key: &str, directory: &Path) {
    let trap = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = trap.local_addr().unwrap();
    fs::write(
        proxy.server.home.directory.path().join("redirect"),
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

#[tokio::test]
async fn file_delete_refuses_success_without_preview() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    let space_path = format!("{ns_path}/spaces/team");
    proxy
        .server
        .mount_json(
            "GET",
            &format!("{space_path}/files/F-1"),
            200,
            json!({"id": Uuid::now_v7(), "key": "F-1", "version": 1}),
        )
        .await;

    proxy
        .fault
        .store(FILE_DELETE_WITHOUT_PREVIEW, Ordering::SeqCst);
    let output = proxy
        .server
        .run(&[
            "file",
            "delete",
            "F-1",
            "--space",
            "team",
            "--version",
            "1",
            "--reason",
            "Outdated",
            "--yes",
            "--json",
        ])
        .await;
    assert_json_error(&output, 8, "cli.connection");
    let shown = proxy
        .server
        .run(&["file", "show", "F-1", "--space", "team", "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["version"], 1);
}

async fn mount_superseded_trim_mocks(fake: &FakeServer, plan_id: &str, other_plan_id: &str) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team"),
        200,
        json!({"id": space_id, "slug": "team", "name": "Team"}),
    )
    .await;
    use wiremock::matchers::body_json;
    let trim_path = format!("{ns_path}/spaces/{space_id}/files/versions");
    for (times, expected, id) in [(Some(1), None, plan_id), (None, Some(0), other_plan_id)] {
        let mock = Mock::given(method("DELETE"))
            .and(path(&trim_path))
            .and(query_param("superseded", "true"))
            .and(body_json(json!({"reason": "Old drafts"})))
            .respond_with(ResponseTemplate::new(422).set_body_json(json!({
                "code": "validation.failed",
                "preview": [{"plan": id, "versions": 1, "bytes": 100}],
            })));
        match (times, expected) {
            (Some(n), _) => mock.up_to_n_times(n).mount(&fake.server).await,
            (None, Some(e)) => mock.expect(e).mount(&fake.server).await,
            _ => mock.mount(&fake.server).await,
        }
    }
    Mock::given(method("DELETE"))
        .and(path(&trim_path))
        .and(query_param("superseded", "true"))
        .and(body_json(json!({"plan": plan_id, "reason": "Old drafts", "confirm": true})))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"outcome": "done", "state": "done", "versions_deleted": 1, "bytes_deleted": 100, "versions_kept": 0}),
        ))
        .mount(&fake.server)
        .await;
}

#[tokio::test]
async fn file_delete_superseded_recovers_confirmed_plan_after_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let (plan_id, other_plan_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    mount_superseded_trim_mocks(&proxy.server, &plan_id, &other_plan_id).await;

    let args = [
        "file",
        "delete",
        "--superseded",
        "--space",
        "team",
        "--reason",
        "Old drafts",
        "--yes",
    ];
    proxy.fault.store(LOSE_FILE_TRIM, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&args).await.status.code(), Some(8));
    let retried = proxy.server.run(&args).await;
    assert_success(&retried);
    assert!(String::from_utf8_lossy(&retried.stdout).contains("Deleted 1 older version in Team"));
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 3);
    assert!(!requests[1]["key"].as_str().unwrap().is_empty());
    assert_eq!(requests[1]["key"], requests[2]["key"]);
    let replayed: Value = serde_json::from_str(requests[2]["body"].as_str().unwrap()).unwrap();
    assert_eq!(replayed["plan"], plan_id);
}

#[tokio::test]
async fn file_delete_returns_not_found_when_previewed_space_is_replaced() {
    let fake = FakeServer::start().await;
    mount_replaced_file_delete(&fake).await;

    let (mut child, mut input) = terminal(
        &fake.home,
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

    input.write_all(b"y\n").unwrap();
    let mut output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    stderr.read_to_end(&mut output.stderr).await.unwrap();
    assert_json_error(&output, 4, "not_found.generic");

    let shown = fake
        .run(&["file", "show", "F-1", "--space", "general", "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["version"], 1);
    assert!(body(&shown)["tombstone"].is_null());
}

async fn mount_replaced_file_delete(fake: &FakeServer) {
    use wiremock::matchers::body_json;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_path = format!("{ns_path}/spaces/general");
    let old_space_id = Uuid::now_v7().to_string();
    let old_file_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &space_path,
        200,
        json!({"id": old_space_id, "slug": "general", "name": "General"}),
    )
    .await;
    fake.mount_json("GET", &format!("{space_path}/files/F-1"), 200, json!({"id": old_file_id, "key": "F-1", "version": 1, "tombstone": null, "space": {"id": old_space_id}})).await;
    let route = format!("{ns_path}/spaces/{old_space_id}/files/{old_file_id}/versions/1");
    Mock::given(method("DELETE"))
        .and(path(&route))
        .and(body_json(json!({"confirm": false, "reason": "Outdated"})))
        .respond_with(ResponseTemplate::new(422).set_body_json(
            json!({"code": "validation.failed", "preview": ["Deletes F-1 v1 for good."], "confirmation": "file-tok"}),
        ))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(&route))
        .and(body_json(json!({"confirm": true, "reason": "Outdated", "confirmation": "file-tok"})))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."})))
        .mount(&fake.server)
        .await;
}

#[tokio::test]
async fn file_delete_and_restore_use_versioned_short_link() {
    let fake = FakeServer::start().await;
    mount_versioned_file_link(&fake, "fshort12").await;
    let versioned = format!("{}/f/fshort12?v=1", fake.url);
    let restored = fake.run(&["file", "restore", &versioned, "--json"]).await;
    assert_success(&restored);
    assert_eq!(body(&restored)["version"], 3);
    let previewed = fake
        .run(&[
            "file", "delete", &versioned, "--reason", "Old", "--yes", "--json",
        ])
        .await;
    let error = assert_json_error(&previewed, 2, "cli.cancelled");
    assert_eq!(error["confirmation"], "link-tok");
    let deleted = fake
        .run(&[
            "file",
            "delete",
            &versioned,
            "--reason",
            "Old",
            "--confirmation",
            "link-tok",
            "--json",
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

async fn mount_versioned_file_link(fake: &FakeServer, link_code: &str) {
    use wiremock::matchers::body_json;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_id = Uuid::now_v7().to_string();
    let file_id = Uuid::now_v7().to_string();
    for ns_ref in ["team", fake.namespace_id.as_str()] {
        let p = format!("/api{}", api(&format!("/namespaces/{ns_ref}")));
        fake.mount_json("GET", &format!("{p}/links/{link_code}"), 200, json!({"kind": "file", "id": file_id, "key": "F-1", "address": format!("{}/team/team/files/F-1", fake.url), "space": {"id": space_id, "slug": "team"}, "namespace": {"id": fake.namespace_id, "slug": "team"}})).await;
        fake.mount_json(
            "GET",
            &format!("{p}/spaces/team"),
            200,
            json!({"id": space_id, "slug": "team"}),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("{p}/spaces/team/files/F-1"),
            200,
            json!({"id": file_id, "key": "F-1", "version": 1, "space": {"id": space_id}}),
        )
        .await;
    }
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces/{space_id}/files/{file_id}/restore"),
        200,
        json!({"outcome": "done", "version": 3}),
    )
    .await;
    let version_route = format!("{ns_path}/spaces/{space_id}/files/{file_id}/versions/1");
    Mock::given(method("DELETE"))
        .and(path(&version_route))
        .and(body_json(json!({"confirm": false, "reason": "Old"})))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({"code": "validation.failed", "preview": [{"kind": "file", "key": "F-1", "version": 1}], "confirmation": "link-tok"})))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(&version_route))
        .and(body_json(json!({"confirm": true, "reason": "Old", "confirmation": "link-tok"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done", "version": 3, "versions": [{"number": 1, "tombstone_code": "file_gone.deleted"}]})))
        .mount(&fake.server)
        .await;
}

#[tokio::test]
async fn file_show_prints_link_copy_line() {
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_id = Uuid::now_v7().to_string();
    let file_id = Uuid::now_v7().to_string();
    let copy_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team"),
        200,
        json!({"id": space_id, "slug": "team", "name": "Team"}),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/files/F-1"),
        200,
        json!({
            "id": file_id,
            "key": "F-1",
            "title": "Doc",
            "kind": "link",
            "agent_name": "Helper",
            "task": {"task_id": Uuid::now_v7(), "key": "T-1", "title": "Task"},
            "link": {
                "address": "https://example.com/doc",
                "recorded_for_person_id": Uuid::now_v7(),
                "recorded_for_name": "Sam",
                "capture": {
                    "file_id": copy_id,
                    "key": "F-12",
                    "name": "doc.txt",
                    "kind": "plain_text",
                    "version": 1,
                    "taken_at": "2026-11-18T10:30:00Z"
                }
            },
            "created_at": "2026-11-18T10:31:00Z",
            "completed_at": "2026-11-18T10:31:00Z"
        }),
    )
    .await;
    let output = timeout(
        WAIT,
        fake.cli(&["file", "show", "F-1", "--space", "team"])
            .env("TZ", "UTC")
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Copy:"), "{stdout}");
    assert!(stdout.contains("as of Nov 18, 10:30 AM · F-12"), "{stdout}");
}
