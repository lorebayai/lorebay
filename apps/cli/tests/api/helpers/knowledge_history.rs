use crate::helpers::done_body;
use crate::helpers::{list_items, next_command, output_args};
use serde_json::{Value, json};

use super::{
    Server, assert_knowledge_error, assert_success, body, human_time, knowledge_key, run_list_hint,
    show_entry,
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
