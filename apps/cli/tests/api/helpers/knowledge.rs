use std::fs;
use std::path::Path;
use std::process::{Output, Stdio};

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;

use super::{
    SECOND_USERNAME, Server, WAIT, assert_success, body, create, knowledge_key, list_items,
    next_command, output_args, run_list_hint,
};

pub async fn knowledge_context() -> (Server, String) {
    let server = Server::start().await;
    server.login().await;
    let space = create(&server, "Team", "Shared Knowledge").await;
    (server, space)
}

pub async fn create_entry(
    server: &Server,
    space: &str,
    name: &str,
    summary: &str,
    content: &str,
) -> Value {
    let output = server
        .run(&[
            "knowledge",
            "create",
            name,
            "--space",
            space,
            "--summary",
            summary,
            "--content",
            content,
            "--json",
        ])
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    body(&output).clone()
}

pub async fn show_entry(server: &Server, space: &str, entry: &str) -> Value {
    let output = server
        .run(&["knowledge", "show", entry, "--space", space, "--json"])
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    body(&output).clone()
}

pub async fn content_input(server: &Server, arguments: &[&str], bytes: &[u8]) -> Output {
    let mut child = server.cli(arguments).stdin(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(bytes).await.unwrap();
    timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap()
}

pub fn assert_knowledge_error(output: &Output, mode: &str, code: &str) {
    let exit = match code {
        "validation.failed" | "validation.malformed" => 2,
        "not_found.generic" => 4,
        _ => 1,
    };
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    if mode == "json" {
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], code);
        assert_eq!(error["exit_code"], output.status.code().unwrap());
        let status = match code {
            "access.role_not_allowed" => 403,
            "knowledge.path_taken" | "knowledge.version_changed" => 409,
            "validation.failed" => 422,
            "validation.malformed" => 400,
            _ => 404,
        };
        assert_eq!(error["status"], status);
    }
}

pub async fn assert_knowledge_prefix_pages(server: &Server, space: &str) {
    for prefix in ["Deploy/", "deploy"] {
        for mode in ["human", "json"] {
            let first = server
                .run(&output_args(
                    mode,
                    &["knowledge", "list", "--space", space, "--prefix", prefix],
                ))
                .await;
            assert_success(&first);
            let hint = if mode == "json" {
                next_command(&first).unwrap()
            } else {
                String::from_utf8_lossy(&first.stderr)
                    .trim()
                    .strip_prefix("Next page: ")
                    .unwrap()
                    .to_owned()
            };
            assert!(hint.contains(&format!(" --prefix '{prefix}' --after '")));
            assert!(hint.contains(" --space 'team/"));
            let last = run_list_hint(server, &hint).await;
            assert_success(&last);
            assert!(last.stderr.is_empty());
            if mode == "json" {
                assert_eq!(list_items(&first).len(), 25);
                assert_eq!(
                    list_items(&last),
                    vec![json!({"path":"deploy/nested/","name":"Nested"})]
                );
            } else {
                assert!(
                    String::from_utf8_lossy(&first.stdout).contains("Summary\\n\\t\\u{1b}[31m")
                );
                assert_eq!(
                    last.stdout,
                    b"Path\tName\tKey\tSummary\ndeploy/nested/\tNested\t\t\n"
                );
            }
        }
    }
}

pub async fn assert_empty_knowledge_search(server: &Server, space: &str) {
    let empty = server
        .run(&[
            "knowledge",
            "list",
            "--space",
            space,
            "--keyword",
            "absent",
            "--json",
        ])
        .await;
    assert_success(&empty);
    assert_eq!(list_items(&empty), Vec::<Value>::new());
    assert!(empty.stderr.is_empty());
}

pub async fn assert_viewer_reads_knowledge(server: &Server, space: &str, entry: &Value) {
    assert_success(
        &server
            .run(&[
                "member",
                "set-role",
                SECOND_USERNAME,
                "--space",
                space,
                "--role",
                "viewer",
            ])
            .await,
    );
    let shown = server
        .run_as(
            SECOND_USERNAME,
            &[
                "knowledge",
                "show",
                &knowledge_key(1),
                "--space",
                space,
                "--json",
            ],
        )
        .await;
    assert_success(&shown);
    assert_eq!(&body(&shown), entry);
    let full = format!("team/{space}#{}", entry["key"].as_str().unwrap());
    let output = server.run(&["knowledge", "show", &full, "--json"]).await;
    assert_success(&output);
    assert_eq!(&body(&output), entry);
    assert_eq!(
        show_entry(
            server,
            space,
            &format!("#{}", entry["key"].as_str().unwrap())
        )
        .await,
        *entry
    );
}

pub async fn assert_content_file_limits(server: &Server, space: &str, path: &Path) {
    for bytes in [
        vec![b'x'; 1024 * 1024],
        vec![b'x'; 1024 * 1024 + 1],
        Vec::new(),
    ] {
        fs::write(path, &bytes).unwrap();
        let output = server
            .run(&[
                "knowledge",
                "create",
                "limit.md",
                "--space",
                space,
                "--summary",
                "Limit",
                "--content-file",
                path.to_str().unwrap(),
                "--json",
            ])
            .await;
        if bytes.len() == 1024 * 1024 {
            assert_success(&output);
            assert_eq!(
                show_entry(server, space, &knowledge_key(2)).await["content"]
                    .as_str()
                    .unwrap()
                    .as_bytes(),
                bytes
            );
            let shown = server
                .run(&["knowledge", "show", &knowledge_key(2), "--space", space])
                .await;
            assert_success(&shown);
            assert!(shown.stderr.is_empty());
            let text = String::from_utf8(shown.stdout).unwrap();
            assert!(text.contains(&format!("Content: {}\n", "x".repeat(bytes.len()))));
        } else {
            assert_knowledge_error(&output, "json", "validation.failed");
        }
    }
}

pub async fn assert_other_content_sources(server: &Server, space: &str) {
    let created = content_input(
        server,
        &[
            "knowledge",
            "create",
            "stdin.md",
            "--space",
            space,
            "--summary",
            "Input",
            "--content-file",
            "-",
            "--json",
        ],
        b"stdin\r\n\tcontent\n",
    )
    .await;
    assert_success(&created);
    assert_eq!(
        show_entry(server, space, &knowledge_key(2)).await["content"],
        "stdin\r\n\tcontent\n"
    );
    let path = server.directory.path().join("changed.md");
    fs::write(&path, b"File change\r\n").unwrap();
    assert_success(
        &server
            .run(&[
                "knowledge",
                "change",
                &knowledge_key(1),
                "--space",
                space,
                "--content-file",
                path.to_str().unwrap(),
                "--version",
                "2",
            ])
            .await,
    );
    assert_eq!(
        show_entry(server, space, &knowledge_key(1)).await["content"],
        "File change\r\n"
    );
}

pub async fn confirm_deletion(server: &Server, space: &str, mode: &str, entry: &Value) {
    let key = entry["key"].as_str().unwrap();
    let deleted = server
        .run(&output_args(
            mode,
            &[
                "knowledge",
                "delete",
                key,
                "--space",
                space,
                "--yes",
                "--version",
                "1",
            ],
        ))
        .await;
    assert_success(&deleted);
    assert!(deleted.stderr.is_empty());
    let latest = show_entry(server, space, key).await;
    assert_eq!(latest["kind"], "deletion");
    assert_eq!(latest["version"], 2);
    assert_eq!(latest["content"], json!(null));
    assert_eq!(latest["summary"], json!(null));
    assert_eq!(latest["applied_by"], server.username);
    if mode == "json" {
        assert_eq!(body(&deleted), latest);
    } else {
        assert!(String::from_utf8_lossy(&deleted.stdout).contains("Kind: deletion\n"));
    }
    let shown = server
        .run(&["knowledge", "show", key, "--space", space])
        .await;
    assert_success(&shown);
    assert!(
        String::from_utf8(shown.stdout)
            .unwrap()
            .contains("Kind: deletion\n")
    );
    let list = server
        .run(&["knowledge", "list", "--space", space, "--json"])
        .await;
    assert_success(&list);
    assert_eq!(list_items(&list), Vec::<Value>::new());
}

pub async fn rollback_second_version(server: &Server, space: &str) {
    let human = server
        .run(&[
            "knowledge",
            "rollback",
            &knowledge_key(1),
            "--space",
            space,
            "2",
            "--version",
            "4",
        ])
        .await;
    assert_success(&human);
    assert!(human.stderr.is_empty());
    assert!(
        String::from_utf8(human.stdout)
            .unwrap()
            .contains("Content: # Second\n\ttext\n")
    );
}

pub async fn assert_keyword_conflict(server: &Server, space: &str, keyword: &str) {
    for mode in ["human", "json"] {
        let first = server
            .run(&output_args(
                mode,
                &["knowledge", "list", "--space", space, "--keyword", keyword],
            ))
            .await;
        assert_success(&first);
        let hint = if mode == "json" {
            next_command(&first).unwrap()
        } else {
            String::from_utf8(first.stderr).unwrap()
        };
        assert!(hint.contains(" --keyword 'needle '\\''quoted'\\'' %_\\ &?' --after '"));
        let refused = server
            .run(&output_args(
                mode,
                &[
                    "knowledge",
                    "list",
                    "--space",
                    space,
                    "--prefix",
                    "nested/",
                    "--keyword",
                    keyword,
                ],
            ))
            .await;
        assert_knowledge_error(&refused, mode, "validation.failed");
    }
}

pub async fn assert_single_knowledge_entry(server: &Server, space: &str) {
    let list = server
        .run(&["knowledge", "list", "--space", space, "--json"])
        .await;
    assert_success(&list);
    assert_eq!(list_items(&list).len(), 1);
}

pub async fn assert_foreign_knowledge_id(server: &Server, space: &str) {
    use super::PASSWORD;
    use reqwest::Method;

    let browser = server
        .internal_json(
            Method::POST,
            "/v1/me/sessions",
            json!({"method":"password","login":server.username,"password":PASSWORD}),
            None,
        )
        .await;
    let token = browser["access_token"].as_str();
    let root = format!("/v1/namespaces/{}/spaces", server.username);
    server
        .internal_json(
            Method::POST,
            &root,
            json!({"name":"Foreign","summary":"Foreign"}),
            token,
        )
        .await;
    let path = format!("{root}/foreign/knowledge");
    let foreign = server
        .internal_json(
            Method::POST,
            &path,
            json!({"path":"guide.md","summary":"Foreign","content":"Foreign"}),
            token,
        )
        .await;
    let id = foreign["id"].as_str().unwrap();
    for arguments in [
        vec!["knowledge", "show", id, "--space", space, "--json"],
        vec![
            "knowledge",
            "change",
            id,
            "--space",
            space,
            "--version",
            "1",
            "--name",
            "Forbidden",
            "--json",
        ],
    ] {
        assert_knowledge_error(&server.run(&arguments).await, "json", "not_found.generic");
    }
    assert_eq!(
        server
            .internal_json(Method::GET, &format!("{path}/{id}"), Value::Null, token)
            .await,
        foreign
    );
}
