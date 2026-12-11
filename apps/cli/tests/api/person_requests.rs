use std::fs;

use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{
    SECOND_USERNAME, assert_current_request_approval, assert_human_request_creation,
    assert_keyword_request_pages, assert_no_knowledge, assert_pending_request_listing,
    assert_person_request_error, assert_person_request_fields, assert_person_request_pages,
    assert_person_request_sources, assert_person_request_usage, assert_success, assert_usage,
    assert_withdrawn_request, body, contributor, create_contributor_request, create_entry,
    create_person_request, create_task, knowledge_context, knowledge_json, knowledge_key,
    output_args, person_request_json, propose_rollback, read_entry_version, request_key,
    show_entry, show_person_request, space_path, submit_agent_person_request,
};

#[tokio::test]
async fn person_request_create_submits_pending_person_request() {
    let (server, space) = knowledge_context().await;
    let content = "# Guide\n\t**source**\r\u{1b}[31m\u{202e}";
    let summary = "Summary\n\t\u{1b}[31m";
    let person_request = create_person_request(&server, &space, "guide.md", summary, content).await;
    assert_eq!(person_request["key"], request_key(1));
    assert_eq!(person_request["action"], "create");
    assert_eq!(person_request["status"], "pending");
    assert_eq!(person_request["new_name"], "guide.md");
    assert_eq!(person_request["new_summary"], summary);
    assert_eq!(person_request["new_content"], content);
    assert_eq!(person_request["requested_by"], server.username);
    for field in [
        "target",
        "requester_agent_name",
        "from_task_key",
        "base_version",
        "decided_by",
        "decided_at",
        "reject_reason",
    ] {
        assert_eq!(person_request[field], Value::Null, "{field}");
    }
    assert!(
        person_request["created_at"]
            .as_str()
            .unwrap()
            .ends_with('Z')
    );
    assert_eq!(person_request["outdated"], false);
    assert_eq!(
        show_person_request(&server, &space, person_request["id"].as_str().unwrap()).await,
        person_request
    );
    let shown = server
        .run(&["request", "show", &request_key(1), "--space", &space])
        .await;
    assert_person_request_fields(&shown, &person_request, "guide.md");
    let text = String::from_utf8(shown.stdout).unwrap();
    assert!(text.contains("Proposed summary: Summary\\n\\t\\u{1b}[31m\n"));
    assert!(text.contains("Content: # Guide\n\t**source**\\r\\u{1b}[31m\\u{202e}\n"));
    assert!(!text.contains(['\u{1b}', '\r', '\u{202e}']));
    assert_eq!(
        knowledge_json(&server, &["list", "--space", &space]).await,
        json!([])
    );
    assert_human_request_creation(&server, &space, content).await;
}

#[tokio::test]
async fn person_request_delete_submits_person_request_without_confirmation() {
    let (server, space) = knowledge_context().await;
    let first = create_entry(&server, &space, "guides/a ?#%+#.md", "First", "Keep").await;
    let second = create_entry(&server, &space, "K-1.txt", "Key-shaped name", "Second").await;
    let third = create_entry(&server, &space, "K-01", "Name", "Third").await;
    let fourth = create_entry(&server, &space, "guides/sub.md", "Nested", "Fourth").await;
    let fifth = create_entry(&server, &space, "guides/.#K-1", "Dot", "Fifth").await;
    let sixth = create_entry(&server, &space, "guides/..#K-1", "Parent", "Sixth").await;
    let seventh = create_entry(&server, &space, "guides/#K-1", "Empty", "Seventh").await;
    for (index, (entry, expected)) in [
        (first["id"].as_str().unwrap(), &first),
        (&knowledge_key(1), &first),
        (&knowledge_key(2), &second),
        ("k-1.txt", &second),
        ("K-01", &third),
        ("guides/a ?#%+#.md", &first),
        ("guides/sub.md", &fourth),
        (&format!("team/{space}#K-1"), &first),
        ("guides/.#K-1", &fifth),
        ("guides/..#K-1", &sixth),
        ("guides/#K-1", &seventh),
    ]
    .into_iter()
    .enumerate()
    {
        let mode = if index % 2 == 0 { "human" } else { "json" };
        let mut arguments = vec!["request", "delete", entry];
        if !entry.starts_with("team/") {
            arguments.extend(["--space", &space]);
        }
        let output = server.run(&output_args(mode, &arguments)).await;
        assert_success(&output);
        assert!(output.stderr.is_empty());
        let key = request_key(index + 1);
        let person_request = show_person_request(&server, &space, &key).await;
        assert_eq!(person_request["status"], "pending");
        assert_eq!(person_request["action"], "delete");
        assert_eq!(
            person_request["target"],
            json!({"id":expected["id"],"key": expected["key"], "name": expected["name"]})
        );
        assert_eq!(
            &show_entry(&server, &space, expected["key"].as_str().unwrap()).await,
            expected
        );
        if mode == "json" {
            assert_eq!(body(&output), person_request);
        } else {
            let target = format!(
                "{} {}",
                expected["key"].as_str().unwrap(),
                expected["name"].as_str().unwrap()
            );
            assert_person_request_fields(&output, &person_request, &target);
        }
    }
    person_request_json(&server, &["approve", &request_key(1), "--space", &space]).await;
    assert_eq!(
        show_entry(&server, &space, &knowledge_key(1)).await["kind"],
        "deletion"
    );
}

#[tokio::test]
async fn person_request_change_proposes_old_version_as_rollback() {
    for name in [
        "guide#review.md",
        "guides/.#K-1",
        "guides/..#K-1",
        "guides/#K-1",
    ] {
        let (server, space) = knowledge_context().await;
        create_entry(
            &server,
            &space,
            "guide.md",
            "Old summary",
            "# Old\n\tcontent",
        )
        .await;
        let current = knowledge_json(
            &server,
            &[
                "change",
                &knowledge_key(1),
                "--space",
                &space,
                "--name",
                name,
                "--summary",
                "New",
                "--content",
                "New content",
            ],
        )
        .await;
        contributor(&server, &space).await;
        let (old, person_request) =
            propose_rollback(&server, &space, current["name"].as_str().unwrap()).await;
        assert_eq!(person_request["status"], "pending");
        assert_eq!(person_request["action"], "change");
        assert_eq!(
            person_request["target"],
            json!({"id":current["id"],"key":current["key"],"name":current["name"]})
        );
        assert_eq!(person_request["new_name"], Value::Null);
        assert_eq!(person_request["new_summary"], old["summary"]);
        assert_eq!(person_request["new_content"], old["content"]);
        assert_eq!(person_request["base_version"], 2);
        assert_eq!(
            show_entry(&server, &space, &knowledge_key(1)).await,
            current
        );
        person_request_json(&server, &["approve", &request_key(1), "--space", &space]).await;
        let restored = show_entry(&server, &space, &knowledge_key(1)).await;
        assert_eq!(restored["version"], 3);
        assert_eq!(restored["name"], name);
        assert_eq!(restored["summary"], old["summary"]);
        assert_eq!(restored["content"], old["content"]);
        assert_eq!(
            read_entry_version(&server, &space, &knowledge_key(1), 2).await,
            current
        );
    }
}

#[tokio::test]
async fn person_request_list_filters_by_status() {
    let entry = knowledge_key(1);
    let (mut server, space) = knowledge_context().await;
    let name = r#"guide "quoted"\path.md"#;
    create_entry(&server, &space, name, "Guide", "Keep").await;
    for name in ["one.md", "two.md", "three.md", "four.md"] {
        create_person_request(&server, &space, name, "Summary", "Content").await;
    }
    for key in [request_key(1), request_key(2)] {
        person_request_json(&server, &["approve", &key, "--space", &space]).await;
    }
    for key in [request_key(3), request_key(4)] {
        person_request_json(
            &server,
            &["reject", &key, "--space", &space, "--reason", "Superseded"],
        )
        .await;
    }
    person_request_json(
        &server,
        &[
            "change",
            &entry,
            "--space",
            &space,
            "--summary",
            "New\n\t\u{1b}[31m",
        ],
    )
    .await;
    person_request_json(&server, &["delete", &entry, "--space", &space]).await;
    create_person_request(
        &server,
        &space,
        r#"draft "quoted"\new.md"#,
        "Draft",
        "Content",
    )
    .await;
    for (status, expected) in [
        (
            "pending",
            vec![
                (7, r#"draft "quoted"\new.md"#),
                (6, r#"K-1 guide "quoted"\path.md"#),
                (5, r#"K-1 guide "quoted"\path.md"#),
            ],
        ),
        ("approved", vec![(2, "K-3 two.md"), (1, "K-2 one.md")]),
        ("rejected", vec![(4, "four.md"), (3, "three.md")]),
    ] {
        assert_person_request_pages(
            &server,
            &["request", "list", "--space", &space, "--status", status],
            &expected,
        )
        .await;
    }
    assert_pending_request_listing(&server, &space).await;
    assert_person_request_usage(&mut server, &space).await;
}

#[tokio::test]
async fn person_request_list_filters_by_keyword() {
    let (server, space) = knowledge_context().await;
    let keyword = "needle 'quoted' %_\\ &?";
    for (name, summary) in [
        ("one.md", keyword),
        ("two.md", keyword),
        (keyword, "Summary"),
        ("other.md", "Other"),
    ] {
        create_person_request(&server, &space, name, summary, "Content").await;
    }
    person_request_json(&server, &["approve", &request_key(1), "--space", &space]).await;
    person_request_json(
        &server,
        &[
            "reject",
            &request_key(2),
            "--space",
            &space,
            "--reason",
            "Superseded",
        ],
    )
    .await;
    create_entry(&server, &space, keyword, "Target", "Keep").await;
    person_request_json(
        &server,
        &[
            "change",
            &knowledge_key(2),
            "--space",
            &space,
            "--content",
            "Changed",
        ],
    )
    .await;
    person_request_json(&server, &["delete", &knowledge_key(2), "--space", &space]).await;
    assert_keyword_request_pages(&server, &space, keyword).await;
}

#[tokio::test]
async fn person_request_create_reads_content_from_file() {
    let (server, space) = knowledge_context().await;
    let path = server.directory.path().join("request.md");
    let content = format!("\u{feff}{}", "# Guide\r\n\t\u{00e9} text\n".repeat(16_000));
    assert!(content.len() > 200 * 1024);
    fs::write(&path, &content).unwrap();
    let output = server
        .run(&[
            "request",
            "create",
            "guide.md",
            "--space",
            &space,
            "--summary",
            "From file",
            "--content-file",
            path.to_str().unwrap(),
            "--json",
        ])
        .await;
    assert_success(&output);
    let person_request = show_person_request(&server, &space, &request_key(1)).await;
    assert_eq!(body(&output), person_request);
    assert_eq!(person_request["new_content"], content);
    assert_eq!(person_request["status"], "pending");
    assert_eq!(
        knowledge_json(&server, &["list", "--space", &space]).await,
        json!([])
    );
    assert_person_request_sources(&server, &space, &path).await;
}

#[tokio::test]
async fn person_request_show_marks_outdated() {
    let entry_key = knowledge_key(1);
    let key = request_key(1);
    let (server, space) = knowledge_context().await;
    create_entry(
        &server,
        &space,
        r#"guides/a "quoted"\path ?#%+.md"#,
        "Original",
        "Old",
    )
    .await;
    let person_request = person_request_json(
        &server,
        &[
            "change",
            &entry_key,
            "--space",
            &space,
            "--name",
            "renamed.md",
            "--content",
            "# Proposed\n\tcontent",
        ],
    )
    .await;
    assert_eq!(person_request["outdated"], false);
    assert_eq!(person_request["new_summary"], Value::Null);
    assert_eq!(person_request["target"]["key"], knowledge_key(1));
    knowledge_json(
        &server,
        &[
            "change",
            &entry_key,
            "--space",
            &space,
            "--summary",
            "Intervening",
        ],
    )
    .await;
    let shown = show_person_request(&server, &space, &key).await;
    assert_eq!(shown["outdated"], true);
    let human = server
        .run(&["request", "show", &key, "--space", &space])
        .await;
    assert_person_request_fields(&human, &shown, r#"K-1 guides/a "quoted"\path ?#%+.md"#);
    assert!(
        String::from_utf8(human.stdout)
            .unwrap()
            .contains("Outdated: true\n")
    );
    assert_current_request_approval(&server, &space, &person_request).await;
}

#[tokio::test]
async fn person_request_approve_makes_agent_person_request_readable_as_knowledge() {
    let (server, space) = knowledge_context().await;
    contributor(&server, &space).await;
    let agent_name = "Writer\n\t\u{1b}[31m";
    let agent = server.agent_as(agent_name, SECOND_USERNAME).await;
    let task = create_task(&server, &space, &agent, "Write guide").await;
    let mut person_request = submit_agent_person_request(&server, &space, &agent, &task).await;
    assert_eq!(person_request["task_title"], "Write guide");
    person_request.as_object_mut().unwrap().remove("task_title");
    assert_eq!(person_request["requested_by"], SECOND_USERNAME);
    assert_eq!(person_request["requester_agent_name"], agent_name);
    assert_eq!(person_request["from_task_key"], task["key"]);
    assert_eq!(
        show_person_request(&server, &space, &request_key(1)).await,
        person_request
    );
    let human = server
        .run(&["request", "show", &request_key(1), "--space", &space])
        .await;
    assert_person_request_fields(&human, &person_request, "agent.md");
    assert!(
        String::from_utf8(human.stdout)
            .unwrap()
            .contains("Submitting agent: Writer\\n\\t\\u{1b}[31m\n")
    );
    let approved =
        person_request_json(&server, &["approve", &request_key(1), "--space", &space]).await;
    assert_eq!(approved["status"], "approved");
    assert_eq!(approved["decided_by"], server.username);
    assert!(
        approved["decided_at"].as_str().unwrap() >= person_request["created_at"].as_str().unwrap()
    );
    assert_eq!(
        show_person_request(&server, &space, &request_key(1)).await,
        approved
    );
    let read = server
        .json(
            Method::GET,
            &format!("{}/knowledge/{}", space_path(&space), knowledge_key(1)),
            Value::Null,
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(read, show_entry(&server, &space, &knowledge_key(1)).await);
    assert_eq!(read["name"], person_request["new_name"]);
    assert_eq!(read["summary"], person_request["new_summary"]);
    assert_eq!(read["content"], person_request["new_content"]);
    assert_eq!(read["version"], 1);
}

#[tokio::test]
async fn person_request_reject_requires_reason() {
    let (server, space) = knowledge_context().await;
    let person_request =
        create_person_request(&server, &space, "guide.md", "Summary", "Content").await;
    assert_usage(
        &server
            .run(&[
                "request",
                "reject",
                &request_key(1),
                "--space",
                &space,
                "--json",
                "--revision",
                "1",
            ])
            .await,
    );
    for mode in ["human", "json"] {
        for reason in ["", " "] {
            let output = server
                .run(&output_args(
                    mode,
                    &[
                        "request",
                        "reject",
                        &request_key(1),
                        "--space",
                        &space,
                        "--reason",
                        reason,
                        "--revision",
                        "1",
                    ],
                ))
                .await;
            assert_person_request_error(
                &server,
                &output,
                (
                    &space,
                    &request_key(1),
                    "reject",
                    json!({"revision":1,"reason": reason}),
                ),
                mode,
            )
            .await;
            assert_eq!(
                show_person_request(&server, &space, &request_key(1)).await,
                person_request
            );
        }
    }
    assert_eq!(
        knowledge_json(&server, &["list", "--space", &space]).await,
        json!([])
    );
}

#[tokio::test]
async fn person_request_reject_withdraws_own_person_request() {
    let (server, space) = knowledge_context().await;
    contributor(&server, &space).await;
    let reason = "Superseded\n\t\u{1b}[31m";
    for (index, mode) in ["human", "json"].into_iter().enumerate() {
        create_contributor_request(&server, &space).await;
        let key = request_key(index + 1);
        let output = server
            .run_as(
                SECOND_USERNAME,
                &output_args(
                    mode,
                    &[
                        "request",
                        "reject",
                        &key,
                        "--space",
                        &space,
                        "--reason",
                        reason,
                        "--revision",
                        "1",
                    ],
                ),
            )
            .await;
        assert_success(&output);
        assert!(output.stderr.is_empty());
        let person_request = show_person_request(&server, &space, &key).await;
        assert_eq!(person_request["status"], "rejected");
        assert_eq!(person_request["requested_by"], SECOND_USERNAME);
        assert_eq!(person_request["decided_by"], SECOND_USERNAME);
        assert!(
            person_request["decided_at"]
                .as_str()
                .unwrap()
                .ends_with('Z')
        );
        assert_eq!(person_request["reject_reason"], reason);
        if mode == "json" {
            assert_eq!(body(&output), person_request);
        } else {
            assert_person_request_fields(&output, &person_request, "guide.md");
        }
        assert_withdrawn_request(&server, &space, &key, &person_request).await;
    }
    assert_no_knowledge(&server, &space).await;
}

#[tokio::test]
async fn person_request_approve_fails_with_server_error_when_contributor_approves_own() {
    let (server, space) = knowledge_context().await;
    contributor(&server, &space).await;
    let created = server
        .run_as(
            SECOND_USERNAME,
            &[
                "request",
                "create",
                "guide.md",
                "--space",
                &space,
                "--summary",
                "Summary",
                "--content",
                "Content",
                "--json",
            ],
        )
        .await;
    assert_success(&created);
    let agent = server.agent_as("Writer", SECOND_USERNAME).await;
    let task = create_task(&server, &space, &agent, "Write guide").await;
    submit_agent_person_request(&server, &space, &agent, &task).await;
    for key in [request_key(1), request_key(2)] {
        for mode in ["human", "json"] {
            let output = server
                .run_as(
                    SECOND_USERNAME,
                    &output_args(
                        mode,
                        &[
                            "request",
                            "approve",
                            &key,
                            "--space",
                            &space,
                            "--revision",
                            "1",
                        ],
                    ),
                )
                .await;
            assert_person_request_error(
                &server,
                &output,
                (&space, &key, "approve", json!({"revision":1})),
                mode,
            )
            .await;
            assert_eq!(
                show_person_request(&server, &space, &key).await["status"],
                "pending"
            );
        }
    }
    assert_eq!(
        knowledge_json(&server, &["list", "--space", &space]).await,
        json!([])
    );
}
