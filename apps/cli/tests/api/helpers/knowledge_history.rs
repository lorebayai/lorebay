use crate::helpers::done_body;
use crate::helpers::{list_items, next_command, output_args};
use reqwest::Url;
use serde_json::{Value, json};

use super::{
    SECOND_USERNAME, Server, assert_knowledge_error, assert_success, assert_usage, body,
    human_time, knowledge_key, run_list_hint, show_entry, without_health_fields,
};

pub async fn knowledge_json(server: &Server, arguments: &[&str]) -> Value {
    let mut arguments = [vec!["knowledge"], arguments.to_vec()].concat();
    let version;
    if matches!(arguments[1], "edit" | "remove") && !arguments.contains(&"--version") {
        let index = arguments
            .iter()
            .position(|argument| *argument == "--space")
            .unwrap();
        version =
            show_entry(server, arguments[index + 1], arguments[2]).await["version"].to_string();
        arguments.extend(["--version", &version]);
    }
    arguments.extend(["--json"]);
    let output = server.run(&arguments).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    if matches!(arguments[1], "list" | "history") {
        json!(list_items(&output))
    } else if matches!(
        arguments[1],
        "create" | "edit" | "remove" | "restore" | "move"
    ) {
        done_body(&output)
    } else {
        body(&output)
    }
}

pub async fn read_entry_version(server: &Server, space: &str, entry: &str, version: i64) -> Value {
    knowledge_json(
        server,
        &[
            "show",
            entry,
            "--space",
            space,
            "--version",
            &version.to_string(),
        ],
    )
    .await
}

pub async fn assert_history_pages(server: &Server, space: &str, entry: &str, versions: &[Value]) {
    let expected = expected_history_items(versions);
    for mode in ["human", "json"] {
        let mut output = server
            .run(&output_args(
                mode,
                &["knowledge", "history", entry, "--space", space],
            ))
            .await;
        for (index, chunk) in expected.chunks(25).enumerate() {
            assert_success(&output);
            if mode == "json" {
                assert_eq!(list_items(&output), chunk);
            } else {
                assert_eq!(
                    String::from_utf8_lossy(&output.stdout),
                    expected_history_text(chunk)
                );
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
            assert_eq!(hint.is_none(), index + 1 == expected.len().div_ceil(25));
            if let Some(hint) = hint {
                assert!(hint.starts_with("lorebay knowledge history "));
                assert!(hint.contains(" --space 'team/"));
                assert!(hint.contains(" --after '"));
                assert_eq!(hint.ends_with(" --json"), mode == "json");
                output = run_list_hint(server, &hint).await;
            }
        }
    }
}

fn expected_history_items(versions: &[Value]) -> Vec<Value> {
    versions
        .iter()
        .enumerate()
        .rev()
        .map(|(index, version)| {
            let mut item = json!({
                "version": version["version"],
                "kind": version["kind"],
                "rule": version["rule"],
                "provenance": version["provenance"],
                "request_key": null,
                "not_me": null,
            });
            if let Some(previous) = index.checked_sub(1).map(|prev| &versions[prev]) {
                if previous["path"] != version["path"] {
                    item["previous_path"] = previous["path"].clone();
                } else if previous["name"] != version["name"] {
                    item["previous_name"] = previous["name"].clone();
                }
            }
            item
        })
        .collect()
}

fn expected_history_text(chunk: &[Value]) -> String {
    let mut text = "Version\tKind\tWritten by\tApproved by\tAt\tRequest\tChange\n".to_owned();
    for row in chunk {
        let provenance = &row["provenance"];
        let mut parts = Vec::new();
        if let Some(line) = provenance["put_back"]["line"].as_str() {
            parts.push(line.to_owned());
        }
        if let Some(path) = row["previous_path"].as_str() {
            parts.push(format!("Moved from {path}"));
        }
        if let Some(name) = row["previous_name"].as_str() {
            parts.push(format!("Title was {name}"));
        }
        let at = provenance["put_back"]["at"]
            .as_str()
            .map_or(&provenance["at"], |_| &provenance["put_back"]["at"]);
        text.push_str(&format!(
            "{}\t{}\t{}\t\t{}\t\t{}\n",
            row["version"],
            row["kind"].as_str().unwrap(),
            provenance["written_by"]["person"]["name"].as_str().unwrap(),
            human_time(at),
            parts.join(" · "),
        ));
    }
    text
}

pub async fn assert_history_errors(server: &Server, space: &str) {
    for mode in ["human", "json"] {
        for (mut arguments, code) in [
            (
                vec![
                    "knowledge",
                    "show",
                    &knowledge_key(1),
                    "--space",
                    space,
                    "--version",
                    "99",
                ],
                "not_found.generic",
            ),
            (
                vec![
                    "knowledge",
                    "show",
                    &knowledge_key(1),
                    "--space",
                    space,
                    "--version",
                    "-1",
                ],
                "not_found.generic",
            ),
            (
                vec!["knowledge", "history", "missing.md", "--space", space],
                "not_found.generic",
            ),
            (
                vec![
                    "knowledge",
                    "history",
                    &knowledge_key(1),
                    "--space",
                    space,
                    "--after",
                    "invalid",
                ],
                "validation.failed",
            ),
        ] {
            arguments.extend(output_args(mode, &[]));
            assert_knowledge_error(&server.run(&arguments).await, mode, code);
        }
    }
}

pub async fn assert_rollback_refusals(server: &Server, space: &str, deleted: &Value) {
    for mode in ["human", "json"] {
        for version in ["3", "99", "0", "-1"] {
            let output = server
                .run(&output_args(
                    mode,
                    &[
                        "knowledge",
                        "restore",
                        &knowledge_key(1),
                        "--space",
                        space,
                        "--version",
                        version,
                    ],
                ))
                .await;
            assert_knowledge_error(&output, mode, "validation.failed");
            assert_eq!(&show_entry(server, space, &knowledge_key(1)).await, deleted);
        }
    }
}

pub async fn assert_viewer_reads_history(server: &Server, space: &str, original: &Value) {
    assert_success(
        &server
            .run(&[
                "member",
                "change",
                SECOND_USERNAME,
                "--space",
                space,
                "--role",
                "viewer",
                "--yes",
            ])
            .await,
    );
    for arguments in [
        vec!["knowledge", "history", &knowledge_key(1), "--space", space],
        vec![
            "knowledge",
            "show",
            &knowledge_key(1),
            "--space",
            space,
            "--version",
            "1",
        ],
    ] {
        let mut arguments = arguments;
        arguments.extend(["--json"]);
        let output = server.run_as(SECOND_USERNAME, &arguments).await;
        assert_success(&output);
        assert!(output.stderr.is_empty());
        match arguments[1] {
            "show" => assert_eq!(&body(&output), original),
            "history" => {
                assert_eq!(list_items(&output).len(), 1);
                assert_eq!(list_items(&output)[0]["version"], 1);
            }
            _ => panic!("Unexpected retained read"),
        }
    }
}

pub async fn assert_version_usage(server: &mut Server, space: &str) {
    server.stop();
    for version in ["old", "1.5", "9223372036854775808"] {
        for args in [
            vec![
                "knowledge",
                "restore",
                &knowledge_key(1),
                "--space",
                space,
                "--version",
                version,
                "--json",
            ],
            vec![
                "knowledge",
                "show",
                &knowledge_key(1),
                "--space",
                space,
                "--version",
                version,
                "--json",
            ],
        ] {
            assert_usage(&server.run(&args).await);
        }
    }
}

pub async fn assert_key_history(server: &Server, space: &str) {
    for number in 2..=8 {
        let key = knowledge_key(number);
        let entry = key.as_str();
        let original = show_entry(server, space, entry).await;
        assert_eq!(
            read_entry_version(server, space, entry, 1).await,
            without_health_fields(original)
        );
        let history = knowledge_json(server, &["history", entry, "--space", space]).await;
        assert_eq!(history.as_array().unwrap().len(), 1);
        assert_eq!(history[0]["version"], 1);
    }
    let restored = knowledge_json(
        server,
        &[
            "restore",
            &knowledge_key(3),
            "--space",
            space,
            "--version",
            "1",
        ],
    )
    .await;
    assert_eq!(restored["version"], 2);
    assert_eq!(restored["content"], "Named content");
    assert_eq!(
        without_health_fields(show_entry(server, space, &knowledge_key(3)).await),
        restored
    );
}

pub fn assert_rollback_content(restored: &Value, original: &Value, name: &str, version: i64) {
    assert_eq!(restored["path"], original["path"]);
    assert_eq!(restored["name"], name);
    assert_eq!(restored["key"], original["key"]);
    assert_eq!(restored["version"], version);
    assert_eq!(restored["kind"], "content");
    assert_eq!(restored["content"], original["content"]);
    assert_eq!(restored["summary"], original["summary"]);
    let (restored, original) = (&restored["provenance"], &original["provenance"]);
    assert_eq!(restored["written_by"], original["written_by"]);
    assert_eq!(restored["at"], original["at"]);
    assert!(restored["put_back"]["at"].as_str().unwrap() >= original["at"].as_str().unwrap());
}

pub async fn assert_changed_history(server: &Server, space: &str, mut versions: Vec<Value>) {
    let version = versions.last().unwrap()["version"].as_i64().unwrap();
    let changed = server
        .run(&[
            "knowledge",
            "edit",
            &knowledge_key(1),
            "--space",
            space,
            "--summary",
            "Human",
            "--content",
            "# Human\n\tcontent",
            "--version",
            &version.to_string(),
        ])
        .await;
    assert_success(&changed);
    assert!(
        String::from_utf8(changed.stdout)
            .unwrap()
            .contains("Content: # Human\n\tcontent\n")
    );
    let latest = show_entry(server, space, &knowledge_key(1)).await;
    assert_eq!(latest["version"], version + 1);
    versions.push(latest);
    for version in version + 1..26 {
        let next = knowledge_json(
            server,
            &[
                "edit",
                &knowledge_key(1),
                "--space",
                space,
                "--version",
                &version.to_string(),
                "--summary",
                &format!("History {version}"),
            ],
        )
        .await;
        versions.push(next);
    }
    assert_history_pages(server, space, &knowledge_key(1), &versions).await;
}

pub async fn assert_key_deletion(server: &Server, space: &str) {
    assert_success(
        &server
            .run(&[
                "knowledge",
                "remove",
                &knowledge_key(3),
                "--space",
                space,
                "--yes",
                "--version",
                "2",
            ])
            .await,
    );
    assert_eq!(
        show_entry(server, space, &knowledge_key(3)).await["kind"],
        "deletion"
    );
}

pub async fn assert_prior_knowledge_version(
    server: &Server,
    space: &str,
    original: Value,
    changed: Value,
) {
    let key = knowledge_key(1);
    let prior = server
        .run(&[
            "knowledge",
            "show",
            &key,
            "--space",
            space,
            "--version",
            "1",
        ])
        .await;
    assert_success(&prior);
    assert!(prior.stderr.is_empty());
    let mut address = Url::parse(&format!("{}/team/{space}/knowledge", server.url)).unwrap();
    let path = original["path"].as_str().unwrap();
    address.path_segments_mut().unwrap().extend(path.split('/'));
    address.set_query(Some("r=1"));
    let args = ["knowledge", "show", address.as_str()];
    let linked = server.run(&args).await;
    assert_success(&linked);
    assert_eq!(linked.stdout, prior.stdout);
    let mut conflict = args.to_vec();
    conflict.extend(["--version", "2", "--json"]);
    let refused = server.run(&conflict).await;
    assert_usage(&refused);
    assert_eq!(
        serde_json::from_slice::<Value>(&refused.stderr).unwrap()["detail"],
        "The link names version 1, and --version names 2."
    );
    let text = String::from_utf8(prior.stdout).unwrap();
    assert!(text.contains("Summary: Old\\n\\t\\u{1b}[31m\n"));
    assert!(text.contains("Content: # Old\n\t**raw**\\r\\u{1b}[31m\n"));
    assert!(!text.contains('\u{1b}'));
    let deleted = knowledge_json(server, &["remove", &key, "--space", space, "--yes"]).await;
    assert_eq!(deleted["version"], 3);
    assert_deleted_entry_versions(server, space, &key, &original, &deleted).await;
    assert_history_pages(server, space, &key, &[original, changed, deleted]).await;
    assert_history_errors(server, space).await;
}

async fn assert_deleted_entry_versions(
    server: &Server,
    space: &str,
    key: &str,
    original: &Value,
    deleted: &Value,
) {
    assert_eq!(read_entry_version(server, space, key, 3).await, *deleted);
    let mut expected_original = original.clone();
    expected_original["state"] = json!("removed");
    expected_original["short_link"] = Value::Null;
    expected_original["removed"] = deleted["removed"].clone();
    assert_eq!(
        read_entry_version(server, space, key, 1).await,
        expected_original
    );
    let prior_deleted = server
        .run(&["knowledge", "show", key, "--space", space, "--version", "1"])
        .await;
    assert_success(&prior_deleted);
    let prior_text = String::from_utf8(prior_deleted.stdout).unwrap();
    assert!(prior_text.contains("State: Removed\n"));
    assert!(prior_text.contains(&format!("Written by: {}\n", server.username)));
    assert_deletion_author(&prior_text, &server.username, deleted);

    let deletion = server
        .run(&["knowledge", "show", key, "--space", space, "--version", "3"])
        .await;
    assert_success(&deletion);
    let text = String::from_utf8(deletion.stdout).unwrap();
    assert!(text.contains("State: Removed\n"));
    assert!(text.contains("Kind: deletion\nSummary: \nContent: \n"));
    assert_deletion_author(&text, &server.username, deleted);
}

/// Shows version 3, the removal, of an entry that is back in the tree.
pub async fn assert_restored_removal_version(server: &Server, space: &str, deleted: &Value) {
    let key = knowledge_key(1);
    let output = server
        .run(&[
            "knowledge",
            "show",
            &key,
            "--space",
            space,
            "--version",
            "3",
        ])
        .await;
    assert_success(&output);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("State: in_force\n"));
    assert!(text.contains("Kind: deletion\n"));
    assert!(text.contains(&format!("Written by: {}\n", server.username)));
    let time = human_time(&deleted["provenance"]["at"]);
    assert!(text.contains(&format!("At: {time}\n")));
    assert!(!text.contains("Removed"));
}

fn assert_deletion_author(text: &str, username: &str, deleted: &Value) {
    let time = human_time(&deleted["provenance"]["at"]);
    assert!(text.contains(&format!("Removed by: {username}\nRemoved at: {time}\n")));
}
