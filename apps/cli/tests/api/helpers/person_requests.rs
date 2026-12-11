use crate::helpers::{list_items, next_command, output_args};
use std::fs;
use std::path::Path;
use std::process::Output;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::{
    SECOND_USERNAME, Server, assert_success, assert_usage, body, content_input, create_entry,
    human_time, knowledge_json, knowledge_key, request_key, run_list_hint, show_entry, space_path,
};

pub async fn contributor(server: &Server, space: &str) {
    server.login_as(SECOND_USERNAME).await;
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                space,
                "--role",
                "contributor",
            ])
            .await,
    );
}

pub async fn person_request_json(server: &Server, arguments: &[&str]) -> Value {
    let mut command = vec!["request"];
    command.extend_from_slice(arguments);
    if matches!(arguments[0], "approve" | "reject") && !command.contains(&"--revision") {
        command.extend(["--revision", "1"]);
    }
    command.extend(["--json"]);
    let output = server.run(&command).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    if arguments[0] == "list" {
        json!(list_items(&output))
    } else {
        body(&output)
    }
}

pub async fn create_person_request(
    server: &Server,
    space: &str,
    name: &str,
    summary: &str,
    content: &str,
) -> Value {
    person_request_json(
        server,
        &[
            "create",
            name,
            "--space",
            space,
            "--summary",
            summary,
            "--content",
            content,
        ],
    )
    .await
}

pub async fn show_person_request(server: &Server, space: &str, key: &str) -> Value {
    let person_request = person_request_json(server, &["show", key, "--space", space]).await;
    let api = server
        .json(
            Method::GET,
            &format!("{}/requests/{key}", space_path(space)),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    assert_eq!(api, person_request);
    let reference = format!("team/{space}#{key}");
    let output = server.run(&["request", "show", &reference, "--json"]).await;
    assert_success(&output);
    assert_eq!(body(&output), person_request);
    person_request
}

pub async fn submit_agent_person_request(
    server: &Server,
    space: &str,
    agent: &Value,
    task: &Value,
) -> Value {
    let task_id = task["task_id"].as_str().unwrap();
    server
        .json(
            Method::POST,
            &format!("{}/knowledge/propose", space_path(space)),
            json!({
                "task_id":task_id, "action": "create", "name": "agent.md", "summary": "Agent guide",
                "content": "# Shared\n\tcontent",
            }),
            agent["access_token"].as_str(),
        )
        .await
        .clone()
}

pub fn assert_person_request_fields(output: &Output, person_request: &Value, target: &str) {
    assert_success(output);
    assert!(output.stderr.is_empty());
    let mut expected = String::new();
    for (label, field) in [
        ("Key", "key"),
        ("Action", "action"),
        ("Status", "status"),
        ("Target", "target"),
        ("Proposed name", "new_name"),
        ("Proposed summary", "new_summary"),
        ("Content", "new_content"),
        ("Requested by", "requested_by"),
        ("Submitting agent", "requester_agent_name"),
        ("Source task", "from_task_key"),
        ("Created at", "created_at"),
        ("Base version", "base_version"),
        ("Base name", "base_name"),
        ("Revision", "revision"),
        ("Outdated", "outdated"),
        ("Last revising agent", "reviser_agent_name"),
        ("Revised by", "revised_by"),
        ("Revised at", "revised_at"),
        ("Decided by", "decided_by"),
        ("Decided at", "decided_at"),
        ("Rejection reason", "reject_reason"),
    ] {
        let value = match (field, &person_request[field]) {
            ("target", _) => target.to_owned(),
            (_, Value::Null) => String::new(),
            (_, value) if field.ends_with("_at") => human_time(value),
            (_, Value::String(text)) => text.clone(),
            (_, value) => value.to_string(),
        };
        let escaped: String = value
            .chars()
            .flat_map(|character| {
                if (character.is_control() || character == '\u{202e}')
                    && !(field == "new_content" && matches!(character, '\n' | '\t'))
                {
                    character.escape_default().collect::<Vec<_>>()
                } else {
                    vec![character]
                }
            })
            .collect();
        expected.push_str(&format!("{label}: {escaped}\n"));
    }
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

pub async fn assert_person_request_pages(
    server: &Server,
    command: &[&str],
    expected: &[(u32, &str)],
) {
    for mode in ["human", "json"] {
        let mut output = server.run(&output_args(mode, command)).await;
        for (page, chunk) in expected.chunks(25).enumerate() {
            assert_success(&output);
            if mode == "json" {
                let rows = list_items(&output);
                assert_eq!(rows.len(), chunk.len());
                for (row, (number, _)) in rows.iter().zip(chunk) {
                    let person_request =
                        show_person_request(server, command[3], &request_key(number)).await;
                    assert_request_row(row, &person_request);
                }
            } else {
                let text = String::from_utf8_lossy(&output.stdout);
                assert_eq!(text.lines().count(), chunk.len() + 1);
                assert!(
                    text.starts_with("Key\tAction\tStatus\tOutdated\tTarget\tProposed summary\n")
                );
                for (line, (number, target)) in text.lines().skip(1).zip(chunk) {
                    assert_eq!(line.split('\t').next(), Some(request_key(number).as_str()));
                    assert_eq!(line.split('\t').nth(4), Some(*target));
                }
            }
            let hint = if mode == "json" {
                assert!(output.stderr.is_empty());
                next_command(&output)
            } else {
                String::from_utf8_lossy(&output.stderr)
                    .trim()
                    .strip_prefix("Next page: ")
                    .map(str::to_owned)
            };
            assert_eq!(hint.is_none(), page + 1 == expected.len().div_ceil(25));
            if let Some(hint) = hint {
                assert!(hint.contains(" --after '"));
                assert!(hint.contains(" --space 'team/"));
                for pair in command[4..].as_chunks::<2>().0 {
                    assert!(hint.contains(&format!(
                        " {} '{}'",
                        pair[0],
                        pair[1].replace('\'', "'\\''")
                    )));
                }
                output = run_list_hint(server, &hint).await;
            }
        }
    }
}

pub async fn assert_person_request_error(
    server: &Server,
    output: &Output,
    request: (&str, &str, &str, Value),
    mode: &str,
) {
    let problem = person_request_problem(server, request).await;
    assert_eq!(
        output.status.code(),
        Some(problem["exit_code"].as_i64().unwrap() as i32)
    );
    assert!(output.stdout.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    if mode == "json" {
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stderr).unwrap(),
            problem
        );
    } else {
        let mut expected = format!(
            "{} (exit {}): {}",
            problem["code"].as_str().unwrap(),
            problem["exit_code"],
            problem["detail"].as_str().unwrap()
        );
        if let Some(errors) = problem["errors"].as_array() {
            for error in errors {
                expected.push_str(&format!(": {}", error["detail"].as_str().unwrap()));
            }
        }
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("{expected}\n")
        );
    }
}

pub async fn assert_person_request_usage(server: &mut Server, space: &str) {
    server.stop();
    for mut command in [
        vec!["list", "--space", space, "--status", "decided"],
        vec!["change", &knowledge_key(1), "--space", space],
        vec![
            "create",
            "missing.md",
            "--space",
            space,
            "--summary",
            "Summary",
        ],
        vec![
            "create",
            "both.md",
            "--space",
            space,
            "--summary",
            "Summary",
            "--content",
            "Text",
            "--content-file",
            "-",
        ],
        vec![
            "change",
            &knowledge_key(1),
            "--space",
            space,
            "--content",
            "Text",
            "--content-file",
            "-",
        ],
        vec!["reject", &request_key(1), "--space", space],
    ] {
        command.insert(0, "request");
        command.extend(["--json"]);
        assert_usage(&server.run(&command).await);
    }
}

pub async fn assert_person_request_sources(server: &Server, space: &str, path: &Path) {
    create_entry(server, space, "guide.md", "Keep summary", "Original").await;
    fs::write(path, b"File change\r\n\tcontent\n").unwrap();
    let changed = person_request_json(
        server,
        &[
            "change",
            &knowledge_key(1),
            "--space",
            space,
            "--content-file",
            path.to_str().unwrap(),
        ],
    )
    .await;
    assert_eq!(changed["new_content"], "File change\r\n\tcontent\n");
    assert_eq!(changed["new_summary"], Value::Null);
    for arguments in [
        vec![
            "request",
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
        vec![
            "request",
            "change",
            "guide.md",
            "--space",
            space,
            "--content-file",
            "-",
            "--json",
        ],
    ] {
        let output = content_input(server, &arguments, b"stdin\r\n\tcontent\n").await;
        assert_success(&output);
        assert!(output.stderr.is_empty());
        let person_request = body(&output).clone();
        assert_eq!(person_request["new_content"], "stdin\r\n\tcontent\n");
        assert_eq!(
            show_person_request(server, space, person_request["key"].as_str().unwrap()).await,
            person_request
        );
        assert_usage(&content_input(server, &arguments, &[0xff]).await);
    }
    assert_person_request_file_limits(server, space, path).await;
    assert_invalid_person_request_files(server, space, path).await;
    assert_eq!(
        knowledge_json(server, &["show", &knowledge_key(1), "--space", space]).await["content"],
        "Original"
    );
}

pub async fn assert_empty_person_request_search(server: &Server, space: &str) {
    for mode in ["human", "json"] {
        let empty = server
            .run(&output_args(
                mode,
                &["request", "list", "--space", space, "--keyword", "absent"],
            ))
            .await;
        assert_success(&empty);
        assert!(empty.stderr.is_empty());
        if mode == "json" {
            assert!(list_items(&empty).is_empty());
        } else {
            assert_eq!(
                empty.stdout,
                b"Key\tAction\tStatus\tOutdated\tTarget\tProposed summary\n"
            );
        }
    }
}

pub async fn propose_rollback(server: &Server, space: &str) -> (Value, Value) {
    let old = server
        .run_as(
            SECOND_USERNAME,
            &[
                "knowledge",
                "show",
                &knowledge_key(1),
                "--space",
                space,
                "--version",
                "1",
                "--json",
            ],
        )
        .await;
    assert_success(&old);
    let old = body(&old).clone();
    let output = server
        .run_as(
            SECOND_USERNAME,
            &[
                "request",
                "change",
                &knowledge_key(1),
                "--space",
                space,
                "--summary",
                old["summary"].as_str().unwrap(),
                "--content",
                old["content"].as_str().unwrap(),
                "--json",
            ],
        )
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let person_request = body(&output).clone();
    assert_eq!(
        show_person_request(server, space, &request_key(1)).await,
        person_request
    );
    (old, person_request)
}

async fn assert_person_request_file_limits(server: &Server, space: &str, path: &Path) {
    for bytes in [
        vec![b'x'; 1024 * 1024],
        vec![b'x'; 1024 * 1024 + 1],
        Vec::new(),
    ] {
        fs::write(path, &bytes).unwrap();
        for mut arguments in [
            vec!["create", "limit.md", "--space", space, "--summary", "Limit"],
            vec!["change", &knowledge_key(1), "--space", space],
        ] {
            arguments.insert(0, "request");
            arguments.extend(["--content-file", path.to_str().unwrap(), "--json"]);
            let output = server.run(&arguments).await;
            if bytes.len() == 1024 * 1024 {
                assert_success(&output);
                let person_request = body(&output).clone();
                assert_eq!(
                    person_request["new_content"].as_str().unwrap().as_bytes(),
                    bytes
                );
                assert_eq!(
                    show_person_request(server, space, person_request["key"].as_str().unwrap())
                        .await,
                    person_request
                );
            } else {
                assert_eq!(output.status.code(), Some(2));
                assert!(output.stdout.is_empty());
                let error: Value = serde_json::from_slice(&output.stderr).unwrap();
                assert_eq!(error["code"], "validation.failed");
            }
        }
    }
}

async fn person_request_problem(server: &Server, request: (&str, &str, &str, Value)) -> Value {
    let (space, key, action, input) = request;
    let credentials = request_caller_credentials(server, action);
    let wire_action = if action == "reject" {
        "decline"
    } else {
        action
    };
    let response = server
        .client
        .post(format!(
            "{}/api{}/knowledge/proposals/{key}/{wire_action}",
            server.url,
            space_path(space)
        ))
        .bearer_auth(credentials["access_token"].as_str().unwrap())
        .json(&input)
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        if action == "approve" {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        }
    );
    let problem: Value = response.json().await.unwrap();
    assert_eq!(
        problem["code"],
        if action == "approve" {
            "access.role_not_allowed"
        } else {
            "validation.failed"
        }
    );
    problem
}

async fn assert_invalid_person_request_files(server: &Server, space: &str, path: &Path) {
    fs::write(path, [0xff, 0xfe]).unwrap();
    for source in [
        path.to_path_buf(),
        server.directory.path().join("missing.md"),
        server.directory.path().to_path_buf(),
    ] {
        for mut arguments in [
            vec![
                "create",
                "invalid.md",
                "--space",
                space,
                "--summary",
                "Summary",
            ],
            vec!["change", &knowledge_key(1), "--space", space],
        ] {
            arguments.insert(0, "request");
            arguments.extend(["--content-file", source.to_str().unwrap(), "--json"]);
            assert_usage(&server.run(&arguments).await);
        }
    }
}

pub async fn assert_withdrawn_request(
    server: &Server,
    space: &str,
    key: &str,
    person_request: &Value,
) {
    let shown = server
        .run(&["request", "show", key, "--space", space])
        .await;
    assert_person_request_fields(&shown, person_request, "guide.md");
    assert!(
        String::from_utf8(shown.stdout)
            .unwrap()
            .contains("Rejection reason: Superseded\\n\\t\\u{1b}[31m\n")
    );
}

fn assert_request_row(row: &Value, request: &Value) {
    for field in [
        "key",
        "action",
        "status",
        "requested_by",
        "requester_agent_name",
        "target",
        "new_name",
        "new_summary",
        "created_at",
    ] {
        assert_eq!(row[field], request[field]);
    }
}

pub async fn assert_human_request_creation(server: &Server, space: &str, content: &str) {
    let created = server
        .run(&[
            "request",
            "create",
            "human.md",
            "--space",
            space,
            "--summary",
            "Human",
            "--content",
            content,
        ])
        .await;
    assert_person_request_fields(
        &created,
        &show_person_request(server, space, &request_key(2)).await,
        "human.md",
    );
}

pub async fn assert_pending_request_listing(server: &Server, space: &str) {
    let list = server
        .run(&["request", "list", "--space", space, "--status", "pending"])
        .await;
    assert_success(&list);
    let text = String::from_utf8(list.stdout).unwrap();
    assert!(text.starts_with("Key\tAction\tStatus\tOutdated\tTarget\tProposed summary\n"));
    assert!(text.contains(r#"K-1 guide "quoted"\path.md"#));
    assert!(text.contains("R-7\tcreate\tpending\tfalse\tdraft \"quoted\"\\new.md\tDraft"));
    assert!(text.contains("New\\n\\t\\u{1b}[31m"));
}

pub async fn assert_keyword_request_pages(server: &Server, space: &str, keyword: &str) {
    assert_person_request_pages(
        server,
        &["request", "list", "--space", space, "--keyword", keyword],
        &[
            (6, r"K-2 needle 'quoted' %_\ &?"),
            (5, r"K-2 needle 'quoted' %_\ &?"),
            (3, r"needle 'quoted' %_\ &?"),
            (2, "two.md"),
            (1, "K-1 one.md"),
        ],
    )
    .await;
    assert_person_request_pages(
        server,
        &[
            "request",
            "list",
            "--space",
            space,
            "--status",
            "pending",
            "--keyword",
            keyword,
        ],
        &[
            (6, r"K-2 needle 'quoted' %_\ &?"),
            (5, r"K-2 needle 'quoted' %_\ &?"),
            (3, r"needle 'quoted' %_\ &?"),
        ],
    )
    .await;
    assert_many_keyword_requests(server, space, keyword).await;
}

pub async fn assert_current_request_approval(server: &Server, space: &str, person_request: &Value) {
    let key = request_key(1);
    let entry_key = knowledge_key(1);
    person_request_json(server, &["revise", &key, "--space", space]).await;
    let approved = server
        .run(&[
            "request",
            "approve",
            &key,
            "--space",
            space,
            "--revision",
            "2",
        ])
        .await;
    let decided = show_person_request(server, space, &key).await;
    assert_person_request_fields(&approved, &decided, "K-1 renamed.md");
    assert_eq!(decided["status"], "approved");
    assert_eq!(decided["decided_by"], server.username);
    assert!(decided["decided_at"].as_str().unwrap().ends_with('Z'));
    assert!(decided.get("outdated").is_none());
    let entry = show_entry(server, space, &entry_key).await;
    assert_eq!(entry["name"], "renamed.md");
    assert_eq!(entry["summary"], "Intervening");
    assert_eq!(entry["content"], person_request["new_content"]);
    assert_eq!(entry["version"], 3);
}

pub async fn assert_no_knowledge(server: &Server, space: &str) {
    assert_eq!(
        knowledge_json(server, &["list", "--space", space]).await,
        json!([])
    );
}

fn request_caller_credentials(server: &Server, action: &str) -> Value {
    let credentials = if action == "approve" {
        serde_json::from_slice::<Value>(
            &fs::read(
                server
                    .directory
                    .path()
                    .join(SECOND_USERNAME)
                    .join("credentials.json"),
            )
            .unwrap(),
        )
        .unwrap()
    } else {
        server.credentials()
    };

    if action == "approve" {
        credentials["sign_ins"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| {
                entry["bases"]["api"] == credentials["current_server"]
                    && entry["namespace"] == "team"
            })
            .unwrap()
            .clone()
    } else {
        credentials
    }
}

pub async fn assert_many_keyword_requests(server: &Server, space: &str, keyword: &str) {
    for number in 0..26 {
        create_person_request(
            server,
            space,
            &format!("page-{number:02}.md"),
            keyword,
            "Content",
        )
        .await;
    }
    let page_names: Vec<_> = (0..26)
        .rev()
        .map(|number| format!("page-{number:02}.md"))
        .collect();
    let expected: Vec<_> = page_names
        .iter()
        .enumerate()
        .map(|(index, name)| ((32 - index) as u32, name.as_str()))
        .chain([
            (6, r"K-2 needle 'quoted' %_\ &?"),
            (5, r"K-2 needle 'quoted' %_\ &?"),
            (3, r"needle 'quoted' %_\ &?"),
            (2, "two.md"),
            (1, "K-1 one.md"),
        ])
        .collect();
    assert_person_request_pages(
        server,
        &["request", "list", "--space", space, "--keyword", keyword],
        &expected,
    )
    .await;
    assert_empty_person_request_search(server, space).await;
}

pub async fn create_contributor_request(server: &Server, space: &str) {
    let created = server
        .run_as(
            SECOND_USERNAME,
            &[
                "request",
                "create",
                "guide.md",
                "--space",
                space,
                "--summary",
                "Summary",
                "--content",
                "Content",
                "--json",
            ],
        )
        .await;
    assert_success(&created);
}
