use std::fs;
#[cfg(target_os = "linux")]
use std::process::Stdio;
use std::sync::atomic::Ordering;

use reqwest::Method;
use serde_json::{Value, json};

use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, api, approve_on_step_up_page, ask_approval_request,
    ask_question_request, ask_request, assert_current_request_approval, assert_decision_receipt,
    assert_human_request_creation, assert_json_error, assert_json_request_decline,
    assert_keyword_request_pages, assert_knowledge_error, assert_no_knowledge,
    assert_own_request_approval_refused, assert_pending_request_listing,
    assert_person_request_error, assert_person_request_fields, assert_person_request_pages,
    assert_person_request_sources, assert_person_request_usage, assert_request_command_failure,
    assert_request_decision_failure, assert_request_opened, assert_success, assert_usage, body,
    change_task, contributor, create, create_contributor_request, create_entry,
    create_person_request, create_task, done_body, knowledge_context, knowledge_json,
    knowledge_key, list_items, next_command, output_args, parent_submission, person_request_json,
    propose_rollback, read_entry_version, request_key, request_proposal_id, rule_approvals,
    rule_request, rule_request_on, run_list_hint, server_without_step_up, show_entry,
    show_person_request, space_path, step_up_line, submit_agent_person_request, team,
    while_waiting, without_health_fields,
};
use crate::network::{Proxy, SPACE_LESS_REQUEST};
use tokio::time::timeout;

#[tokio::test]
async fn person_request_create_submits_pending_person_request() {
    let (server, space) = knowledge_context().await;
    let content = "# Guide\n\t**source**\r\u{1b}[31m\u{9b}";
    let summary = "Summary\n\t\u{1b}[31m";
    let person_request = create_person_request(&server, &space, "guide.md", summary, content).await;
    assert_eq!(person_request["key"], request_key(1));
    assert_eq!(person_request["target"]["key"], knowledge_key(1));
    assert_eq!(person_request["proposals"][0]["action"], "create");
    assert_eq!(person_request["status"], "pending");
    assert_eq!(person_request["proposals"][0]["new_path"], "guide.md");
    assert_eq!(person_request["proposals"][0]["new_summary"], summary);
    assert_eq!(person_request["proposals"][0]["new_content"], content);
    assert_eq!(person_request["requested_by"], server.username);
    for field in [
        "requester_agent_name",
        "from_task_key",
        "decided_by",
        "decided_at",
    ] {
        assert_eq!(person_request.get(field), Some(&Value::Null), "{field}");
    }
    for field in ["base_version", "reject_reason"] {
        assert_eq!(
            person_request["proposals"][0].get(field),
            Some(&Value::Null),
            "{field}"
        );
    }
    assert!(
        person_request["created_at"]
            .as_str()
            .unwrap()
            .ends_with('Z')
    );
    assert_eq!(person_request["proposals"][0]["outdated"], false);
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
    assert!(text.contains("Content: # Guide\n  \t**source**\\r\\u{1b}[31m\\u{9b}\n"));
    assert!(!text.contains(['\u{1b}', '\r', '\u{9b}']));
    assert_eq!(
        knowledge_json(&server, &["list", "--space", &space]).await,
        json!([])
    );
    assert_proposed_knowledge_refused(&server, &space).await;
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
        assert_delete_request_case(&server, &space, index, entry, expected).await;
    }
    person_request_json(&server, &["approve", &request_key(1), "--space", &space]).await;
    assert_eq!(
        show_entry(&server, &space, &knowledge_key(1)).await["kind"],
        "deletion"
    );
}

async fn assert_delete_request_case(
    server: &Server,
    space: &str,
    index: usize,
    entry: &str,
    expected: &Value,
) {
    let mode = if index.is_multiple_of(2) {
        "human"
    } else {
        "json"
    };
    let mut arguments = vec!["request", "delete", entry, "--version", "1"];
    if !entry.starts_with("team/") {
        arguments.extend(["--space", space]);
    }
    let output = server.run(&output_args(mode, &arguments)).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let key = request_key(index + 1);
    let person_request = show_person_request(server, space, &key).await;
    assert_eq!(person_request["status"], "pending");
    assert_eq!(person_request["proposals"][0]["action"], "delete");
    assert_eq!(
        person_request["target"],
        json!({"kind":"entry","id":expected["id"],"key":expected["key"],"short_link":expected["short_link"],"path":expected["path"],"title":expected["name"],"version":expected["version"]})
    );
    let expected_key = expected["key"].as_str().unwrap_or_default();
    let expected_path = expected["path"].as_str().unwrap_or_default();
    assert!(!expected_key.is_empty() && !expected_path.is_empty());
    assert_eq!(
        without_health_fields(show_entry(server, space, expected_key).await),
        while_waiting(expected)
    );
    if mode == "json" {
        assert_eq!(parent_submission(done_body(&output)), person_request);
    } else {
        let target = format!("{expected_key} {expected_path}");
        assert_person_request_fields(&output, &person_request, &target);
    }
}

#[tokio::test]
async fn person_request_change_proposes_prior_version_as_rollback() {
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
        knowledge_json(
            &server,
            &["move", &knowledge_key(1), "--space", &space, "--to", name],
        )
        .await;
        let current = knowledge_json(
            &server,
            &[
                "edit",
                &knowledge_key(1),
                "--space",
                &space,
                "--summary",
                "New",
                "--content",
                "New content",
            ],
        )
        .await;
        contributor(&server, &space).await;
        let (prior, person_request) =
            propose_rollback(&server, &space, current["path"].as_str().unwrap()).await;
        assert_proposal_snapshot(&person_request, &prior, &current);
        assert_eq!(
            without_health_fields(show_entry(&server, &space, &knowledge_key(1)).await),
            while_waiting(&current)
        );
        person_request_json(&server, &["approve", &request_key(1), "--space", &space]).await;
        let restored = show_entry(&server, &space, &knowledge_key(1)).await;
        assert_eq!(restored["version"], 4);
        assert_eq!(restored["path"], name);
        assert_eq!(restored["summary"], prior["summary"]);
        assert_eq!(restored["content"], prior["content"]);
        assert_eq!(
            read_entry_version(&server, &space, &knowledge_key(1), 3).await,
            current
        );
    }
}

#[tokio::test]
async fn knowledge_edit_and_request_change_fail_when_contributor_version_is_older() {
    let (server, space) = knowledge_context().await;
    create_entry(&server, &space, "guide.md", "Summary", "Content").await;
    let key = knowledge_key(1);
    knowledge_json(
        &server,
        &["edit", &key, "--space", &space, "--content", "Current"],
    )
    .await;
    contributor(&server, &space).await;
    for command in [["knowledge", "edit"], ["request", "change"]] {
        for mode in ["human", "json"] {
            let mut arguments = [command.as_slice(), &[&key, "--space", &space]].concat();
            arguments.extend(["--version", "1", "--content", "Stale"]);
            let output = server
                .run_as(SECOND_USERNAME, &output_args(mode, &arguments))
                .await;
            assert_knowledge_error(&output, mode, "knowledge.version_changed");
            assert!(String::from_utf8_lossy(&output.stderr).contains("version 2 is in force"));
        }
    }
    let listed = server
        .run(&["request", "list", "--space", &space, "--json"])
        .await;
    assert_success(&listed);
    assert!(list_items(&listed).is_empty());
}

#[tokio::test]
async fn knowledge_rule_prints_that_nobody_can_approve_rule_change() {
    let server = server_without_step_up().await;
    let space = create(&server, "Team").await;
    contributor(&server, &space).await;
    let target = create_entry(&server, &space, "rule.md", "Rule", "Body").await;
    let key = target["key"].as_str().unwrap();
    let mut rule = vec!["knowledge", "rule", key, "--space", &space];
    rule.extend(["--version", "1", "--rule", "true"]);
    let output = server.run_as(SECOND_USERNAME, &rule).await;
    assert_success(&output);
    let printed = String::from_utf8_lossy(&output.stdout);
    let note = "Note: Rule changes can't be approved here yet";
    assert!(printed.contains(note), "{printed}");
}

#[tokio::test]
async fn person_request_list_filters_by_status() {
    let (mut server, space) = knowledge_context().await;
    setup_request_statuses(&server, &space).await;
    for (status, expected) in [
        (
            "pending",
            vec![
                (7, r#"draft "quoted"\new.md"#),
                (6, r#"K-1 guide "quoted"\path.md"#),
                (5, r#"K-1 guide "quoted"\path.md"#),
            ],
        ),
        (
            "resolved",
            vec![
                (4, "K-5 four.md"),
                (3, "K-4 three.md"),
                (2, "K-3 two.md"),
                (1, "K-2 one.md"),
            ],
        ),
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

async fn setup_request_statuses(server: &Server, space: &str) {
    let entry = knowledge_key(1);
    let name = r#"guide "quoted"\path.md"#;
    create_entry(server, space, name, "Guide", "Keep").await;
    for name in ["one.md", "two.md", "three.md", "four.md"] {
        create_person_request(server, space, name, "Summary", "Content").await;
    }
    for key in [request_key(1), request_key(2)] {
        person_request_json(server, &["approve", &key, "--space", space]).await;
    }
    for key in [request_key(3), request_key(4)] {
        person_request_json(
            server,
            &["decline", &key, "--space", space, "--reason", "Superseded"],
        )
        .await;
    }
    person_request_json(
        server,
        &[
            "change",
            &entry,
            "--version",
            "1",
            "--space",
            space,
            "--summary",
            "New\n\t\u{1b}[31m",
        ],
    )
    .await;
    person_request_json(
        server,
        &["delete", &entry, "--version", "1", "--space", space],
    )
    .await;
    create_person_request(
        server,
        space,
        r#"draft "quoted"\new.md"#,
        "Draft",
        "Content",
    )
    .await;
}

#[tokio::test]
async fn person_request_list_filters_by_keyword() {
    let (server, space) = knowledge_context().await;
    let keyword = "needle 'quoted' %_\\ &?";
    let draft_name = format!("draft/{keyword}");
    for (name, summary) in [
        ("one.md", keyword),
        ("two.md", keyword),
        (draft_name.as_str(), "Summary"),
        ("other.md", "Other"),
    ] {
        create_person_request(&server, &space, name, summary, "Content").await;
    }
    person_request_json(&server, &["approve", &request_key(1), "--space", &space]).await;
    person_request_json(
        &server,
        &[
            "decline",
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
            &knowledge_key(5),
            "--version",
            "1",
            "--space",
            &space,
            "--content",
            "Changed",
        ],
    )
    .await;
    person_request_json(
        &server,
        &[
            "delete",
            &knowledge_key(5),
            "--version",
            "1",
            "--space",
            &space,
        ],
    )
    .await;
    assert_keyword_request_pages(&server, &space, keyword).await;
}

#[tokio::test]
async fn person_request_create_reads_content_from_file() {
    let (server, space) = knowledge_context().await;
    let path = server.directory.path().join("request.md");
    let content = format!("\u{feff}{}", "# Guide\r\n\t\u{00e9} text\n".repeat(2_500));
    assert!(content.chars().count() > 40_000);
    fs::write(&path, &content).unwrap();
    let output = server
        .run(&[
            "request",
            "create",
            "draft-guide.md",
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
    assert_eq!(parent_submission(done_body(&output)), person_request);
    assert_eq!(person_request["proposals"][0]["new_content"], content);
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
            "--version",
            "1",
            "--space",
            &space,
            "--path",
            "renamed.md",
            "--content",
            "# Proposed\n\tcontent",
        ],
    )
    .await;
    assert_eq!(person_request["proposals"][0]["outdated"], false);
    assert_eq!(person_request["proposals"][0]["new_summary"], Value::Null);
    assert_eq!(person_request["target"]["key"], knowledge_key(1));
    knowledge_json(
        &server,
        &[
            "edit",
            &entry_key,
            "--space",
            &space,
            "--summary",
            "Intervening",
            "--content",
            "Intervening",
        ],
    )
    .await;
    let shown = show_person_request(&server, &space, &key).await;
    assert_eq!(shown["proposals"][0]["outdated"], true);
    let human = server
        .run(&["request", "show", &key, "--space", &space])
        .await;
    assert_person_request_fields(&human, &shown, r#"K-1 guides/a "quoted"\path ?#%+.md"#);
    let text = String::from_utf8(human.stdout).unwrap();
    let title = shown["proposals"][0]["proposed_title"].as_str().unwrap();
    assert_outdated_request_display(&text, title);
    assert_request_opened(&server, &space, &shown).await;
    assert_current_request_approval(&server, &space, &person_request).await;
}

fn assert_outdated_request_display(text: &str, title: &str) {
    assert!(text.contains("Needs redoing · the entry changed since (written for version 1)"));
    assert!(
        text.contains(&format!("Decisions: {title}: Decline\n")),
        "{text}"
    );
    assert!(
        text.contains("\n  - Intervening\n  + # Proposed\n  + \tcontent\n"),
        "{text}"
    );
}

#[tokio::test]
async fn request_approve_shows_revised_proposal_before_deciding() {
    let (server, space) = knowledge_context().await;
    let key = request_key(1);
    create_person_request(&server, &space, "guide.md", "Summary", "First draft").await;
    show_person_request(&server, &space, &key).await;
    person_request_json(
        &server,
        &[
            "revise",
            &key,
            "--space",
            &space,
            "--content",
            "Revised draft",
        ],
    )
    .await;

    let output = server
        .run(&["request", "approve", &key, "--space", &space])
        .await;

    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("changed since you read it"));
    assert!(String::from_utf8_lossy(&output.stdout).contains("Revised draft"));
    assert_eq!(
        show_person_request(&server, &space, &key).await["status"],
        "pending"
    );
}

#[tokio::test]
async fn request_approve_refuses_approval_version_after_automatic_rebase() {
    let (server, space) = knowledge_context().await;
    let proposal = propose_guide_summary(&server, &space).await;
    let key = proposal["key"].as_str().unwrap();
    let shown = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8(shown.stdout).unwrap();
    let mark = text
        .lines()
        .find_map(|line| line.strip_prefix("Approval version: "))
        .unwrap();
    assert_eq!(
        person_request_json(&server, &["show", key, "--space", &space]).await["approval_version"],
        mark
    );
    knowledge_json(
        &server,
        &[
            "edit",
            "K-1",
            "--space",
            &space,
            "--content",
            "Rebased body",
            "--version",
            "1",
        ],
    )
    .await;

    let refused = server
        .run(&[
            "request",
            "approve",
            key,
            "--space",
            &space,
            "--version",
            mark,
            "--json",
        ])
        .await;

    assert_eq!(refused.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    let original = &proposal["proposals"][0];
    let updated = &problem["preview"]["proposals"][0];
    assert_eq!(updated["revision"], original["revision"]);
    assert_ne!(updated["hash"], original["hash"]);
    assert_ne!(problem["preview"]["approval_version"], mark);
    assert_eq!(updated["base_version"], 2);
    assert_eq!(
        show_person_request(&server, &space, key).await["status"],
        "pending"
    );
}

async fn propose_guide_summary(server: &Server, space: &str) -> Value {
    create_entry(server, space, "guide.md", "Guide", "Original body").await;
    person_request_json(
        server,
        &[
            "change",
            "K-1",
            "--version",
            "1",
            "--space",
            space,
            "--summary",
            "Revised summary",
        ],
    )
    .await
}

#[tokio::test]
async fn open_records_review_when_it_shows_the_proposal_and_entry() {
    let (server, space) = knowledge_context().await;
    let proposal = propose_guide_summary(&server, &space).await;
    let key = proposal["key"].as_str().unwrap();
    let opened = server
        .run(&["open", key, "--space", &space, "--json"])
        .await;
    assert_success(&opened);
    let records = list_items(&opened);
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["key"], key);
    assert!(records[0]["approval_version"].is_string());
    assert_eq!(records[1]["key"], "K-1");

    let approved = server
        .run(&["request", "approve", key, "--space", &space])
        .await;
    assert_success(&approved);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn request_approve_requires_a_delivered_review() {
    let (server, space) = knowledge_context().await;
    let proposal = create_person_request(&server, &space, "guide.md", "Guide", "First draft").await;
    let key = proposal["key"].as_str().unwrap();
    let full = || {
        fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .map(Stdio::from)
            .unwrap()
    };
    let failed_show = server
        .cli(&["request", "show", key, "--space", &space])
        .stdout(full())
        .status()
        .await
        .unwrap();
    assert!(!failed_show.success());
    let failed_preview = server
        .cli(&["request", "approve", key, "--space", &space, "--json"])
        .stderr(full())
        .status()
        .await
        .unwrap();
    assert!(!failed_preview.success());

    let refused = server
        .run(&["request", "approve", key, "--space", &space, "--json"])
        .await;

    assert_eq!(refused.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(problem["preview"]["status"], "pending");
}

#[tokio::test]
async fn request_approve_reports_one_refusal_when_the_review_cannot_be_saved() {
    let (server, space) = knowledge_context().await;
    let proposal = create_person_request(&server, &space, "guide.md", "Guide", "Draft").await;
    let key = proposal["key"].as_str().unwrap();
    let lock = server.home().join("credentials.lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();

    let refused = server
        .run(&["request", "approve", key, "--space", &space, "--json"])
        .await;

    assert_eq!(refused.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(problem["preview"]["status"], "pending");
    assert!(problem["preview"]["approval_version"].is_string());
}

#[tokio::test]
async fn person_request_approve_makes_agent_person_request_readable_as_knowledge() {
    let (server, space) = knowledge_context().await;
    contributor(&server, &space).await;
    let agent = server.agent_as("Writer", SECOND_USERNAME).await;
    let task = create_task(&server, &space, &agent, "Write guide").await;
    let mut person_request = submit_agent_person_request(&server, &space, &agent, &task).await;
    assert_eq!(person_request["task_title"], "Write guide");
    person_request.as_object_mut().unwrap().remove("task_title");
    assert_eq!(person_request["requested_by"], SECOND_USERNAME);
    assert_eq!(person_request["requester_agent_name"], "Writer");
    assert_eq!(person_request["from_task_key"], task["key"]);
    assert_eq!(person_request["proposals"][0]["decisions"], json!([]));
    person_request["proposals"][0]["decisions"] = json!([{ "operation":"approve_knowledge", "label":"Approve", "required_parts":[], "bound":{"proposal":person_request["proposals"][0]["id"],"hash":person_request["proposals"][0]["hash"]}, "requires_step_up":false, "channel_limit":"ordinary" },{ "operation":"decline_knowledge", "label":"Decline", "required_parts":[], "bound":{"proposal":person_request["proposals"][0]["id"],"hash":person_request["proposals"][0]["hash"]}, "requires_step_up":false, "channel_limit":"ordinary" }]);
    person_request["decisions"] = person_request["proposals"][0]["decisions"].clone();
    person_request["asker"]["name"] = json!(format!("{SECOND_USERNAME}'s Writer"));
    person_request["requester_agent_name"] = json!(format!("{SECOND_USERNAME}'s Writer"));
    person_request["proposals"][0]["requester_agent_name"] =
        json!(format!("{SECOND_USERNAME}'s Writer"));
    assert_pending_entry_link(&server, &space, &mut person_request).await;
    assert_sponsor_cannot_revise(&server, &space, &person_request).await;
    let human = server
        .run(&["request", "show", &request_key(1), "--space", &space])
        .await;
    assert_person_request_fields(&human, &person_request, "agent.md");
    assert!(
        String::from_utf8(human.stdout)
            .unwrap()
            .contains("Proposed summary: Agent guide\\n\\t\\u{1b}[31m\n")
    );
    let output = server
        .run(&[
            "request",
            "approve",
            &request_key(1),
            "--space",
            &space,
            "--json",
        ])
        .await;
    assert_success(&output);
    let approved = done_body(&output);
    assert_eq!(approved["proposals"][0]["status"], "approved");
    assert_eq!(approved["decided_by"], server.username);
    assert!(
        approved["decided_at"].as_str().unwrap() >= person_request["created_at"].as_str().unwrap()
    );
    assert_eq!(approved["applied"]["version"], 1);
    assert_eq!(approved["applied"]["edited"], false);
    assert!(approved["applied"]["edited_by"].is_null());
    let mut read_back = approved.clone();
    read_back.as_object_mut().unwrap().remove("applied");
    assert_eq!(
        show_person_request(&server, &space, &request_key(1)).await,
        read_back
    );
    assert_approved_entry_readback(&server, &space, &agent, &person_request, &approved).await;
}

async fn assert_pending_entry_link(server: &Server, space: &str, person_request: &mut Value) {
    assert_eq!(person_request["target"]["short_link"], Value::Null);
    assert_eq!(
        person_request["proposals"][0]["target"]["short_link"],
        Value::Null
    );
    assert_eq!(
        person_request["words"]["proposals"][0]["target"]["short_link"],
        Value::Null
    );
    let shown = show_person_request(server, space, &request_key(1)).await;
    let entry_link = shown["target"]["short_link"].clone();
    assert!(entry_link.is_string());
    person_request["target"]["short_link"] = entry_link.clone();
    person_request["proposals"][0]["target"]["short_link"] = entry_link.clone();
    person_request["words"]["proposals"][0]["target"]["short_link"] = entry_link.clone();
    assert_eq!(shown, *person_request);
}

async fn assert_approved_entry_readback(
    server: &Server,
    space: &str,
    agent: &Value,
    person_request: &Value,
    approved: &Value,
) {
    let agent_after = server
        .json(
            Method::GET,
            &format!("{}/requests/{}", space_path(space), request_key(1)),
            Value::Null,
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(
        agent_after["target"]["short_link"],
        approved["target"]["short_link"]
    );
    let mut read = server
        .json(
            Method::GET,
            &format!("{}/knowledge/{}", space_path(space), knowledge_key(1)),
            Value::Null,
            agent["access_token"].as_str(),
        )
        .await;
    read["provenance"]["written_by"]["agent"]["name"] =
        json!(format!("{SECOND_USERNAME}'s Writer"));
    assert_eq!(
        read,
        without_health_fields(show_entry(server, space, &knowledge_key(1)).await)
    );
    assert_eq!(read["path"], person_request["proposals"][0]["new_path"]);
    assert_eq!(
        read["summary"],
        person_request["proposals"][0]["new_summary"]
    );
    assert_eq!(
        read["content"],
        person_request["proposals"][0]["new_content"]
    );
    assert_eq!(read["version"], 1);
}

#[tokio::test]
async fn rule_change_waits_and_can_be_declined_without_a_step_up_page() {
    let server = server_without_step_up().await;
    let space = create(&server, "Team").await;
    contributor(&server, &space).await;
    assert_rule_proposal_waiting_and_decline(&server, &space).await;
}

async fn assert_rule_proposal_waiting_and_decline(server: &Server, space: &str) {
    let target = create_entry(server, space, "rule.md", "Rule", "Body").await;
    let opened = server
        .run_as(
            SECOND_USERNAME,
            &[
                "knowledge",
                "rule",
                target["key"].as_str().unwrap_or_default(),
                "--space",
                space,
                "--version",
                "1",
                "--rule",
                "true",
                "--json",
            ],
        )
        .await;
    assert_success(&opened);
    let req = &done_body(&opened)["requests"][0];
    let req_key = req["key"].as_str().unwrap_or_default();
    let proposal_id = req["proposals"][0]["id"].as_str().unwrap_or_default();
    let hash = req["proposals"][0]["hash"].as_str().unwrap_or_default();

    let shown = server
        .run(&["request", "show", req_key, "--space", space])
        .await;
    assert_success(&shown);
    let shown_text = String::from_utf8_lossy(&shown.stdout);
    assert!(shown_text.contains("Rule change: true\n"));
    assert!(shown_text.contains("Proposed rule: true\n"));
    assert!(shown_text.contains("Decisions: Rule.md: Decline\n"));
    assert_eq!(
        shown_text
            .matches(
                "Note: Rule changes can't be approved here yet. You can still decline this one."
            )
            .count(),
        1
    );
    assert!(!shown_text.contains("Approve ("), "{shown_text}");

    assert_cli_waiting_approval(server, space, req_key, proposal_id, hash).await;

    let declined = server
        .run(&["request", "decline", req_key, "--space", space])
        .await;
    assert_success(&declined);
    assert_eq!(
        show_person_request(server, space, req_key).await["proposals"][0]["status"],
        "rejected"
    );
}

async fn assert_cli_waiting_approval(
    server: &Server,
    space: &str,
    req_key: &str,
    proposal_id: &str,
    hash: &str,
) {
    let commands = [
        vec![
            "knowledge",
            "approve",
            proposal_id,
            "--space",
            space,
            "--hash",
            hash,
        ],
        vec!["request", "approve", req_key, "--space", space],
    ];
    for args in commands {
        let human = server.run(&args).await;
        assert_eq!(human.status.code(), Some(5));
        let text = String::from_utf8_lossy(&human.stdout);
        assert!(text.contains("Waiting on:"));
        assert!(text.contains("Request ID:"));
        assert!(text.contains("Detail:"));
        assert!(!text.contains("Destination:"));

        let mut json_args = args;
        json_args.push("--json");
        let json_out = server.run(&json_args).await;
        assert_eq!(json_out.status.code(), Some(5));
        let parsed = body(&json_out);
        assert_eq!(parsed["outcome"], "waiting");
        assert!(
            parsed["detail"]
                .as_str()
                .is_some_and(|d| d.contains("can't be approved here"))
        );
        assert!(parsed.get("destination").is_none());
    }
    assert_eq!(
        show_person_request(server, space, req_key).await["proposals"][0]["status"],
        "pending"
    );
}

#[tokio::test]
async fn request_show_offers_a_rule_change_approval_on_a_default_server() {
    let (server, space, request) = rule_request(&["rule.md"]).await;
    let key = request["key"].as_str().unwrap();
    let shown = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(
        text.contains("Decisions: Rule.md: Approve (requires step-up · step_up_page), Decline\n"),
        "{text}"
    );
    assert!(!text.contains("can't be approved here"), "{text}");
}

#[tokio::test]
async fn declining_one_rule_change_offers_no_approval_for_the_other_without_a_step_up_page() {
    let server = server_without_step_up().await;
    let names = ["first.md", "second.md"];
    let (server, space, request) = rule_request_on(server, &names).await;
    let change = &request["proposals"][0];
    let [id, hash] = [&change["id"], &change["hash"]].map(|value| value.as_str().unwrap());
    let declined = server
        .run(&[
            "knowledge",
            "decline",
            id,
            "--space",
            &space,
            "--hash",
            hash,
        ])
        .await;
    assert_success(&declined);
    let text = String::from_utf8_lossy(&declined.stdout);
    assert!(
        text.contains(
            "Note: Rule changes can't be approved here yet. You can still decline this one."
        ),
        "{text}"
    );
    assert!(text.contains("Decisions: Second.md: Decline\n"), "{text}");
    assert!(!text.contains("Approve ("), "{text}");
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn request_approve_waits_for_the_step_up() {
    let (server, space, request) = rule_request(&["rule.md"]).await;
    let key = request["key"].as_str().unwrap();
    let (opener, marker) = server.browser_opener();
    let child = server
        .cli(&["request", "approve", key, "--space", &space])
        .env("BROWSER", &opener)
        .spawn()
        .unwrap();
    assert_eq!(
        server.wait_for_browser_url(&marker).await,
        request["short_link"].as_str().unwrap()
    );
    approve_on_step_up_page(&server, &space, &request, &request["proposals"][0]).await;
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        step_up_line(&request)
    );
    let receipt = format!(
        "{key} approved by {} on the step-up page · ",
        server.username
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with(&receipt), "{stdout}");
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn knowledge_approve_waits_for_its_own_change() {
    let (server, space, request) = rule_request(&["first.md", "second.md"]).await;
    let change = &request["proposals"][1];
    let (id, hash) = (change["id"].as_str(), change["hash"].as_str());
    let (opener, marker) = server.browser_opener();
    let child = server
        .cli(&["knowledge", "approve", id.unwrap(), "--space", &space])
        .args(["--hash", hash.unwrap()])
        .env("BROWSER", &opener)
        .spawn()
        .unwrap();
    server.wait_for_browser_url(&marker).await;
    approve_on_step_up_page(&server, &space, &request, change).await;
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_success(&output);
    let key = request["key"].as_str().unwrap();
    // The request is still open, so it records no channel yet.
    let receipt = format!("{key} approved by {} · ", server.username);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with(&receipt), "{stdout}");
    assert_eq!(
        show_person_request(&server, &space, key).await["status"],
        "pending"
    );
}

#[tokio::test]
async fn no_wait_leaves_the_rule_change_open() {
    let (server, space, request) = rule_request(&["rule.md"]).await;
    let (opener, marker) = server.browser_opener();
    for command in rule_approvals(&space, &request) {
        let mut asked = server.cli(&command);
        asked.arg("--no-wait").env("BROWSER", &opener);
        let output = timeout(WAIT, asked.output()).await.unwrap().unwrap();
        assert_eq!(output.status.code(), Some(5));
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            step_up_line(&request)
        );
    }
    assert!(!marker.exists());
    let key = request["key"].as_str().unwrap();
    assert_eq!(
        show_person_request(&server, &space, key).await["proposals"][0]["status"],
        "pending"
    );
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn rule_approval_exits_five_when_no_browser_is_available() {
    let (server, space, request) = rule_request(&["rule.md"]).await;
    for command in rule_approvals(&space, &request) {
        let output = server.run(&command).await;
        assert_eq!(output.status.code(), Some(5));
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            step_up_line(&request)
        );
    }
    let key = request["key"].as_str().unwrap();
    assert_eq!(
        show_person_request(&server, &space, key).await["proposals"][0]["status"],
        "pending"
    );
}

#[tokio::test]
async fn person_request_decline_validates_optional_text() {
    let (server, space) = knowledge_context().await;
    let key = request_key(1);
    let person_request =
        create_person_request(&server, &space, "guide.md", "Summary", "Content").await;
    let proposal = request_proposal_id(&server, &space, &key).await;
    let command = [
        "knowledge",
        "decline",
        &proposal,
        "--space",
        &space,
        "--hash",
        person_request["proposals"][0]["hash"].as_str().unwrap(),
    ];
    for mode in ["human", "json"] {
        for reason in ["", " "] {
            let mut args = command.to_vec();
            args.extend(["--text", reason]);
            let output = server.run(&output_args(mode, &args)).await;
            assert_person_request_error(
                &server,
                &output,
                (
                    &space,
                    &proposal,
                    "decline",
                    json!({"hash":person_request["proposals"][0]["hash"],"text":reason}),
                ),
                mode,
            )
            .await;
            assert_eq!(
                show_person_request(&server, &space, &key).await,
                person_request
            );
        }
    }
    let mut args = command.to_vec();
    args.extend(["--text", "password=secret12"]);
    let output = server.run(&args).await;
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "1 secret removed from R-1's decline reason; rotate it.\n"
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("secret12"));
    assert_eq!(
        show_person_request(&server, &space, &key).await["proposals"][0]["reject_reason"],
        "password=[secret removed by Lorebay]"
    );
    assert_eq!(
        knowledge_json(&server, &["list", "--space", &space]).await,
        json!([])
    );
}

#[tokio::test]
async fn request_withdraw_withdraws_own_request() {
    let (server, space) = knowledge_context().await;
    contributor(&server, &space).await;
    for (index, mode) in ["human", "json"].into_iter().enumerate() {
        create_contributor_request(&server, &space).await;
        let key = request_key(index + 1);
        let output = server
            .run_as(
                SECOND_USERNAME,
                &output_args(mode, &["request", "withdraw", &key, "--space", &space]),
            )
            .await;
        assert_success(&output);
        assert!(output.stderr.is_empty());
        let request = show_person_request(&server, &space, &key).await;
        assert_eq!(request["status"], "withdrawn");
        assert_eq!(request["proposals"][0]["status"], "withdrawn");
        if mode == "json" {
            assert_eq!(done_body(&output), request);
        } else {
            assert_person_request_fields(&output, &request, "guide.md");
        }
        let repeat = server
            .run_as(
                SECOND_USERNAME,
                &output_args(
                    "json",
                    &["request", "withdraw", request["id"].as_str().unwrap()],
                ),
            )
            .await;
        assert_success(&repeat);
        assert_eq!(body(&repeat)["decided_at"], request["decided_at"]);
    }
    assert_no_knowledge(&server, &space).await;
}

#[tokio::test]
async fn person_request_approve_fails_with_server_error_when_contributor_approves_own() {
    let (server, space) = knowledge_context().await;
    contributor(&server, &space).await;
    create_contributor_request(&server, &space).await;
    let agent = server.agent_as("Writer", SECOND_USERNAME).await;
    let task = create_task(&server, &space, &agent, "Write guide").await;
    submit_agent_person_request(&server, &space, &agent, &task).await;
    for key in [request_key(1), request_key(2)] {
        let proposal = request_proposal_id(&server, &space, &key).await;
        let person_request = show_person_request(&server, &space, &key).await;
        for mode in ["human", "json"] {
            let output = server
                .run_as(
                    SECOND_USERNAME,
                    &output_args(
                        mode,
                        &[
                            "knowledge",
                            "approve",
                            &proposal,
                            "--space",
                            &space,
                            "--hash",
                            person_request["proposals"][0]["hash"].as_str().unwrap(),
                        ],
                    ),
                )
                .await;
            assert_person_request_error(
                &server,
                &output,
                (
                    &space,
                    &proposal,
                    "approve",
                    json!({"hash":person_request["proposals"][0]["hash"]}),
                ),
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

fn assert_proposal_snapshot(person_request: &Value, prior: &Value, current: &Value) {
    assert_eq!(person_request["status"], "pending");
    assert_eq!(person_request["proposals"][0]["outdated"], false);
    assert_eq!(person_request["proposals"][0]["action"], "change");
    assert_eq!(
        person_request["target"],
        json!({"kind":"entry","id":current["id"],"key":current["key"],"short_link":current["short_link"],"path":current["path"],"title":current["name"],"version":current["version"]})
    );
    assert_eq!(person_request["proposals"][0]["new_path"], Value::Null);
    assert_eq!(
        person_request["proposals"][0]["new_summary"],
        prior["summary"]
    );
    assert_eq!(
        person_request["proposals"][0]["new_content"],
        prior["content"]
    );
    assert_eq!(
        person_request["proposals"][0]["base_version"],
        current["version"]
    );
}

async fn assert_proposed_knowledge_refused(server: &Server, space: &str) {
    for (verb, flag, value) in [("move", "--to", "moved.md"), ("restore", "--version", "1")] {
        let output = server
            .run(&[
                "knowledge",
                verb,
                &knowledge_key(1),
                "--space",
                space,
                flag,
                value,
                "--json",
            ])
            .await;
        assert_eq!(output.status.code(), Some(4));
        assert!(output.stdout.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stderr).ok(),
            Some(
                json!({"code":"not_found.generic","exit_code":4,"detail":"It doesn't exist or you don't have access."})
            )
        );
        assert!(
            server.credentials()["pending"]
                .as_array()
                .is_some_and(Vec::is_empty)
        );
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "Fixture assertions inspect the proposal ID and refusal document."
)]
async fn assert_sponsor_cannot_revise(server: &Server, space: &str, person_request: &Value) {
    assert_eq!(
        person_request["proposals"][0]["rationale"],
        "Publish the agent guide"
    );
    let refusal = server
        .run_as(
            SECOND_USERNAME,
            &[
                "request",
                "revise",
                &request_key(1),
                "--space",
                space,
                "--proposal-id",
                person_request["proposals"][0]["id"].as_str().unwrap(),
                "--content",
                "Sponsor edit",
                "--json",
            ],
        )
        .await;
    assert_eq!(refusal.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&refusal.stderr).unwrap()["code"],
        "access.role_not_allowed"
    );
}

#[tokio::test]
async fn request_approve_gives_link_and_approves_nothing_when_request_is_approval() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Release agent").await;
    let task = create_task(&server, &space, &agent, "Release").await;
    let approval = ask_approval_request(&server, &space, &agent, Some(&task)).await;
    let key = approval["key"].as_str().unwrap();
    let address = format!("{}/team/{space}/requests/{key}", server.url);
    let output = server
        .run(&["request", "approve", "--json", key, "--space", &space])
        .await;
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(body(&output)["outcome"], "waiting");
    assert_eq!(body(&output)["destination"], address);
    let shown = show_person_request(&server, &space, key).await;
    assert_eq!(shown["status"], "pending");

    server.web_approve(&space, key).await;
    let output = server
        .run(&["request", "approve", key, "--space", &space])
        .await;
    let resolved = show_person_request(&server, &space, key).await;
    assert_decision_receipt(&output, &resolved, "approved", "");
    assert_eq!(resolved["resolution"]["decision"], "approve_request");

    let linked = ask_approval_request(&server, &space, &agent, None).await;
    let link = linked["short_link"].as_str().unwrap();
    let output = server.run(&["request", "approve", "--json", link]).await;
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(body(&output)["short_link"], link);
    let linked_key = linked["key"].as_str().unwrap();
    server.web_approve(&space, linked_key).await;
    for action in ["approve", "show"] {
        assert_link_prints_as_key(&server, &space, &linked, action).await;
    }

    let by_key = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&by_key);
    let task_key = task["key"].as_str().unwrap();
    let focused = format!("{}/team/{space}/tasks/{task_key}?request={key}", server.url);
    for link in [&address, &focused] {
        let shown = server.run(&["request", "show", link]).await;
        assert_success(&shown);
        assert_eq!(shown.stdout, by_key.stdout);
    }
}

#[tokio::test]
async fn request_approve_and_decline_take_id_of_request_outside_space() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let agent = server.agent("Release agent").await;
    let approved = ask_approval_request(server, &space, &agent, None).await;
    let declined = ask_approval_request(server, &space, &agent, None).await;
    proxy.fault.store(SPACE_LESS_REQUEST, Ordering::SeqCst);
    let [approve_key, decline_key] = [&approved, &declined].map(|asked| asked["key"].as_str());
    let id = approved["id"].as_str().unwrap();
    let output = server.run(&["request", "approve", "--json", id]).await;
    assert_eq!(output.status.code(), Some(5));
    let link = body(&output)["destination"].clone();
    let page = format!("/team/{space}/requests/{}", approve_key.unwrap());
    assert!(link.as_str().unwrap().ends_with(&page), "{link}");
    let id = declined["id"].as_str().unwrap();
    let output = server.run(&["request", "decline", id]).await;
    assert_success(&output);
    let printed = String::from_utf8_lossy(&output.stdout);
    let named = declined["short_link"].as_str().unwrap();
    assert!(
        printed.starts_with(&format!("{named} declined")),
        "{printed}"
    );
    proxy.fault.store(0, Ordering::SeqCst);
    for (key, status) in [(approve_key, "pending"), (decline_key, "resolved")] {
        let shown = show_person_request(server, &space, key.unwrap()).await;
        assert_eq!(shown["status"], status);
    }
}

#[tokio::test]
async fn request_decline_declines_approval_with_optional_reason() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Release agent").await;
    for reason in [None, Some("Not now")] {
        let approval = ask_approval_request(&server, &space, &agent, None).await;
        let key = approval["key"].as_str().unwrap();
        let mut arguments = vec!["request", "decline", key, "--space", &space];
        if let Some(reason) = reason {
            arguments.extend(["--reason", reason]);
        }
        let output = server.run(&arguments).await;
        let shown = show_person_request(&server, &space, key).await;
        let suffix = reason.map_or(String::new(), |text| format!(": {text}"));
        assert_decision_receipt(&output, &shown, "declined", &suffix);
        assert_eq!(shown["resolution"]["outcome"], reason.unwrap_or("Declined"));
        let repeated = server.run(&output_args("json", &arguments)).await;
        assert_success(&repeated);
        assert_eq!(done_body(&repeated), shown);
    }
    let linked = ask_approval_request(&server, &space, &agent, None).await;
    assert_link_prints_as_key(&server, &space, &linked, "decline").await;
}

#[tokio::test]
async fn open_prints_request_then_its_task_by_short_link() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Release agent").await;
    let task = create_task(&server, &space, &agent, "Release").await;
    let approval = ask_approval_request(&server, &space, &agent, Some(&task)).await;
    let link = approval["short_link"].as_str().unwrap();
    let opened = server.run(&["open", link]).await;
    assert_success(&opened);
    let key = approval["key"].as_str().unwrap();
    let by_key = server.run(&["open", key, "--space", &space]).await;
    assert_eq!(opened.stdout, by_key.stdout);
    let request = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&request);
    let task_key = task["key"].as_str().unwrap();
    let task = server
        .run(&["task", "show", task_key, "--space", &space])
        .await;
    assert_success(&task);
    assert!(opened.stdout.starts_with(&request.stdout));
    assert!(opened.stdout.ends_with(&task.stdout));
}

#[tokio::test]
async fn request_commands_take_link_of_request_outside_space() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let agent = server.agent("Release agent").await;
    let approved = ask_approval_request(server, &space, &agent, None).await;
    let declined = ask_approval_request(server, &space, &agent, None).await;
    let question = ask_question_request(server, &space, &agent).await;
    proxy.fault.store(SPACE_LESS_REQUEST, Ordering::SeqCst);
    let link = approved["short_link"].as_str().unwrap();
    for command in [&["open"] as &[&str], &["request", "show"]] {
        let shown = server.run(&[command, &[link]].concat()).await;
        assert_success(&shown);
        assert!(String::from_utf8_lossy(&shown.stdout).contains(link));
    }
    let output = server.run(&["request", "approve", "--json", link]).await;
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(body(&output)["short_link"], link);
    server
        .web_approve(&space, approved["key"].as_str().unwrap())
        .await;
    for (request, action, answer, verb) in [
        (&approved, "approve", &[] as &[&str], "approved"),
        (&declined, "decline", &[], "declined"),
        (&question, "answer", &["Tuesday"], "answered"),
    ] {
        let link = request["short_link"].as_str().unwrap();
        let output = server
            .run(&[&["request", action, link], answer].concat())
            .await;
        assert_success(&output);
        let receipt = String::from_utf8_lossy(&output.stdout);
        assert!(
            receipt.starts_with(&format!("{link} {verb} by ")),
            "{receipt}"
        );
    }
}

/// `request <action>` prints the same with the request's short link as with its key.
async fn assert_link_prints_as_key(server: &Server, space: &str, request: &Value, action: &str) {
    let link = request["short_link"].as_str().unwrap_or_default();
    let by_link = server.run(&["request", action, link]).await;
    assert_success(&by_link);
    let key = request["key"].as_str().unwrap_or_default();
    let by_key = server
        .run(&["request", action, key, "--space", space])
        .await;
    assert_success(&by_key);
    assert_eq!(by_link.stdout, by_key.stdout);
}

#[tokio::test]
async fn request_approve_refuses_request_that_isnt_approval_or_single_proposal() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Writer").await;
    let question = ask_question_request(&server, &space, &agent).await;
    let task = create_task(&server, &space, &agent, "Draft batch").await;
    let batch = server.json(Method::POST, &format!("{}/knowledge/propose", space_path(&space)),
        json!({"task_id":task["task_id"],"proposals":[
            {"action":"create","path":"a.md","summary":"A","content":"A","rationale":"Publish A"},
            {"action":"create","path":"b.md","summary":"B","content":"B","rationale":"Publish B"}
        ]}), agent["access_token"].as_str()).await;
    assert_eq!(batch["requests"].as_array().unwrap().len(), 1);
    assert_eq!(
        batch["requests"][0]["proposals"].as_array().unwrap().len(),
        2
    );
    for (request, sentence) in [
        (&question, "is a question. Use lorebay request answer."),
        (
            &batch["requests"][0],
            "is a Knowledge proposal. Use lorebay knowledge approve or lorebay knowledge decline.",
        ),
    ] {
        let key = request["key"].as_str().unwrap();
        for action in ["approve", "decline"] {
            let problem =
                assert_request_decision_failure(&server, &space, key, action, "validation.failed")
                    .await;
            assert_eq!(problem["errors"][0]["detail"], format!("{key} {sentence}"));
        }
        assert_eq!(
            show_person_request(&server, &space, key).await["status"],
            "pending"
        );
    }
}

#[tokio::test]
async fn request_decide_reports_closed_approval_sentence() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Release agent").await;
    let decided = ask_approval_request(&server, &space, &agent, None).await;
    let key = decided["key"].as_str().unwrap();
    server.web_approve(&space, key).await;
    let withdrawn = ask_approval_request(&server, &space, &agent, None).await;
    let withdrawn_key = withdrawn["key"].as_str().unwrap();
    server
        .json(
            Method::POST,
            &format!("{}/requests/{withdrawn_key}/withdraw", space_path(&space)),
            json!({}),
            agent["access_token"].as_str(),
        )
        .await;
    let task = create_task(&server, &space, &agent, "Release").await;
    change_task(
        &server,
        &task,
        &agent,
        json!({"result":{"headline":"First"}}),
    )
    .await;
    let stale = ask_approval_request(&server, &space, &agent, Some(&task)).await;
    change_task(
        &server,
        &task,
        &agent,
        json!({"result":{"headline":"Second"}}),
    )
    .await;
    for (request, action, code) in [
        (&decided, "decline", "request.already_decided"),
        (&withdrawn, "approve", "request.already_withdrawn"),
        (&stale, "approve", "request.already_stale"),
        (&stale, "decline", "request.already_stale"),
    ] {
        let key = request["key"].as_str().unwrap();
        assert_request_decision_failure(&server, &space, key, action, code).await;
        let shown = show_person_request(&server, &space, key).await;
        assert_eq!(
            shown["status"],
            if code.ends_with("decided") {
                "resolved"
            } else if code.ends_with("withdrawn") {
                "withdrawn"
            } else {
                "stale"
            }
        );
    }
    assert_stale_request_show(&server, &space, stale["key"].as_str().unwrap()).await;
}

#[tokio::test]
async fn request_decide_decides_single_knowledge_proposal_by_key() {
    let (server, space) = knowledge_context().await;
    let proposal = create_person_request(&server, &space, "guide.md", "Guide", "Published").await;
    let key = proposal["key"].as_str().unwrap();
    let review = person_request_json(&server, &["show", key, "--space", &space]).await;
    let mark = review["approval_version"].as_str().unwrap();
    let output = server
        .run(&[
            "request",
            "approve",
            key,
            "--space",
            &space,
            "--version",
            mark,
        ])
        .await;
    let shown = show_person_request(&server, &space, key).await;
    assert_decision_receipt(&output, &shown, "approved", "");
    assert_eq!(shown["status"], "resolved");
    assert_eq!(
        show_entry(&server, &space, "guide.md").await["content"],
        "Published"
    );
    let declined = create_person_request(&server, &space, "declined.md", "Draft", "Draft").await;
    let key = declined["key"].as_str().unwrap();
    let output = server
        .run(&["request", "decline", key, "--space", &space, "--json"])
        .await;
    assert_success(&output);
    assert_eq!(
        show_person_request(&server, &space, key).await["proposals"][0]["reject_reason"],
        Value::Null
    );
    let declined = create_person_request(&server, &space, "reason.md", "Draft", "Draft").await;
    let key = declined["key"].as_str().unwrap();
    let output = server
        .run(&[
            "request",
            "decline",
            key,
            "--space",
            &space,
            "--reason",
            "not_needed",
            "--text",
            "Not now",
        ])
        .await;
    let shown = show_person_request(&server, &space, key).await;
    assert_decision_receipt(&output, &shown, "declined", ": Not needed: Not now");
    assert_eq!(shown["proposals"][0]["status"], "rejected");
    assert_eq!(
        shown["proposals"][0]["reject_reason"],
        "Not needed: Not now"
    );
    assert_duplicate_decline_and_approval_flag_refusal(&server, &space).await;
    assert_json_request_decline(&server, &space).await;
    contributor(&server, &space).await;
    assert_own_request_approval_refused(&server, &space).await;
}

#[tokio::test]
async fn request_answer_records_text_and_replays_receipt() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Release agent").await;
    let question = ask_request(
        &server,
        &space,
        &agent,
        (
            "ask",
            json!({"question":"Which release?", "options":[{"label":"Stable"}]}),
        ),
    )
    .await;
    let key = question["key"].as_str().unwrap();
    let arguments = ["request", "answer", key, "Next release", "--space", &space];
    let output = server.run(&arguments).await;
    assert_success(&output);
    let shown = show_person_request(&server, &space, key).await;
    assert_eq!(shown["status"], "resolved");
    assert_eq!(shown["resolution"]["decision"], "answer_request");
    assert_eq!(shown["resolution"]["outcome"], "Next release");
    assert_decision_receipt(&output, &shown, "answered", ": Next release");
    let repeated = server.run(&output_args("json", &arguments)).await;
    assert_success(&repeated);
    assert_eq!(done_body(&repeated), shown);
    assert_decision_receipt(
        &server.run(&arguments).await,
        &shown,
        "answered",
        ": Next release",
    );
    assert_request_command_failure(
        &server,
        &["request", "answer", key, "Other", "--space", &space],
        "request.already_decided",
    )
    .await;
    assert_eq!(
        show_person_request(&server, &space, key).await["resolution"],
        shown["resolution"]
    );
}

#[tokio::test]
async fn request_answer_records_option_and_resumes_after_last_request() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Release agent").await;
    let task = create_task(&server, &space, &agent, "Release").await;
    let first = ask_request(&server, &space, &agent, ("ask", json!({"question":"Which release?", "task_id":task["task_id"], "wait":true,"options":[{"label":"Stable"}]}))).await;
    let last = ask_request(
        &server,
        &space,
        &agent,
        (
            "ask",
            json!({"question":"When?", "task_id":task["task_id"], "wait":true}),
        ),
    )
    .await;
    let arguments = [
        "request",
        "answer",
        first["id"].as_str().unwrap(),
        "--option",
        first["words"]["options"][0]["id"].as_str().unwrap(),
        "--json",
    ];
    let output = server.run(&arguments).await;
    assert_success(&output);
    let shown = show_person_request(&server, &space, first["key"].as_str().unwrap()).await;
    assert_eq!(shown["resolution"]["outcome"], "Stable");
    assert_eq!(done_body(&output), shown);
    assert_eq!(done_body(&server.run(&arguments).await), shown);
    let read = [
        "task",
        "show",
        task["key"].as_str().unwrap(),
        "--space",
        &space,
        "--json",
    ];
    assert_eq!(body(&server.run(&read).await)["state"], "waiting");
    assert_success(
        &server
            .run(&[
                "request",
                "answer",
                last["key"].as_str().unwrap(),
                "Tomorrow",
                "--space",
                &space,
            ])
            .await,
    );
    assert_eq!(body(&server.run(&read).await)["state"], "working");
}

#[tokio::test]
async fn request_show_prints_question_in_its_words() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Writer").await;
    let input = json!({"question":"Which release?\nStatus: answered","options":[{"label":"Hold"}]});
    let asked = ask_request(&server, &space, &agent, ("ask", input)).await;
    let key = asked["key"].as_str().unwrap();
    let option = asked["words"]["options"][0]["id"].as_str().unwrap();
    let output = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    let question = "\nQuestion: Which release?\n  Status: answered\n";
    assert!(text.contains(question), "{text}");
    assert!(
        text.contains(&format!("\nOption: Hold · {option}\n")),
        "{text}"
    );
}

#[tokio::test]
async fn request_show_says_where_approval_is_clicked() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Writer").await;
    let value = json!({"name":"Amount","value":"40 EUR\nStatus: approved"});
    let input = json!({"action":"Pay the invoice","values":[value]});
    let asked = ask_request(&server, &space, &agent, ("ask-approval", input)).await;
    let key = asked["key"].as_str().unwrap();
    let output = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    let action = "\nAsks to do, in its own words: Pay the invoice\n";
    assert!(text.contains(action), "{text}");
    let values = "\n  Amount: 40 EUR\n    Status: approved\n";
    assert!(text.contains(values), "{text}");
    let link = format!("{}/team/{space}/requests/{key}", server.url);
    let note = format!("\nNote: Only a click in your browser approves {key}: {link}.");
    assert!(text.contains(&note), "{text}");
    assert!(!text.contains("request approve"), "{text}");
}

#[tokio::test]
async fn request_show_names_renamed_space_when_approval_archives_it() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Writer").await;
    let token = agent["access_token"].as_str();
    let path = format!("{}/archive", space_path(&space));
    let asked = server.json(Method::POST, &path, json!({}), token).await;
    let person = server.credentials();
    let token = person["access_token"].as_str();
    let renamed = json!({"name":"Crew"});
    server
        .json(Method::PATCH, &space_path(&space), renamed, token)
        .await;
    let id = asked["request_id"].as_str().unwrap();
    let output = server
        .run(&["request", "show", id, "--space", &space])
        .await;
    assert_success(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("\nSpace: Crew\n"), "{text}");
}

#[tokio::test]
async fn request_answer_refuses_wrong_kind() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Release agent").await;
    let approval = ask_approval_request(&server, &space, &agent, None).await;
    let proposal = create_person_request(&server, &space, "answer.md", "Draft", "Draft").await;
    let key = approval["key"].as_str().unwrap();
    let answered_approval = format!(
        "{key} is an Approval. Only a click in your browser approves it: {}/team/{space}/requests/{key}. To decline it, use lorebay request decline.",
        server.url
    );
    let answered_proposal = format!(
        "{} is a Knowledge proposal. Use lorebay knowledge approve or lorebay knowledge decline.",
        proposal["key"].as_str().unwrap()
    );
    for (request, sentence) in [
        (&approval, answered_approval.as_str()),
        (&proposal, answered_proposal.as_str()),
    ] {
        let key = request["key"].as_str().unwrap();
        let problem = assert_request_command_failure(
            &server,
            &["request", "answer", key, "Yes", "--space", &space],
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["detail"], sentence);
        assert_eq!(
            show_person_request(&server, &space, key).await["status"],
            "pending"
        );
    }
}

#[tokio::test]
async fn request_answer_refuses_ambiguous_input_and_wrong_person() {
    let (server, space) = knowledge_context().await;
    contributor(&server, &space).await;
    let agent = server.agent("Release agent").await;
    let question = ask_question_request(&server, &space, &agent).await;
    let key = question["key"].as_str().unwrap();
    for parts in [vec![], vec!["Yes", "--option", "option-id"]] {
        let mut arguments = vec!["request", "answer", key, "--space", &space];
        arguments.extend(parts);
        assert_usage(&server.run(&output_args("json", &arguments)).await);
    }
    let output = server
        .run_as(
            SECOND_USERNAME,
            &["request", "answer", key, "Yes", "--space", &space, "--json"],
        )
        .await;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stderr).unwrap()["code"],
        "request.not_decider"
    );
    assert_eq!(
        show_person_request(&server, &space, key).await["status"],
        "pending"
    );
}

async fn assert_stale_request_show(server: &Server, space: &str, approval_key: &str) {
    let stale_human = server
        .run(&["request", "show", approval_key, "--space", space])
        .await;
    assert_success(&stale_human);
    let stale_text = String::from_utf8_lossy(&stale_human.stdout);
    assert!(stale_text.contains("Status: stale\n"), "{stale_text}");
    assert!(!stale_text.contains("Entry was removed"), "{stale_text}");
    create_entry(server, space, "stale-guide.md", "Stale", "Body").await;
    let stale_proposal = person_request_json(
        server,
        &[
            "change",
            "stale-guide.md",
            "--version",
            "1",
            "--space",
            space,
            "--content",
            "Updated",
        ],
    )
    .await;
    let proposal_key = stale_proposal["key"].as_str().unwrap_or_default();
    assert_success(
        &server
            .run(&[
                "knowledge",
                "remove",
                "stale-guide.md",
                "--space",
                space,
                "--version",
                "1",
                "--yes",
            ])
            .await,
    );
    let shown = show_person_request(server, space, proposal_key).await;
    let human = server
        .run(&["request", "show", proposal_key, "--space", space])
        .await;
    assert_person_request_fields(&human, &shown, "stale-guide.md");
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("Status: Entry was removed\n"), "{text}");
}

async fn assert_duplicate_decline_and_approval_flag_refusal(server: &Server, space: &str) {
    let duplicate = create_person_request(server, space, "duplicate.md", "Draft", "Draft").await;
    let duplicate_key = duplicate["key"].as_str().unwrap_or_default();
    let duplicate_id = duplicate["proposals"][0]["id"].as_str().unwrap_or_default();
    let duplicate_hash = duplicate["proposals"][0]["hash"]
        .as_str()
        .unwrap_or_default();
    let declined = server
        .run(&[
            "knowledge",
            "decline",
            duplicate_id,
            "--space",
            space,
            "--reason",
            "duplicate",
            "--duplicate-of",
            &knowledge_key(1),
            "--hash",
            duplicate_hash,
            "--json",
        ])
        .await;
    assert_success(&declined);
    let shown = show_person_request(server, space, duplicate_key).await;
    assert_eq!(shown["proposals"][0]["status"], "rejected");
    assert_eq!(
        shown["proposals"][0]["reject_reason"],
        "Duplicate of guide.md"
    );
    let agent = server.agent("Release agent").await;
    let approval = ask_approval_request(server, space, &agent, None).await;
    let approval_key = approval["key"].as_str().unwrap_or_default();
    for flag in ["--text", "--duplicate-of"] {
        let refused = server
            .run(&[
                "request",
                "decline",
                approval_key,
                "--space",
                space,
                flag,
                "No",
                "--json",
            ])
            .await;
        assert_usage(&refused);
    }
}

#[tokio::test]
async fn request_approve_hands_off_agent_join_without_wait_and_refuses_non_lead() {
    let server = team().await;
    let space = create(&server, "Approve join").await;
    contributor(&server, &space).await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    let (agent_id, key, req_id) = server.pending_agent_join(&space, "Join request").await;
    let team_id = body(&server.run(&["namespace", "show", "team", "--json"]).await)["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let inbox = format!("{}/inbox?namespace={team_id}", server.url);
    for args in [
        vec!["request", "approve", &key, "--space", &space, "--no-wait"],
        vec!["request", "approve", &req_id, "--no-wait", "--json"],
    ] {
        let output = server.run(&args).await;
        assert_eq!(output.status.code(), Some(5));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(&inbox), "{stderr}");
        if args.contains(&"--json") {
            assert_eq!(body(&output)["outcome"], "waiting");
            assert_eq!(body(&output)["destination"], inbox);
            assert_eq!(body(&output)["request_id"], req_id);
        } else {
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                stdout.contains(&format!("Destination: {inbox}")),
                "{stdout}"
            );
        }
    }
    assert_eq!(
        show_person_request(&server, &space, &key).await["status"],
        "pending"
    );
    let refused = server
        .run_as(
            SECOND_USERNAME,
            &["request", "approve", &key, "--space", &space, "--json"],
        )
        .await;
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("access.role_not_allowed"));
    server.web_decide_agent(&agent_id, &space, "ok").await;
    assert_already_approved_join(&server, &space, &key).await;
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn request_approve_agent_join_opens_inbox_and_polls_until_web_ok() {
    let server = team().await;
    let space = create(&server, "Approve poll").await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    let (opener, marker) = server.browser_opener();
    let team_id = body(&server.run(&["namespace", "show", "team", "--json"]).await)["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let inbox = format!("{}/inbox?namespace={team_id}", server.url);
    for (index, name) in ["Approve key", "Approve uuid"].into_iter().enumerate() {
        let _ = fs::remove_file(&marker);
        let (agent_id, key, req_id) = server.pending_agent_join(&space, name).await;
        let args = if index == 0 {
            vec!["request", "approve", &key, "--space", &space]
        } else {
            vec!["request", "approve", &req_id]
        };
        let child = server.cli(&args).env("BROWSER", &opener).spawn().unwrap();
        assert_eq!(server.wait_for_browser_url(&marker).await, inbox);
        server.web_decide_agent(&agent_id, &space, "ok").await;
        let output = timeout(WAIT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_success(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("{key} approved by ")) && stdout.contains(" · on the web · "),
            "{stdout}"
        );
    }
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn request_approve_agent_join_exits_five_when_no_browser_is_available() {
    let server = team().await;
    let space = create(&server, "Approve no browser").await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    let (_, key, req_id) = server.pending_agent_join(&space, "No browser req").await;
    let output = server
        .run(&["request", "approve", &key, "--space", &space])
        .await;
    assert_eq!(output.status.code(), Some(5));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("Request ID: {req_id}")),
        "{stdout}"
    );
    assert_eq!(
        show_person_request(&server, &space, &key).await["status"],
        "pending"
    );
}

async fn assert_already_approved_join(server: &Server, space: &str, key: &str) {
    let shown = show_person_request(server, space, key).await;
    let already = server
        .run(&["request", "approve", key, "--space", space, "--json"])
        .await;
    assert_success(&already);
    assert_eq!(body(&already), shown);
    assert_eq!(body(&already)["status"], "resolved");
    assert_eq!(body(&already)["resolution"]["decision"], "ok_agent");
    let already_human = server
        .run(&["request", "approve", key, "--space", space])
        .await;
    assert_decision_receipt(&already_human, &shown, "approved", "");
}

#[expect(
    clippy::unwrap_used,
    reason = "Fixture helper reads the pending join request JSON fields."
)]
async fn latest_pending_agent_join(server: &Server, space: &str) -> Value {
    let list = server
        .run(&[
            "request", "list", "--space", space, "--status", "pending", "--json",
        ])
        .await;
    assert_success(&list);
    list_items(&list)
        .into_iter()
        .find(|row| row["kind"] == "approval" && row["agent_join"].is_object())
        .unwrap()
}

#[expect(
    clippy::unwrap_used,
    reason = "Fixture helper reads join-prompt code from JSON."
)]
async fn rejoin_agent(server: &Server, space: &str, name: &str, tokens: &Value) -> Value {
    let prompt = server.run(&["space", "join-prompt", space, "--json"]).await;
    assert_success(&prompt);
    let join_code = body(&prompt)["join_code"].as_str().unwrap().to_owned();
    let joined = server
        .json(
            Method::POST,
            &format!("{}/join", space_path(space)),
            json!({"name": name, "code": join_code}),
            tokens["access_token"].as_str(),
        )
        .await;
    assert_eq!(joined["outcome"], "waiting");
    latest_pending_agent_join(server, space).await
}

#[expect(
    clippy::unwrap_used,
    reason = "Fixture helper extracts request key and ID from JSON."
)]
async fn assert_withdrawn_rejoin_refused(
    server: &Server,
    space: &str,
    tokens: &Value,
    first: &Value,
) -> Value {
    let first_key = first["key"].as_str().unwrap();
    let first_id = first["id"].as_str().unwrap();
    server
        .json(
            Method::POST,
            &format!("{}/requests/{first_key}/withdraw", space_path(space)),
            json!({}),
            tokens["access_token"].as_str(),
        )
        .await;
    let second = rejoin_agent(server, space, "Rejoin agent", tokens).await;
    let second_key = second["key"].as_str().unwrap();
    let second_id = second["id"].as_str().unwrap();
    assert_ne!(second_id, first_id);
    for args in [
        vec![
            "request",
            "approve",
            first_key,
            "--space",
            space,
            "--no-wait",
        ],
        vec!["request", "approve", first_id, "--no-wait"],
    ] {
        let problem =
            assert_request_command_failure(server, &args, "request.already_withdrawn").await;
        assert!(
            !problem.to_string().contains(second_key) && !problem.to_string().contains(second_id),
            "{problem}"
        );
    }
    assert_eq!(
        show_person_request(server, space, second_key).await["status"],
        "pending"
    );
    second
}

#[expect(
    clippy::unwrap_used,
    reason = "Fixture helper reads request key and error detail."
)]
async fn assert_declined_rejoin_refused(
    server: &Server,
    space: &str,
    tokens: &Value,
    agent_id: &str,
    second_key: &str,
) -> Value {
    server.web_decide_agent(agent_id, space, "decline").await;
    let third = rejoin_agent(server, space, "Rejoin agent", tokens).await;
    let third_key = third["key"].as_str().unwrap();
    let declined_problem = assert_request_command_failure(
        server,
        &[
            "request",
            "approve",
            second_key,
            "--space",
            space,
            "--no-wait",
        ],
        "request.already_decided",
    )
    .await;
    assert!(
        declined_problem["detail"]
            .as_str()
            .unwrap()
            .contains("declined"),
        "{declined_problem}"
    );
    assert_eq!(
        show_person_request(server, space, third_key).await["status"],
        "pending"
    );
    third
}

#[tokio::test]
async fn request_approve_reports_closed_agent_join_after_rejoin_without_handoff() {
    let server = team().await;
    let space = create(&server, "Rejoin approve").await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    let agent_tokens = server.agent("Rejoin agent").await;
    let first = latest_pending_agent_join(&server, &space).await;
    let agent_id = first["requester_agent_id"].as_str().unwrap().to_owned();
    let second = assert_withdrawn_rejoin_refused(&server, &space, &agent_tokens, &first).await;
    let second_key = second["key"].as_str().unwrap().to_owned();
    let third =
        assert_declined_rejoin_refused(&server, &space, &agent_tokens, &agent_id, &second_key)
            .await;
    let third_key = third["key"].as_str().unwrap().to_owned();

    server.web_decide_agent(&agent_id, &space, "ok").await;
    assert_success(
        &server
            .run(&["agent", "remove", &agent_id, "--space", &space, "--yes"])
            .await,
    );
    let fourth = rejoin_agent(&server, &space, "Rejoin agent", &agent_tokens).await;
    let fourth_id = fourth["id"].as_str().unwrap().to_owned();
    assert_already_approved_join(&server, &space, &third_key).await;

    let current = server
        .run(&[
            "request",
            "approve",
            fourth["key"].as_str().unwrap(),
            "--space",
            &space,
            "--no-wait",
            "--json",
        ])
        .await;
    assert_eq!(current.status.code(), Some(5));
    assert_eq!(body(&current)["request_id"], fourth_id);
}

#[tokio::test]
async fn request_list_show_and_decide_read_join_as_approval() {
    let server = team().await;
    let space = create(&server, "Join approval CLI").await;
    contributor(&server, &space).await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    let (_, key, req_id) = server.pending_agent_join(&space, "CLI Join").await;
    let listed = server
        .run(&["request", "list", "--space", &space, "--json"])
        .await;
    assert_success(&listed);
    let row = list_items(&listed)
        .into_iter()
        .find(|r| r["id"] == req_id)
        .unwrap();
    assert_eq!(row["kind"], "approval");
    assert_eq!(row["words"]["values"][2]["name"], "Tool");
    let shown = show_person_request(&server, &space, &key).await;
    assert_eq!(shown["kind"], "approval");
    assert!(
        shown["words"]["action"]
            .as_str()
            .unwrap()
            .contains("CLI Join's request to work in")
    );
    let handoff = server
        .run(&["request", "approve", &key, "--space", &space, "--no-wait"])
        .await;
    assert_eq!(handoff.status.code(), Some(5));
    let refused_decline = server
        .run_as(
            SECOND_USERNAME,
            &["request", "decline", &key, "--space", &space, "--json"],
        )
        .await;
    assert_eq!(refused_decline.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused_decline.stderr).contains("access.role_not_allowed"));
    let bad_reason = server
        .run(&[
            "request", "decline", &key, "--space", &space, "--reason", "No", "--json",
        ])
        .await;
    assert_eq!(bad_reason.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad_reason.stderr).contains("validation.failed"));
    let declined = server
        .run(&["request", "decline", &key, "--space", &space, "--json"])
        .await;
    assert_success(&declined);
    let shown_after = show_person_request(&server, &space, &key).await;
    assert_eq!(shown_after["status"], "resolved");
    assert_eq!(shown_after["resolution"]["decision"], "decline_agent");
}

#[tokio::test]
async fn request_list_prints_waiting_on_you_across_spaces() {
    let (server, first) = knowledge_context().await;
    let second = create(&server, "Build").await;
    let agent = server.agent("Harbor").await;
    ask_question_request(&server, &first, &agent).await;
    ask_approval_request(&server, &second, &agent, None).await;
    let waiting = waiting_on_you(&server).await;
    assert_eq!(
        waiting["head"]["by_verb"],
        json!({"answer": 1, "approve": 1, "review": 0, "decide": 0})
    );
    let text = server.run(&["request", "list"]).await;
    assert_success(&text);
    assert!(text.stderr.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&text.stdout),
        format!(
            "2 requests wait on you in Team: 1 to answer · 1 to approve\n{} blocking · oldest 1 min\n{}",
            waiting["head"]["blocking"],
            waiting_table(&waiting),
        )
    );
    let json = server.run(&["request", "list", "--json"]).await;
    assert_success(&json);
    let mut expected = waiting["items"].as_array().unwrap().clone();
    expected.push(json!({"head": waiting["head"]}));
    assert_eq!(list_items(&json), expected);
}

#[tokio::test]
async fn request_list_pages_waiting_on_you() {
    let (server, space) = knowledge_context().await;
    let agent = server.agent("Harbor").await;
    for _ in 0..26 {
        ask_question_request(&server, &space, &agent).await;
    }
    for mode in ["human", "json"] {
        let first = server.run(&output_args(mode, &["request", "list"])).await;
        assert_success(&first);
        let next = if mode == "json" {
            next_command(&first).unwrap()
        } else {
            String::from_utf8(first.stderr.clone()).unwrap()
        };
        assert!(next.contains("lorebay request list --namespace 'team' --after '"));
        let last = run_list_hint(&server, &next).await;
        assert_success(&last);
        if mode == "json" {
            let pages = [list_items(&first), list_items(&last)];
            assert_eq!(pages.each_ref().map(Vec::len), [26, 2]);
            assert_eq!(pages[0][25]["head"]["total"], 26);
            assert_eq!(pages[1][1]["head"]["total"], 26);
        } else {
            for (page, rows) in [(&first, 25), (&last, 1)] {
                let text = String::from_utf8_lossy(&page.stdout);
                assert!(text.starts_with("26 requests wait on you in Team: 26 to answer\n"));
                assert_eq!(text.lines().count(), rows + 3);
            }
        }
    }
}

#[tokio::test]
async fn request_list_says_nothing_waits() {
    let server = Server::start().await;
    server.login().await;
    let text = server.run(&["request", "list"]).await;
    assert_success(&text);
    assert_eq!(
        String::from_utf8_lossy(&text.stdout),
        "Nothing is waiting on you in Team.\n"
    );
    let json = server.run(&["request", "list", "--json"]).await;
    assert_success(&json);
    assert_eq!(
        list_items(&json),
        [json!({"head": waiting_on_you(&server).await["head"]})]
    );
    for filter in [["--status", "pending"], ["--keyword", "release"]] {
        let arguments = [&["request", "list", "--json"][..], &filter].concat();
        assert_usage(&server.run(&arguments).await);
    }
}

async fn waiting_on_you(server: &Server) -> Value {
    server
        .json(
            Method::GET,
            &api("/namespaces/team/requests"),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require each request's row fields."
)]
fn waiting_table(waiting: &Value) -> String {
    let mut table = "Key\tSpace\tTo do\tAsk\tBlocking\tAsked by\n".to_owned();
    for item in waiting["items"].as_array().unwrap() {
        let blocking = if item["blocking"].as_bool().unwrap() {
            "yes"
        } else {
            "no"
        };
        table.push_str(&format!(
            "{}\t{}\t{}\t{}\t{blocking}\t{}\n",
            item["key"].as_str().unwrap(),
            item["space"]["slug"].as_str().unwrap(),
            item["verb"].as_str().unwrap(),
            item["words"]["question"]
                .as_str()
                .or_else(|| item["words"]["action"].as_str())
                .unwrap(),
            item["asker"]["name"].as_str().unwrap(),
        ));
    }
    table
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the spawned CLI output and created record fields."
)]
async fn setup_rationale_agent(session: &str) -> (Server, String, String, Vec<(String, String)>) {
    let (server, space) = knowledge_context().await;
    let entry = create_entry(&server, &space, "guide.md", "Summary", "Initial").await;
    let key = entry["key"].as_str().unwrap().to_owned();
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        session,
    )
    .await;
    (server, space, key, env)
}

fn rationale_commands<'a>(
    space: &'a str,
    key: &'a str,
    path: &'a str,
    rationale: Option<&'a str>,
) -> [Vec<&'a str>; 3] {
    let mut create_cmd = vec![
        "request",
        "create",
        path,
        "--space",
        space,
        "--summary",
        "S",
        "--content",
        "C",
        "--json",
    ];
    let mut change_cmd = vec![
        "request",
        "change",
        key,
        "--space",
        space,
        "--version",
        "1",
        "--content",
        "C2",
        "--json",
    ];
    let mut delete_cmd = vec![
        "request",
        "delete",
        key,
        "--space",
        space,
        "--version",
        "1",
        "--json",
    ];
    if let Some(text) = rationale {
        for cmd in [&mut create_cmd, &mut change_cmd, &mut delete_cmd] {
            cmd.extend(["--rationale", text]);
        }
    }
    [create_cmd, change_cmd, delete_cmd]
}

async fn run_rationale_step(
    server: &Server,
    env: &[(String, String)],
    mut args: Vec<&str>,
    rationale: &str,
) -> Value {
    args.extend(["--rationale", rationale, "--json"]);
    let out = run_shell(server, env, &args).await;
    assert_success(&out);
    let submission = parent_submission(done_body(&out));
    assert_eq!(submission["proposals"][0]["rationale"], rationale);
    assert_eq!(submission["proposals"][0]["requester_agent_name"], "Harbor");
    submission
}

#[tokio::test]
async fn request_show_names_the_agent_that_revised() {
    let (server, space, _, env) = setup_rationale_agent("revised-by").await;
    let [create, ..] = rationale_commands(&space, "K-1", "a.md", Some("Why"));
    assert_success(&run_shell(&server, &env, &create).await);
    let proposal = request_proposal_id(&server, &space, "R-1").await;
    let revise = [
        "request",
        "revise",
        "R-1",
        "--proposal-id",
        &proposal,
        "--space",
        &space,
        "--content",
        "C2",
        "--json",
    ];
    assert_success(&run_shell(&server, &env, &revise).await);

    let shown = server
        .run(&["request", "show", "R-1", "--space", &space])
        .await;

    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("\nRevised by: Harbor\n"), "{text}");
}

#[tokio::test]
async fn request_rationale_is_required_for_agents_and_refused_for_people() {
    let (server, space, key, env) = setup_rationale_agent("rat").await;
    for args in rationale_commands(&space, &key, "a.md", None) {
        let out = run_shell(&server, &env, &args).await;
        assert_json_error(&out, 2, "validation.failed");
    }
    for args in rationale_commands(&space, &key, "p.md", Some("Why")) {
        assert_json_error(&server.run(&args).await, 2, "validation.failed");
    }
    let listed = server
        .run(&["request", "list", "--space", &space, "--json"])
        .await;
    assert!(list_items(&listed).is_empty());
}

#[tokio::test]
async fn request_rationale_creates_changes_and_deletes_as_agent() {
    let (server, space, key, env) = setup_rationale_agent("rat2").await;
    let create_base = vec![
        "request",
        "create",
        "a.md",
        "--space",
        &space,
        "--summary",
        "S",
        "--content",
        "C",
    ];
    let r1 = run_rationale_step(&server, &env, create_base, "Add guide").await;
    let shown = server
        .run(&[
            "request",
            "show",
            r1["key"].as_str().unwrap_or_default(),
            "--space",
            &space,
        ])
        .await;
    assert_success(&shown);
    assert!(String::from_utf8_lossy(&shown.stdout).contains("Rationale: \"Add guide\" — Harbor\n"));
    let change_base = vec![
        "request",
        "change",
        &key,
        "--space",
        &space,
        "--version",
        "1",
        "--content",
        "C2",
    ];
    run_rationale_step(&server, &env, change_base, "Update guide").await;
    let delete_base = vec![
        "request",
        "delete",
        &key,
        "--space",
        &space,
        "--version",
        "1",
    ];
    run_rationale_step(&server, &env, delete_base, "Retire guide").await;
}

#[tokio::test]
async fn shared_channel_request_output_contains_only_notice_and_link() {
    let (server, space) = knowledge_context().await;
    let tokens = server.posting_agent("Shared bot").await;
    let id = find_agent_id(&server, "Shared bot").await;
    let question = ask_request(
        &server,
        &space,
        &tokens,
        (
            "ask",
            json!({"question":"Which lane?","options":[{"label":"North"}],"why":"Delivery route"}),
        ),
    )
    .await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&id), Some(&space)),
        "shared-read",
    )
    .await;
    let request_id = question["id"].as_str().unwrap();
    let notice = format!(
        "A request is waiting · open in Lorebay: {}/team/{space}/requests/{request_id}\n",
        server.url
    );
    for args in [
        vec!["request", "list", "--space", &space],
        vec!["request", "show", request_id, "--space", &space],
        vec!["request", "show", request_id],
    ] {
        let output = run_shell(&server, &env, &args).await;
        assert_success(&output);
        assert_eq!(String::from_utf8(output.stdout).unwrap(), notice);
    }
}

#[tokio::test]
async fn shared_channel_request_decisions_return_generic_refusals() {
    let (server, space) = knowledge_context().await;
    let tokens = server.posting_agent("Shared bot").await;
    let id = find_agent_id(&server, "Shared bot").await;
    let question = ask_request(
        &server,
        &space,
        &tokens,
        ("ask", json!({"question":"Which lane?"})),
    )
    .await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&id), Some(&space)),
        "shared-refuse",
    )
    .await;
    let request_id = question["id"].as_str().unwrap();
    for args in [
        vec![
            "request", "answer", request_id, "North", "--space", &space, "--json",
        ],
        vec![
            "request", "decline", request_id, "--space", &space, "--json",
        ],
        vec![
            "request", "approve", request_id, "--space", &space, "--json",
        ],
    ] {
        let output = run_shell(&server, &env, &args).await;
        let error = assert_json_error(&output, 1, "request.relay_not_allowed");
        assert_eq!(
            error["detail"],
            format!(
                "Decide in Lorebay; this sign-in cannot relay. Open in Lorebay: {}/team/{space}/requests/{request_id}",
                server.url.trim_end_matches('/')
            )
        );
    }
}

async fn shared_cli_task_fixture(session: &str) -> (Server, String, Value, Vec<(String, String)>) {
    let (server, space) = knowledge_context().await;
    let tokens = server.posting_agent("Shared bot").await;
    let id = find_agent_id(&server, "Shared bot").await;
    let env = agent_shell(&server, Some(&tokens), (Some(&id), Some(&space)), session).await;
    (server, space, tokens, env)
}

#[tokio::test]
async fn shared_channel_request_task_output_prints_waiting_notice() {
    let (server, space, tokens, env) = shared_cli_task_fixture("shared-task").await;
    let task = create_task(&server, &space, &tokens, "Route planning").await;
    let question = ask_request(
        &server,
        &space,
        &tokens,
        (
            "ask",
            json!({"question":"Which lane?","task_id":task["task_id"],"wait":true}),
        ),
    )
    .await;
    let notice = format!(
        "A request is waiting · open in Lorebay: {}/team/{space}/requests/{}",
        server.url,
        question["id"].as_str().unwrap()
    );
    let show = [
        "task",
        "show",
        task["task_id"].as_str().unwrap(),
        "--space",
        &space,
    ];
    let before = server.run(&show).await.stdout;
    for args in [show.to_vec(), vec!["task", "list", "--space", &space]] {
        let output = run_shell(&server, &env, &args).await;
        assert_success(&output);
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(&notice), "{text}");
        assert!(
            !text.contains("Which lane?") && !text.contains(question["key"].as_str().unwrap()),
            "{text}"
        );
    }
    assert_eq!(before, server.run(&show).await.stdout);
}

#[tokio::test]
async fn shared_channel_request_offer_output_prints_waiting_notice() {
    let (server, space, tokens, env) = shared_cli_task_fixture("shared-offer").await;
    let to = shared_offer_recipient(&server, &space).await;
    let task = create_task(&server, &space, &tokens, "Offered route").await;
    let path = format!(
        "{}/tasks/{}/offer",
        space_path(&space),
        task["task_id"].as_str().unwrap()
    );
    let offered = server
        .json(
            Method::POST,
            &path,
            json!({"to":to,"note":"Which lane?"}),
            tokens["access_token"].as_str(),
        )
        .await;
    let notice = format!(
        "Offer: A request is waiting · open in Lorebay: {}/team/{space}/requests/{}",
        server.url,
        offered["id"].as_str().unwrap()
    );
    let show = [
        "task",
        "show",
        task["task_id"].as_str().unwrap(),
        "--space",
        &space,
    ];
    let before = server.run(&show).await.stdout;
    let output = run_shell(&server, &env, &show).await;
    assert_success(&output);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains(&notice), "{text}");
    assert!(
        !text.contains("Which lane?") && !text.contains(offered["key"].as_str().unwrap()),
        "{text}"
    );
    assert_eq!(before, server.run(&show).await.stdout);
}

#[expect(
    clippy::unwrap_used,
    reason = "The fixture requires its added recipient's API identity"
)]
async fn shared_offer_recipient(server: &Server, space: &str) -> Value {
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
    let people = server
        .json(
            Method::GET,
            &api("/namespaces/team/people"),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == SECOND_USERNAME)
        .unwrap()["id"]
        .clone()
}
