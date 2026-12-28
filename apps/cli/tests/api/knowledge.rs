use crate::helpers::done_body;
use std::fs;
use std::process::Output;

use serde_json::{Value, json};

use crate::helpers::{
    SECOND_USERNAME, Server, active_knowledge_space, assert_cancelled, assert_changed_history,
    assert_content_file_limits, assert_foreign_knowledge_id, assert_history_pages,
    assert_json_error, assert_key_deletion, assert_key_history, assert_knowledge_error,
    assert_knowledge_prefix_pages, assert_other_content_sources, assert_prior_knowledge_version,
    assert_restored_removal_version, assert_rollback_content, assert_rollback_refusals,
    assert_single_knowledge_entry, assert_success, assert_usage, assert_version_usage,
    assert_viewer_reads_history, assert_viewer_reads_knowledge, body, confirm_deletion,
    content_input, create, create_entry, knowledge_context, knowledge_json, knowledge_key,
    list_items, next_command, output_args, pages, piped_yes, read_entry_version, request_key,
    rollback_second_version, run_in_home, run_list_hint, save_agent_credentials, show_entry,
    space_path, team, while_waiting, without_health_fields,
};
use crate::network::{Proxy, assert_rule_continuation};
use reqwest::Method;

#[tokio::test]
async fn knowledge_write_then_show_prints_content() {
    let settings = json!({"release": {"personal_spaces": true}});
    let server = Server::signed_in_with(settings).await;
    let space = create(&server, "Team").await;
    let content = "# Guide\n\t**source**\r\n\u{1b}[31m\u{7}\u{200f}";
    let summary = "Summary\n\t\u{1b}[31m\u{200f}";
    let entry = create_entry(&server, &space, "guide.md", summary, content).await;
    assert_eq!(entry["key"], knowledge_key(1));
    assert_eq!(entry["version"], 1);
    assert_eq!(entry["kind"], "content");
    assert_eq!(entry["summary"], summary);
    assert_eq!(entry["content"], content);
    let provenance = &entry["provenance"];
    assert_eq!(provenance["written_by"]["person"]["name"], server.username);
    assert!(provenance["at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(
        without_health_fields(show_entry(&server, &space, entry["id"].as_str().unwrap()).await),
        entry
    );
    let shown = server
        .run(&["knowledge", "show", &knowledge_key(1), "--space", &space])
        .await;
    assert_success(&shown);
    assert!(shown.stderr.is_empty());
    let text = String::from_utf8(shown.stdout).unwrap();
    assert!(text.contains("Summary: Summary\\n\\t\\u{1b}[31m\\u{200f}\n"));
    assert!(text.contains("Content: # Guide\n\t**source**\\r\n\\u{1b}[31m\\u{7}\\u{200f}\n"));
    assert!(!text.contains(['\u{1b}', '\r', '\u{7}', '\u{200f}', '\0']));
    let created = server
        .run(&[
            "knowledge",
            "write",
            "second.md",
            "--space",
            &space,
            "--summary",
            "Second",
            "--content",
            "# Source\n\ttext",
        ])
        .await;
    assert_success(&created);
    assert!(
        String::from_utf8(created.stdout)
            .unwrap()
            .contains("Content: # Source\n\ttext\n")
    );
    assert_foreign_knowledge_id(&server, &space).await;
}

#[tokio::test]
async fn knowledge_edit_adds_version_shown_in_history() {
    let (server, space) = knowledge_context().await;
    let original = create_entry(&server, &space, "guide.md", "Original", "Old content").await;
    let mut versions = vec![original];
    let key = knowledge_key(1);
    let bearer = format!("Bearer {}", "abcdefghijklmnop");
    for (mode, option, value, version, summary, content) in [
        (
            "human",
            "--content",
            "password=secret12",
            2,
            "Original",
            "password=[secret removed by Lorebay]",
        ),
        (
            "json",
            "--summary",
            bearer.as_str(),
            3,
            "Bearer [secret removed by Lorebay]",
            "password=[secret removed by Lorebay]",
        ),
    ] {
        let expected_version = (version - 1).to_string();
        let command = [
            "knowledge",
            "edit",
            &key,
            "--space",
            &space,
            option,
            value,
            "--version",
            &expected_version,
        ];
        let output = server.run(&output_args(mode, &command)).await;
        assert_success(&output);
        assert!(!String::from_utf8_lossy(&output.stdout).contains("secret12"));
        let latest = show_entry(&server, &space, &key).await;
        if mode == "json" {
            let mut changed = done_body(&output);
            assert_eq!(
                changed.as_object_mut().unwrap().remove("removed_text"),
                Some(json!(["1 secret removed from guide.md; rotate it."]))
            );
            assert_eq!(changed, without_health_fields(latest.clone()));
            assert!(output.stderr.is_empty());
        } else {
            assert_eq!(
                String::from_utf8_lossy(&output.stderr),
                "1 secret removed from guide.md; rotate it.\n"
            );
        }
        assert_eq!(latest["version"], version);
        assert_eq!(latest["summary"], summary);
        assert_eq!(latest["content"], content);
        versions.push(latest);
    }
    assert_rule_marks(&server, &space, &key, &mut versions).await;
    assert_changed_history(&server, &space, versions).await;
}

async fn assert_rule_marks(server: &Server, space: &str, key: &str, versions: &mut Vec<Value>) {
    let reference = format!("team/{space}#{key}");
    let marked = knowledge_json(
        server,
        &["rule", &reference, "--version", "3", "--rule", "true"],
    )
    .await;
    assert_eq!(marked["outcome"], "done");
    assert_eq!(marked["rule"], true);
    assert_rule_listing(server, space, key, true).await;
    assert_eq!(
        marked["effect"],
        "every agent reads this at session start · Rules limit 0% → 1%"
    );
    versions.push(show_entry(server, space, key).await);
    let output = server
        .run(&[
            "knowledge",
            "rule",
            &reference,
            "--version",
            "4",
            "--rule",
            "false",
        ])
        .await;
    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("Rules limit 1% → 0%"));
    let latest = show_entry(server, space, key).await;
    assert_eq!(latest["rule"], false);
    assert_rule_listing(server, space, key, false).await;
    assert_contributor_and_viewer_rule(server, space, &reference).await;
    versions.push(latest);
}

async fn assert_contributor_and_viewer_rule(server: &Server, space: &str, reference: &str) {
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let add = [
        "member",
        "add",
        SECOND_USERNAME,
        "--space",
        space,
        "--role",
        "contributor",
    ];
    assert_success(&server.run(&add).await);
    let base = [
        "knowledge",
        "rule",
        reference,
        "--version",
        "5",
        "--rule",
        "true",
    ];
    let human = server.run_as(SECOND_USERNAME, &base).await;
    assert_success(&human);
    let stdout = String::from_utf8_lossy(&human.stdout);
    assert!(stdout.contains("Key: R-1\n"));
    assert!(stdout.contains("Rule change: true\n"));
    assert!(stdout.contains("Proposed rule: true\n"));

    let json_args = [
        base[0], base[1], base[2], base[3], base[4], base[5], base[6], "--json",
    ];
    let json_out = server.run_as(SECOND_USERNAME, &json_args).await;
    assert_success(&json_out);
    let submitted = done_body(&json_out);
    assert_eq!(
        submitted["requests"][0]["proposals"][0]["rule_change"],
        true
    );
    assert_eq!(submitted["requests"][0]["proposals"][0]["new_rule"], true);
    assert_eq!(
        show_entry(server, space, &knowledge_key(1)).await["rule"],
        false
    );
    assert_viewer_rule_refusal(server, space, reference).await;
}

async fn assert_viewer_rule_refusal(server: &Server, space: &str, reference: &str) {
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
    let viewer = server
        .run_as(
            SECOND_USERNAME,
            &[
                "knowledge",
                "rule",
                reference,
                "--version",
                "4",
                "--rule",
                "true",
                "--json",
            ],
        )
        .await;
    assert_knowledge_error(&viewer, "json", "access.role_not_allowed");
}

async fn assert_rule_listing(server: &Server, space: &str, key: &str, marked: bool) {
    let args = ["knowledge", "rules", "--space", space];
    let output = server.run(&args).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Agents read these first. Lorebay can't force an agent to follow them."));
    assert!(text.contains("Path\tName\tKey\tShare"));
    let mut json_args = args.to_vec();
    json_args.push("--json");
    let output = server.run(&json_args).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let rows = list_items(&output);
    assert_eq!(rows.len(), if marked { 2 } else { 1 });
    let metadata = &rows[usize::from(marked)];
    assert_eq!(metadata["usage"]["count"], u64::from(marked));
    assert_eq!(metadata["usage"]["share"], u64::from(marked));
    if marked {
        assert_eq!(rows[0]["key"], key);
        assert_eq!(rows[0]["share"], 1);
        assert!(text.starts_with("1 Rule · 1%"));
    } else {
        assert!(text.starts_with("0 Rules · 0%"));
    }
}

#[tokio::test]
async fn knowledge_move_changes_path_and_keeps_field_edits_separate() {
    let (server, space) = knowledge_context().await;
    let entry = create_entry(
        &server,
        &space,
        "guides/old ?#&%+name.md",
        "Guide",
        "Keep content",
    )
    .await;
    let name = "guides/new ?#&%+name-\u{00e9}.md";
    assert_knowledge_move_conflicts(&server, &space, &entry, name).await;
    let moved = knowledge_json(
        &server,
        &["move", &knowledge_key(1), "--space", &space, "--to", name],
    )
    .await;
    assert_eq!(moved["version"], 2);
    assert_eq!(moved["path"], name);
    assert_eq!(moved["name"], "New ?#&%+name é.md");
    for field in ["id", "key", "summary", "content"] {
        assert_eq!(moved[field], entry[field]);
    }
    assert_eq!(
        without_health_fields(show_entry(&server, &space, name).await),
        moved
    );
    let renamed = server
        .run(&[
            "knowledge",
            "edit",
            &knowledge_key(1),
            "--space",
            &space,
            "--name",
            "Team guide",
            "--summary",
            "Moved summary",
            "--version",
            "2",
            "--json",
        ])
        .await;
    assert_success(&renamed);
    let moved = done_body(&renamed);
    assert_eq!(moved["id"], entry["id"]);
    assert_eq!(moved["key"], entry["key"]);
    assert_eq!(moved["path"], name);
    assert_eq!(moved["name"], "Team guide");
    assert_eq!(moved["version"], 3);
    assert_eq!(moved["summary"], "Moved summary");
    assert_eq!(moved["content"], entry["content"]);
    assert_eq!(
        without_health_fields(show_entry(&server, &space, name).await),
        moved
    );
}

async fn assert_knowledge_move_conflicts(server: &Server, space: &str, entry: &Value, path: &str) {
    let key = knowledge_key(1);
    let base = [
        "knowledge",
        "move",
        &key,
        "--space",
        space,
        "--to",
        path,
        "--json",
    ];
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let member = [
        "member",
        "add",
        SECOND_USERNAME,
        "--space",
        space,
        "--role",
        "viewer",
    ];
    assert_success(&server.run(&member).await);
    assert_knowledge_error(
        &server.run_as(SECOND_USERNAME, &base).await,
        "json",
        "access.role_not_allowed",
    );
    create_entry(server, space, "taken.md", "Taken", "Keep").await;
    let mut taken = base;
    taken[6] = "taken.md";
    assert_knowledge_error(&server.run(&taken).await, "json", "knowledge.path_taken");
    assert_eq!(
        without_health_fields(show_entry(server, space, &key).await),
        *entry
    );
}

#[tokio::test]
async fn knowledge_list_prints_entries_and_prefixes() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    for name in ["a.md", "Deploy/a.md", "deploy/nested/b.md", "z.md"] {
        create_entry(server, &space, name, "Summary\n\t\u{1b}[31m", "Content").await;
    }
    for number in 0..24 {
        for name in [
            format!("b{number:02}.md"),
            format!("Deploy/b{number:02}.md"),
        ] {
            create_entry(server, &space, &name, "Summary\n\t\u{1b}[31m", "Content").await;
        }
    }
    let mut names = vec!["a.md".to_owned()];
    names.extend((0..24).map(|number| format!("b{number:02}.md")));
    names.extend(["Deploy/".to_owned(), "z.md".to_owned()]);
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let items = pages(
        server,
        &["knowledge", "list", "--space", &space],
        "path",
        &names,
    )
    .await;
    assert_eq!(items.len(), 27);
    let prefix = items.iter().find(|item| item["path"] == "Deploy/").unwrap();
    let identity = active_knowledge_space(server, &space).await;
    assert_eq!(
        *prefix,
        json!({"path":"Deploy/","name":"Deploy","short_link":null,"space":identity})
    );
    let entry = items.iter().find(|item| item["path"] == "a.md").unwrap();
    assert_eq!(entry["key"], knowledge_key(1));
    assert_eq!(entry["summary"], "Summary\n\t\u{1b}[31m");
    assert_knowledge_prefix_pages(server, &space, &identity).await;
    assert_rule_continuation(&proxy, &space, &[knowledge_key(1), knowledge_key(4)]).await;
}

#[tokio::test]
async fn knowledge_remove_cancels_without_yes() {
    let (server, space) = knowledge_context().await;
    for mode in ["human", "json"] {
        let entry = create_entry(&server, &space, mode, "Keep until confirmed", "Content").await;
        for output in [
            server
                .run(&output_args(
                    mode,
                    &[
                        "knowledge",
                        "remove",
                        entry["key"].as_str().unwrap(),
                        "--space",
                        &space,
                        "--version",
                        "1",
                    ],
                ))
                .await,
            piped_yes(
                &server,
                &output_args(
                    mode,
                    &[
                        "knowledge",
                        "remove",
                        entry["key"].as_str().unwrap(),
                        "--space",
                        &space,
                        "--version",
                        "1",
                    ],
                ),
            )
            .await,
        ] {
            assert_cancelled(&output, mode);
            assert_eq!(
                without_health_fields(
                    show_entry(&server, &space, entry["key"].as_str().unwrap()).await
                ),
                entry
            );
        }
        confirm_deletion(&server, &space, mode, &entry).await;
    }
}

#[tokio::test]
async fn contributor_knowledge_writes_open_proposals_and_viewer_is_refused() {
    let (server, space) = knowledge_context().await;
    let entry = create_entry(&server, &space, "guide.md", "Summary", "Content").await;
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                &space,
                "--role",
                "contributor",
            ])
            .await,
    );
    let key = knowledge_key(1);
    let mut edit_json_key = None;
    for (index, mode) in ["human", "json"].into_iter().enumerate() {
        if let Some(found) =
            run_contributor_knowledge_commands(&server, &space, &key, index, mode).await
        {
            edit_json_key = Some(found);
        }
    }
    let waiting = while_waiting(&entry);
    assert_eq!(
        without_health_fields(show_entry(&server, &space, &key).await),
        waiting
    );
    assert_single_knowledge_entry(&server, &space).await;
    assert_viewer_reads_knowledge(&server, &space, &waiting).await;
    assert_viewer_blocked_and_approve(&server, &space, &key, edit_json_key.as_deref().unwrap())
        .await;
}

async fn assert_viewer_blocked_and_approve(
    server: &Server,
    space: &str,
    key: &str,
    request_key: &str,
) {
    let blocked = server
        .run_as(
            SECOND_USERNAME,
            &[
                "knowledge",
                "write",
                "viewer-blocked.md",
                "--space",
                space,
                "--summary",
                "Blocked",
                "--content",
                "Blocked",
                "--json",
            ],
        )
        .await;
    assert_knowledge_error(&blocked, "json", "access.role_not_allowed");
    assert_success(
        &server
            .run(&["request", "show", request_key, "--space", space])
            .await,
    );
    let approve = server
        .run(&["request", "approve", request_key, "--space", space])
        .await;
    assert_success(&approve);
    let updated = show_entry(server, space, key).await;
    assert_eq!(updated["version"], 2);
    assert_eq!(updated["content"], "password=[secret removed by Lorebay]");
}

async fn run_contributor_knowledge_commands(
    server: &Server,
    space: &str,
    key: &str,
    index: usize,
    mode: &str,
) -> Option<String> {
    let write_path = format!("new-{mode}.md");
    let move_path = format!("moved-{mode}.md");
    let mut edit_json_key = None;
    for (step, (base_args, action, has_secret)) in
        contributor_knowledge_commands(space, key, &write_path, &move_path)
            .into_iter()
            .enumerate()
    {
        let args = output_args(mode, &base_args);
        let output = server.run_as(SECOND_USERNAME, &args).await;
        let expected_key = format!("R-{}", index * 5 + step + 1);
        assert_contributor_cli_proposal(&output, mode, &expected_key, action, has_secret);
        if mode == "json" && has_secret {
            edit_json_key = Some(expected_key);
        }
    }
    edit_json_key
}

fn contributor_knowledge_commands<'a>(
    space: &'a str,
    key: &'a str,
    write_path: &'a str,
    move_path: &'a str,
) -> [(Vec<&'a str>, &'a str, bool); 5] {
    let mut write_args = vec!["knowledge", "write", write_path, "--space", space];
    write_args.extend(["--summary", "New", "--content", "New"]);
    let mut edit_args = vec!["knowledge", "edit", key, "--space", space];
    edit_args.extend(["--content", "password=secret12", "--version", "1"]);
    let mut move_args = vec!["knowledge", "move", key, "--space", space];
    move_args.extend(["--to", move_path]);
    let mut restore_args = vec!["knowledge", "restore", key, "--space", space];
    restore_args.extend(["--version", "1"]);
    let mut remove_args = vec!["knowledge", "remove", key, "--space", space];
    remove_args.extend(["--yes", "--version", "1"]);
    [
        (write_args, "create", false),
        (edit_args, "change", true),
        (move_args, "change", false),
        (restore_args, "change", false),
        (remove_args, "delete", false),
    ]
}

fn assert_contributor_cli_proposal(
    output: &Output,
    mode: &str,
    expected_key: &str,
    action: &str,
    has_secret: bool,
) {
    assert_success(output);
    if mode == "json" {
        assert!(output.stderr.is_empty());
        let body = done_body(output);
        assert_eq!(body["requests"].as_array().map(Vec::len), Some(1));
        let request = &body["requests"][0];
        assert_eq!(request["key"], expected_key);
        assert_eq!(request["status"], "pending");
        assert_eq!(request["proposals"][0]["action"], action);
        assert!(request["proposals"][0]["rationale"].is_null());
        if has_secret {
            assert_eq!(
                request["removed"],
                json!([format!(
                    "1 secret removed from {expected_key}'s proposal; rotate it."
                )])
            );
        }
        return;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(&format!("Key: {expected_key}\n")));
    assert!(stdout.contains("Status: pending\n"));
    assert!(stdout.contains("Proposal: "));
    assert!(stdout.contains("Hash: "));
    if has_secret {
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("1 secret removed from {expected_key}'s proposal; rotate it.\n")
        );
    } else {
        assert!(output.stderr.is_empty());
    }
}

#[tokio::test]
async fn knowledge_write_reads_content_from_file() {
    let (server, space) = knowledge_context().await;
    let path = server.directory.path().join("content.md");
    let content = format!("\u{feff}{}", "# Guide\r\n\t\u{00e9} text\n".repeat(2_500));
    assert!(content.chars().count() > 40_000);
    fs::write(&path, content.as_bytes()).unwrap();
    let output = server
        .run(&[
            "knowledge",
            "write",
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
    assert_eq!(body(&output)["content"], content);
    assert_eq!(
        show_entry(&server, &space, &knowledge_key(1)).await["content"],
        content
    );
    assert_content_file_limits(&server, &space, &path).await;
    fs::write(&path, [0xff, 0xfe]).unwrap();
    for path in [
        path,
        server.directory.path().join("missing.md"),
        server.directory.path().to_path_buf(),
    ] {
        let output = server
            .run(&[
                "knowledge",
                "write",
                "invalid.md",
                "--space",
                &space,
                "--summary",
                "Invalid",
                "--content-file",
                path.to_str().unwrap(),
                "--json",
            ])
            .await;
        assert_usage(&output);
    }
}

#[tokio::test]
async fn knowledge_edit_reads_content_from_standard_input() {
    let (server, space) = knowledge_context().await;
    create_entry(&server, &space, "guide.md", "Keep summary", "Old").await;
    let content = "# Input\r\n\t\u{00e9} unchanged\n".repeat(2_000);
    let output = content_input(
        &server,
        &[
            "knowledge",
            "edit",
            &knowledge_key(1),
            "--space",
            &space,
            "--content-file",
            "-",
            "--json",
            "--version",
            "1",
        ],
        content.as_bytes(),
    )
    .await;
    assert_success(&output);
    let latest = show_entry(&server, &space, &knowledge_key(1)).await;
    assert_eq!(done_body(&output), without_health_fields(latest.clone()));
    assert_eq!(latest["content"], content);
    assert_eq!(latest["summary"], "Keep summary");
    assert_eq!(latest["version"], 2);
    let invalid = content_input(
        &server,
        &[
            "knowledge",
            "edit",
            &knowledge_key(1),
            "--space",
            &space,
            "--content-file",
            "-",
            "--json",
            "--version",
            "1",
        ],
        &[0xff],
    )
    .await;
    assert_usage(&invalid);
    assert_eq!(show_entry(&server, &space, &knowledge_key(1)).await, latest);
    assert_other_content_sources(&server, &space).await;
}

#[tokio::test]
async fn knowledge_write_fails_with_usage_error_when_content_and_file_are_both_given() {
    let (mut server, space) = knowledge_context().await;
    server.stop();
    for mut arguments in [
        vec![
            "knowledge",
            "write",
            "guide.md",
            "--space",
            &space,
            "--summary",
            "Guide",
            "--content",
            "Text",
            "--content-file",
            "-",
        ],
        vec![
            "knowledge",
            "edit",
            &knowledge_key(1),
            "--space",
            &space,
            "--content",
            "Text",
            "--content-file",
            "-",
            "--version",
            "1",
        ],
        vec![
            "knowledge",
            "write",
            "guide.md",
            "--space",
            &space,
            "--summary",
            "Guide",
        ],
        vec![
            "knowledge",
            "edit",
            &knowledge_key(1),
            "--space",
            &space,
            "--version",
            "1",
        ],
    ] {
        arguments.extend(["--json"]);
        assert_usage(&server.run(&arguments).await);
    }
}

#[tokio::test]
async fn knowledge_show_reads_key_form_as_key() {
    let key_1 = knowledge_key(1);
    let key_2 = knowledge_key(2);
    let (server, space) = knowledge_context().await;
    let first = create_entry(&server, &space, "guide.md", "First", "First content").await;
    let second = create_entry(&server, &space, "K-1_", "Key-shaped name", "Second content").await;
    assert_eq!(
        without_health_fields(show_entry(&server, &space, &key_1).await),
        first
    );
    assert_eq!(
        without_health_fields(show_entry(&server, &space, &key_2).await),
        second
    );
    assert_eq!(
        without_health_fields(show_entry(&server, &space, second["id"].as_str().unwrap()).await),
        second
    );
    assert_key_shaped_names(&server, &space).await;
    assert_key_history(&server, &space).await;
    let changed = server
        .run(&[
            "knowledge",
            "edit",
            &key_2,
            "--space",
            &space,
            "--summary",
            "Updated",
            "--json",
            "--version",
            "1",
        ])
        .await;
    assert_success(&changed);
    assert_eq!(
        without_health_fields(show_entry(&server, &space, &key_1).await),
        first
    );
    assert_eq!(
        show_entry(&server, &space, &key_2).await["summary"],
        "Updated"
    );
    assert_key_deletion(&server, &space).await;
}

async fn assert_key_shaped_names(server: &Server, space: &str) {
    for name in [
        "K-01",
        "K-0",
        "K-+1",
        "K-1.md",
        "K-1a",
        "K-9223372036854775808",
        "folder/rules",
    ] {
        let entry = create_entry(server, space, name, "Name", "Named content").await;
        let key = entry["key"].as_str().unwrap_or_default();
        assert!(!key.is_empty());
        assert_eq!(
            without_health_fields(show_entry(server, space, key).await),
            entry
        );
    }
    assert_eq!(
        show_entry(server, space, "folder/rules").await["path"],
        "folder/rules"
    );
}

#[tokio::test]
async fn knowledge_show_prints_prior_version() {
    let key = knowledge_key(1);
    let (server, space) = knowledge_context().await;
    let name = "guides/'quoted' ?#&%+\u{00e9}.md";
    let original = create_entry(
        &server,
        &space,
        name,
        "Old\n\t\u{1b}[31m",
        "# Old\n\t**raw**\r\u{1b}[31m",
    )
    .await;
    let changed = knowledge_json(
        &server,
        &[
            "edit",
            &key,
            "--space",
            &space,
            "--summary",
            "New",
            "--content",
            "New content",
        ],
    )
    .await;
    assert_eq!(read_entry_version(&server, &space, &key, 1).await, original);
    assert_eq!(
        without_health_fields(show_entry(&server, &space, &key).await),
        changed
    );

    assert_prior_knowledge_version(&server, &space, original, changed).await;
}

#[tokio::test]
async fn knowledge_restore_restores_prior_content() {
    let (server, space) = knowledge_context().await;
    let content = "# First\n\ttext";
    let original = create_entry(&server, &space, "guide.md", "First summary", content).await;
    let name = "guides/renamed ?#&%+\u{00e9}.md";
    let changed = knowledge_json(
        &server,
        &[
            "edit",
            &knowledge_key(1),
            "--space",
            &space,
            "--name",
            name,
            "--summary",
            "Second summary",
            "--content",
            "# Second\n\ttext",
        ],
    )
    .await;
    let deleted = knowledge_json(
        &server,
        &["remove", &knowledge_key(1), "--space", &space, "--yes"],
    )
    .await;
    assert_rollback_refusals(&server, &space, &deleted).await;
    let restored = knowledge_json(
        &server,
        &[
            "restore",
            original["short_link"].as_str().unwrap(),
            "--version",
            "1",
        ],
    )
    .await;
    assert_rollback_content(&restored, &original, name, 4);
    assert_restored_removal_version(&server, &space, &deleted).await;
    assert_eq!(
        without_health_fields(show_entry(&server, &space, &knowledge_key(1)).await),
        restored
    );
    rollback_second_version(&server, &space).await;
    let latest = show_entry(&server, &space, &knowledge_key(1)).await;
    assert_rollback_content(&latest, &changed, name, 5);
    let found = knowledge_json(&server, &["list", "--space", &space]).await;
    let identity = active_knowledge_space(&server, &space).await;
    assert_eq!(
        found,
        json!([{"id":original["id"],"path":"guide.md", "name": name, "key": knowledge_key(1), "short_link": latest["short_link"], "summary": "Second summary", "space":identity}])
    );
    assert_history_pages(
        &server,
        &space,
        &knowledge_key(1),
        &[original, changed, deleted, restored, latest],
    )
    .await;
}

#[tokio::test]
async fn knowledge_restore_fails_with_server_error_when_caller_is_viewer() {
    let (mut server, space) = knowledge_context().await;
    let original = create_entry(&server, &space, "guide.md", "Summary", "Keep content").await;
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                &space,
                "--role",
                "viewer",
            ])
            .await,
    );
    for mode in ["human", "json"] {
        let output = server
            .run_as(
                SECOND_USERNAME,
                &output_args(
                    mode,
                    &[
                        "knowledge",
                        "restore",
                        &knowledge_key(1),
                        "--space",
                        &space,
                        "--version",
                        "1",
                    ],
                ),
            )
            .await;
        assert_knowledge_error(&output, mode, "access.role_not_allowed");
    }
    assert_eq!(
        without_health_fields(show_entry(&server, &space, &knowledge_key(1)).await),
        original
    );
    let history = knowledge_json(&server, &["history", &knowledge_key(1), "--space", &space]).await;
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert_eq!(history[0]["version"], 1);
    assert_viewer_reads_history(&server, &space, &original).await;
    assert_version_usage(&mut server, &space).await;
}

#[tokio::test]
async fn knowledge_reads_preserve_server_errors() {
    let (server, space) = knowledge_context().await;
    create_entry(&server, &space, "guide.md", "Summary", "Keep content").await;
    assert_reserved_knowledge_target(&server, &space).await;
    for mode in ["human", "json"] {
        for (mut arguments, code) in [
            (
                vec!["knowledge", "show", &knowledge_key(99), "--space", &space],
                "not_found.generic",
            ),
            (
                vec!["knowledge", "show", "missing ?&%+.md", "--space", &space],
                "not_found.generic",
            ),
            (
                vec![
                    "knowledge",
                    "show",
                    &knowledge_key(1),
                    "--space",
                    "team/missing ?&%+",
                ],
                "not_found.generic",
            ),
            (
                vec!["knowledge", "list", "--space", &space, "--after", "invalid"],
                "validation.failed",
            ),
            (
                vec![
                    "knowledge",
                    "write",
                    "guide.md",
                    "--space",
                    &space,
                    "--summary",
                    "Duplicate",
                    "--content",
                    "Duplicate",
                ],
                "knowledge.path_taken",
            ),
        ] {
            arguments.extend(output_args(mode, &[]));
            assert_knowledge_error(&server.run(&arguments).await, mode, code);
        }
    }
    assert_eq!(
        show_entry(&server, &space, &knowledge_key(1)).await["content"],
        "Keep content"
    );
}

async fn assert_reserved_knowledge_target(server: &Server, space: &str) {
    for mode in ["human", "json"] {
        for mut arguments in [
            vec!["knowledge", "show", "rules", "--space", space],
            vec![
                "knowledge",
                "move",
                "rules",
                "--space",
                space,
                "--to",
                "moved.md",
            ],
            vec![
                "knowledge",
                "restore",
                "rules",
                "--space",
                space,
                "--version",
                "1",
            ],
        ] {
            arguments.extend(output_args(mode, &[]));
            let output = server.run(&arguments).await;
            assert_eq!(output.status.code(), Some(4));
            assert!(output.stdout.is_empty());
            let detail = "It doesn't exist or you don't have access.";
            if mode == "json" {
                assert_eq!(
                    serde_json::from_slice::<Value>(&output.stderr).ok(),
                    Some(json!({"code":"not_found.generic","detail":detail,"exit_code":4}))
                );
            } else {
                assert_eq!(
                    String::from_utf8_lossy(&output.stderr),
                    format!("{detail}\n")
                );
            }
        }
    }
}

async fn seed_cli_proposals(server: &Server, space: &str, count: usize) {
    let creds = server.credentials();
    let token = creds["access_token"].as_str();
    let url = format!("{}/knowledge/propose", space_path(space));
    for idx in 0..count {
        let path = if idx == 0 {
            "guides/deploy.md".to_owned()
        } else {
            format!("notes/item-{idx:02}.md")
        };
        let summary = if idx == 0 {
            "Deploy\n\t\u{1b}[31m"
        } else {
            "Summary"
        };
        let _ = server
            .json(
                Method::POST,
                &url,
                json!({"proposals": [{"action": "create", "path": path, "summary": summary, "content": "Body"}]}),
                token,
            )
            .await;
    }
}

#[tokio::test]
async fn knowledge_proposals_prints_batch_and_folder_groups_and_json() {
    let (server, space) = knowledge_context().await;
    seed_cli_proposals(&server, &space, 26).await;
    let first = server
        .run(&["knowledge", "proposals", "--space", &space, "--json"])
        .await;
    assert_success(&first);
    assert_eq!(list_items(&first).len(), 26);
    let hint = next_command(&first).unwrap();
    let second = run_list_hint(&server, &hint).await;
    assert_success(&second);
    assert_eq!(list_items(&second).len(), 2);
    assert!(next_command(&second).is_none());
    let folder = server
        .run(&[
            "knowledge",
            "proposals",
            "--space",
            &space,
            "--by",
            "folder",
            "--folder",
            "guides",
        ])
        .await;
    assert_success(&folder);
    let human = String::from_utf8(folder.stdout).unwrap();
    assert!(human.contains("Guides (guides)") && human.contains("\\u{1b}[31m"));
    assert!(!human.contains('\u{1b}'));
    let batch = server
        .run(&[
            "knowledge",
            "proposals",
            "--space",
            &space,
            "--batch",
            &request_key(1),
            "--json",
        ])
        .await;
    assert_success(&batch);
    let proposal = &list_items(&batch)[0]["proposals"][0];
    let id = proposal["id"].as_str().unwrap();
    let hash = proposal["change"]["hash"].as_str().unwrap();
    assert_success(
        &server
            .run(&[
                "knowledge",
                "approve",
                id,
                "--space",
                &space,
                "--hash",
                hash,
            ])
            .await,
    );
}

#[tokio::test]
async fn knowledge_proposals_refuses_outsider_and_agent() {
    let (server, space) = knowledge_context().await;
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let outsider = server
        .run_as(
            SECOND_USERNAME,
            &["knowledge", "proposals", "--space", &space, "--json"],
        )
        .await;
    assert_json_error(&outsider, 4, "not_found.generic");
    let agent_home = save_agent_credentials(
        &server,
        "proposal-agent-home",
        &server.agent("ProposalReader").await,
    );
    let agent = run_in_home(
        &server,
        &agent_home,
        &["knowledge", "proposals", "--space", &space, "--json"],
        None,
    )
    .await;
    assert_json_error(&agent, 1, "caller.person_only");
}

#[tokio::test]
async fn knowledge_dismiss_settles_reversing_proposal() {
    let (server, space) = knowledge_context().await;
    seed_cli_proposals(&server, &space, 1).await;
    let output = server
        .run(&["knowledge", "proposals", "--space", &space, "--json"])
        .await;
    assert_success(&output);
    let proposals = list_items(&output);
    let proposal = proposals[0]["proposals"][0]["id"].as_str().unwrap();
    let output = server
        .run(&[
            "knowledge",
            "dismiss",
            proposal,
            "--space",
            &space,
            "--json",
        ])
        .await;
    assert_json_error(&output, 2, "validation.failed");
    let reversal = cli_reversing_proposal(
        &server,
        &space,
        proposal,
        &proposals[0]["proposals"][0]["change"]["hash"],
    )
    .await
    .unwrap();
    assert_lorebay_proposer_output(&server, &space).await;
    let creds = server.credentials();
    let person = creds["access_token"].as_str();
    let key = reversal["request"]["key"].as_str().unwrap();
    let address = format!("{}/team/{space}/requests/{key}", server.url);
    let shown = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains(" (Not me); review it.\n"), "{text}");
    let output = server
        .run(&["knowledge", "dismiss", &address, "--json"])
        .await;
    assert_success(&output);
    assert_eq!(done_body(&output)["state"], "resolved");
    let request_id = reversal["request"]["id"].as_str().unwrap();
    let settled = server
        .json(
            Method::GET,
            &format!("{}/requests/{request_id}", space_path(&space)),
            Value::Null,
            person,
        )
        .await;
    assert_eq!(settled["state"], "resolved");
    assert_eq!(settled["proposals"][0]["status"], "dismissed");
}

#[tokio::test]
async fn request_answer_names_dismiss_for_reversing_proposal() {
    let (server, space) = knowledge_context().await;
    seed_cli_proposals(&server, &space, 1).await;
    let output = server
        .run(&["knowledge", "proposals", "--space", &space, "--json"])
        .await;
    assert_success(&output);
    let proposal = list_items(&output)[0]["proposals"][0].clone();
    let id = proposal["id"].as_str().unwrap();
    let hash = &proposal["change"]["hash"];
    let reversal = cli_reversing_proposal(&server, &space, id, hash)
        .await
        .unwrap();
    let key = reversal["request"]["key"].as_str().unwrap();
    let arguments = ["request", "answer", key, "Yes", "--space", &space, "--json"];
    let problem = assert_json_error(&server.run(&arguments).await, 2, "validation.failed");
    assert_eq!(
        problem["errors"][0]["detail"],
        format!(
            "{key} is a Knowledge proposal. Use lorebay knowledge approve or lorebay knowledge dismiss."
        )
    );
}

#[tokio::test]
async fn knowledge_dismiss_picks_one_change_of_request_by_entry_key() {
    let (server, space) = knowledge_context().await;
    // Only an agent's changes share one request.
    let agent = server.agent("Juno").await;
    let proposals = ["a.md", "b.md"]
        .map(|path| json!({"action":"create","path":path,"summary":"Note","content":"Body","rationale":"Why"}));
    let submitted = server
        .json(
            Method::POST,
            &format!("{}/knowledge/propose", space_path(&space)),
            json!({"proposals": proposals}),
            agent["access_token"].as_str(),
        )
        .await;
    let request = &submitted["requests"][0];
    let key = request["key"].as_str().unwrap();
    let entry = request["proposals"][1]["target"]["key"].as_str().unwrap();
    let dismiss = async |named: &str| {
        server
            .run(&["knowledge", "dismiss", named, "--space", &space, "--json"])
            .await
    };
    assert_json_error(&dismiss(key).await, 2, "cli.usage");
    // The server refuses to dismiss an ordinary change, so the command found the one named.
    assert_json_error(
        &dismiss(&format!("{key}/{entry}")).await,
        2,
        "validation.failed",
    );
}

async fn assert_lorebay_proposer_output(server: &Server, space: &str) {
    let output = server
        .run(&["knowledge", "proposals", "--space", space])
        .await;
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Proposed by: Lorebay for "), "{stdout}");
}

async fn cli_reversing_proposal(
    server: &Server,
    space: &str,
    proposal: &str,
    hash: &Value,
) -> Option<Value> {
    let juno = server.agent("Juno").await;
    let creds = server.credentials();
    let person = creds["access_token"].as_str();
    let approved = server
        .json(
            Method::POST,
            &format!(
                "{}/knowledge/proposals/{proposal}/approve",
                space_path(space)
            ),
            json!({"hash":hash,"quote":"Please approve this change."}),
            juno["access_token"].as_str(),
        )
        .await;
    let entry = approved["target"]["id"].as_str()?;
    server
        .json(
            Method::PATCH,
            &format!("{}/knowledge/{entry}", space_path(space)),
            json!({"version":1,"summary":"Later summary"}),
            person,
        )
        .await;
    let reversal = server
        .json(
            Method::POST,
            &format!("{}/knowledge/{entry}/not-me", space_path(space)),
            json!({"version":1,"confirm":true}),
            person,
        )
        .await;
    Some(reversal)
}

#[tokio::test]
async fn knowledge_proposals_prints_person_proposer_without_doubling() {
    let server = team().await;
    let space = create(&server, "Team").await;
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                &space,
                "--role",
                "contributor",
            ])
            .await,
    );
    assert_success(
        &server
            .run_as(
                SECOND_USERNAME,
                &[
                    "knowledge",
                    "write",
                    "guide.md",
                    "--content",
                    "Proposal body",
                    "--summary",
                    "Guide summary",
                    "--space",
                    &space,
                ],
            )
            .await,
    );
    let output = server
        .run(&["knowledge", "proposals", "--space", &space])
        .await;
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("Proposed by: {SECOND_USERNAME} at ")),
        "{stdout}"
    );
    assert!(
        !stdout.contains(&format!("{SECOND_USERNAME}'s {SECOND_USERNAME}")),
        "{stdout}"
    );
}

#[tokio::test]
async fn open_removed_entry_link_says_removed() {
    let (server, space) = knowledge_context().await;
    let original = create_entry(&server, &space, "guide.md", "Summary", "First body").await;
    let short_link = format!("{}?r=1", original["short_link"].as_str().unwrap());
    let web = server.credentials()["bases"]["web"]
        .as_str()
        .unwrap()
        .to_owned();
    let address = format!("{web}/team/{space}/knowledge/guide.md?r=1");
    assert_success(
        &server
            .run(&[
                "knowledge",
                "remove",
                &knowledge_key(1),
                "--space",
                &space,
                "--yes",
                "--version",
                "1",
            ])
            .await,
    );
    let mut bodies = Vec::new();
    for link in [&address, &short_link] {
        let opened = server.run(&["open", link, "--json"]).await;
        assert_success(&opened);
        let entry = body(&opened).clone();
        assert!(entry["removed"].is_object(), "{entry}");
        assert!(entry.get("latest_version").is_none(), "{entry}");
        bodies.push(entry);
    }
    assert_eq!(bodies[0], bodies[1]);
    let human = server.run(&["open", &short_link]).await;
    assert_success(&human);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("Removed by"), "{text}");
    assert!(!text.contains("A later version exists"), "{text}");
}

#[tokio::test]
async fn show_entry_explains_version_not_kept() {
    let (server, space) = knowledge_context().await;
    let original = create_entry(&server, &space, "guide.md", "Summary", "Current text").await;
    let short = format!("{}?r=99", original["short_link"].as_str().unwrap());
    let web = server.credentials()["bases"]["web"]
        .as_str()
        .unwrap()
        .to_owned();
    let address = format!("{web}/team/{space}/knowledge/guide.md?r=99");
    let key = original["key"].as_str().unwrap();
    for args in [
        vec!["knowledge", "show", &short],
        vec!["knowledge", "show", &address],
        vec![
            "knowledge",
            "show",
            key,
            "--space",
            &space,
            "--version",
            "99",
        ],
    ] {
        let shown = server.run(&args).await;
        assert_success(&shown);
        let text = String::from_utf8_lossy(&shown.stdout);
        assert!(text.contains("Current text"), "{text}");
        assert_eq!(
            text.matches("Version 99 isn't kept. This is version 1.")
                .count(),
            1,
            "{text}"
        );
    }
}

#[tokio::test]
async fn open_entry_returns_current_text_when_version_not_kept() {
    let (server, space) = knowledge_context().await;
    let original = create_entry(&server, &space, "guide.md", "Summary", "Current text").await;
    let short = format!("{}?r=99", original["short_link"].as_str().unwrap());
    let web = server.credentials()["bases"]["web"]
        .as_str()
        .unwrap()
        .to_owned();
    let address = format!("{web}/team/{space}/knowledge/guide.md?r=99");
    for link in [&address, &short] {
        let opened = server.run(&["open", link]).await;
        assert_success(&opened);
        let text = String::from_utf8_lossy(&opened.stdout);
        assert!(text.contains("Current text"), "{text}");
        assert_eq!(
            text.matches("Version 99 isn't kept. This is version 1.")
                .count(),
            1,
            "{text}"
        );
    }
    confirm_deletion(&server, &space, "human", &original).await;
    let opened = server.run(&["open", &short]).await;
    assert_success(&opened);
    let text = String::from_utf8_lossy(&opened.stdout);
    assert_eq!(
        text.matches("Version 99 isn't kept. This is version 2.")
            .count(),
        1,
        "{text}"
    );
}

#[tokio::test]
async fn knowledge_left_path_and_history_show_move_and_title_changes() {
    let (server, space) = knowledge_context().await;
    create_entry(&server, &space, "old.md", "Summary", "Content").await;
    let titled = knowledge_json(
        &server,
        &[
            "edit",
            "old.md",
            "--space",
            &space,
            "--name",
            "Renamed guide",
            "--version",
            "1",
        ],
    )
    .await;
    assert_eq!(titled["version"], 2);
    let moved = knowledge_json(
        &server,
        &["move", "old.md", "--space", &space, "--to", "new.md"],
    )
    .await;
    assert_eq!(moved["version"], 3);
    let shown = server
        .run(&["knowledge", "show", "old.md", "--space", &space])
        .await;
    assert_success(&shown);
    let shown_text = String::from_utf8_lossy(&shown.stdout);
    assert!(
        shown_text.contains("This entry moved to new.md."),
        "{shown_text}"
    );
    let history = server
        .run(&["knowledge", "history", "old.md", "--space", &space])
        .await;
    assert_success(&history);
    let history_text = String::from_utf8_lossy(&history.stdout);
    assert!(history_text.contains("Moved from old.md"), "{history_text}");
    assert!(history_text.contains("Title was Old.md"), "{history_text}");
}

#[tokio::test]
async fn knowledge_erase_previews_confirms_name_and_removes_entry() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let entry = create_entry(&server, &space, "Discounts", "Summary", "Pricing").await;
    let key = entry["key"].as_str().unwrap();
    let preview = server
        .run(&["knowledge", "erase", key, "--space", &space])
        .await;
    assert_eq!(preview.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&preview.stderr).contains("can't be recalled"));
    let preview_yes = server
        .run(&[
            "--json",
            "knowledge",
            "erase",
            key,
            "--space",
            &space,
            "--yes",
        ])
        .await;
    assert_eq!(preview_yes.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&preview_yes.stderr)
            .matches("\"preview\"")
            .count(),
        1
    );
    let erased = server
        .run(&[
            "--json",
            "knowledge",
            "erase",
            key,
            "--space",
            &space,
            "--name",
            "Discounts",
            "--yes",
        ])
        .await;
    assert_success(&erased);
    let missing = server
        .run(&["--json", "knowledge", "show", key, "--space", &space])
        .await;
    assert_json_error(&missing, 4, "not_found.generic");
}
