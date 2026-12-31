use std::fs;
#[cfg(target_os = "linux")]
use std::process::Stdio;

use reqwest::Method;
use serde_json::{Value, json};

use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, api, approve_on_step_up_page, ask_approval_request,
    ask_question_request, ask_request, assert_decision_receipt, assert_human_request_creation,
    assert_json_error, assert_no_knowledge, assert_person_request_fields,
    assert_request_command_failure, assert_success, body, contributor, create,
    create_contributor_request, create_entry, create_person_request, create_task, done_body,
    knowledge_context, knowledge_json, knowledge_key, list_items, output_args, parent_submission,
    person_request_json, propose_rollback, read_entry_version, request_key, request_proposal_id,
    rule_request, rule_request_on, run_confirmed, server_without_step_up, show_entry,
    show_person_request, space_path, step_up_line, submit_agent_person_request, team,
    while_waiting, without_health_fields,
};
use tokio::time::timeout;

#[tokio::test]
async fn person_request_create_submits_pending_person_request() {
    let (server, space) = knowledge_context().await;
    let content = "# Guide\n\t**source**\r\u{1b}[31m\u{9b}";
    let summary = "Summary\n\t\u{1b}[31m";
    let mut person_request =
        create_person_request(&server, &space, "guide.md", summary, content).await;
    person_request["interval"] = json!(1);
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
    assert_eq!(person_request["proposals"][0]["viewed"], false);
    let mut expected = person_request.clone();
    expected["proposals"][0]["viewed"] = json!(true);
    assert_eq!(
        show_person_request(&server, &space, person_request["id"].as_str().unwrap()).await,
        expected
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
        let mut submitted = parent_submission(done_body(&output));
        assert_eq!(submitted["proposals"][0]["viewed"], false);
        submitted["proposals"][0]["viewed"] = json!(true);
        submitted["interval"] = json!(1);
        assert_eq!(submitted, person_request);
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
async fn request_approve_edits_the_reviewed_knowledge_proposal_from_a_file() {
    let (server, space) = knowledge_context().await;
    let proposal = create_person_request(&server, &space, "guide.md", "Guide", "First draft").await;
    let key = proposal["key"].as_str().unwrap();
    let reviewed = person_request_json(&server, &["show", key, "--space", &space]).await;
    let version = reviewed["approval_version"].as_str().unwrap();
    let file = server.home().join("approved-guide.md");
    fs::write(&file, "Keep the release notes with the checklist.").unwrap();
    let output = server
        .run(&[
            "request",
            "approve",
            key,
            "--space",
            &space,
            "--version",
            version,
            "--body-file",
            file.to_str().unwrap(),
            "--json",
        ])
        .await;
    assert_success(&output);
    let approved = done_body(&output);
    assert_eq!(approved["applied"]["edited_by"]["name"], server.username);
    let entry = show_entry(&server, &space, "guide.md").await;
    assert_eq!(
        entry["content"],
        "Keep the release notes with the checklist."
    );
}

#[tokio::test]
async fn request_approve_edits_require_an_explicit_review() {
    let (server, space) = knowledge_context().await;
    let proposal = create_person_request(&server, &space, "guide.md", "Guide", "First draft").await;
    let key = proposal["key"].as_str().unwrap();
    show_person_request(&server, &space, key).await;
    let refused = server
        .run(&[
            "request",
            "approve",
            key,
            "--space",
            &space,
            "--summary",
            "Release guide",
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("requires --version or --hash"));
    assert_no_knowledge(&server, &space).await;
}

#[tokio::test]
async fn request_approve_hash_by_key_requires_a_review_of_that_request() {
    let (server, space) = knowledge_context().await;
    let request = create_person_request(&server, &space, "guide.md", "Guide", "First draft").await;
    let key = request["key"].as_str().unwrap();
    let hash = request["proposals"][0]["hash"].as_str().unwrap();
    let refused = server
        .run(&[
            "request", "approve", key, "--space", &space, "--hash", hash, "--json",
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(problem["preview"]["id"], request["id"]);
    assert_eq!(problem["preview"]["status"], "pending");
}

#[tokio::test]
async fn request_approve_rejects_batch_edits_before_reading_the_file() {
    let (server, space, request) = rule_request(&["first.md", "second.md"]).await;
    let refused = server
        .run(&[
            "request",
            "approve",
            request["key"].as_str().unwrap(),
            "--space",
            &space,
            "--hash",
            request["proposals"][0]["hash"].as_str().unwrap(),
            "--body-file",
            server.home().join("absent.md").to_str().unwrap(),
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("a single Knowledge creation or change")
    );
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
    assert!(person_request["proposals"][0].get("viewed").is_none());
    person_request["target"]["short_link"] = entry_link.clone();
    person_request["proposals"][0]["target"]["short_link"] = entry_link.clone();
    person_request["words"]["proposals"][0]["target"]["short_link"] = entry_link;
    person_request["proposals"][0]["viewed"] = json!(true);
    person_request["interval"] = json!(1);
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
    let listed = server.run(&["request", "list", "--space", &space]).await;
    let listed = String::from_utf8_lossy(&listed.stdout);
    assert!(listed.contains("Second.md"), "{listed}");
    assert!(!listed.contains("First.md"), "{listed}");
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn request_approve_waits_for_the_step_up() {
    let (server, space, request) = rule_request(&["first.md", "second.md"]).await;
    let key = request["key"].as_str().unwrap();
    let proposal = &request["proposals"][1];
    let (opener, marker) = server.browser_opener();
    let child = server
        .cli(&[
            "knowledge",
            "approve",
            proposal["id"].as_str().unwrap(),
            "--space",
            &space,
            "--hash",
            proposal["hash"].as_str().unwrap(),
        ])
        .env("BROWSER", &opener)
        .spawn()
        .unwrap();
    assert_eq!(
        server.wait_for_browser_url(&marker).await,
        request["short_link"].as_str().unwrap()
    );
    approve_on_step_up_page(&server, &space, &request, proposal).await;
    let output = child.wait_with_output().await.unwrap();
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        step_up_line(&request)
    );
    let receipt = format!(
        "{key} approved · Knowledge {} revision 1 by {} on the step-up page · ",
        proposal["target"]["key"].as_str().unwrap(),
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
async fn request_approve_preserves_edit_removals_after_step_up() {
    let (server, space, request) = rule_request(&["rule.md"]).await;
    let key = request["key"].as_str().unwrap();
    let (opener, marker) = server.browser_opener();
    let child = server
        .cli(&[
            "request",
            "approve",
            key,
            "--space",
            &space,
            "--hash",
            request["proposals"][0]["hash"].as_str().unwrap(),
            "--summary",
            "Release\u{202e} rules",
            "--json",
        ])
        .env("BROWSER", &opener)
        .spawn()
        .unwrap();
    assert_eq!(
        server.wait_for_browser_url(&marker).await,
        request["short_link"].as_str().unwrap()
    );
    let edited = show_person_request(&server, &space, key).await;
    approve_on_step_up_page(&server, &space, &edited, &edited["proposals"][0]).await;
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_success(&output);
    assert!(
        body(&output)["removed"][0]
            .as_str()
            .unwrap()
            .starts_with("Hidden text removed")
    );
}

#[tokio::test]
async fn knowledge_approve_reports_edit_removals_without_waiting() {
    let (server, space, request) = rule_request(&["rule.md"]).await;
    let proposal = &request["proposals"][0];
    let output = server
        .run(&[
            "knowledge",
            "approve",
            proposal["id"].as_str().unwrap(),
            "--space",
            &space,
            "--hash",
            proposal["hash"].as_str().unwrap(),
            "--summary",
            "Release\u{202e} rules",
            "--no-wait",
        ])
        .await;
    assert_eq!(output.status.code(), Some(5));
    let warnings = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        warnings.matches("Hidden text removed").count(),
        1,
        "{warnings}"
    );
}

#[tokio::test]
async fn request_show_names_the_agent_that_withdrew_its_request() {
    let (server, space) = knowledge_context().await;
    contributor(&server, &space).await;
    let agent = server.agent_as("Writer", SECOND_USERNAME).await;
    let task = create_task(&server, &space, &agent, "Write guide").await;
    let pending = submit_agent_person_request(&server, &space, &agent, &task).await;
    let key = pending["key"].as_str().unwrap();
    let path = format!("{}/requests/{key}/withdraw", space_path(&space));
    server
        .json(
            Method::POST,
            &path,
            json!({}),
            agent["access_token"].as_str(),
        )
        .await;

    let refused = server
        .run(&["request", "decline", key, "--space", &space, "--json"])
        .await;
    assert_json_error(&refused, 1, "request.already_withdrawn");
    let shown = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(
        text.contains(&format!("Withdrawn by: {SECOND_USERNAME}'s Writer\n")),
        "{text}"
    );
    assert!(text.contains("Withdrawn at: "), "{text}");
    assert!(!text.contains("Decided by:"), "{text}");
}

#[tokio::test]
async fn request_show_says_why_a_viewers_request_was_withdrawn() {
    let (server, space) = knowledge_context().await;
    contributor(&server, &space).await;
    let agent = server.agent_as("Writer", SECOND_USERNAME).await;
    let path = format!("{}/knowledge/propose", space_path(&space));
    let pending = server
        .json(
            Method::POST,
            &path,
            json!({"proposals":[
                {"action":"create", "path":"guide.md", "summary":"Guide", "content":"Steps", "rationale":"Share the procedure"}
            ]}),
            agent["access_token"].as_str(),
        )
        .await;
    let key = pending["requests"][0]["key"].as_str().unwrap();

    let changed = run_confirmed(
        &server,
        &[
            "member",
            "change",
            SECOND_USERNAME,
            "--space",
            &space,
            "--role",
            "viewer",
        ],
    )
    .await;
    assert_success(&changed);
    let shown = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(
        text.contains(&format!("Withdrawn by: {}\n", server.username)),
        "{text}"
    );
    assert!(
        text.contains(&format!("Reason: {SECOND_USERNAME} became a Viewer of ")),
        "{text}"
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
async fn request_answer_replaces_the_observed_browser_hold() {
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
    let option = &question["words"]["options"][0]["id"];
    let person = server.web_session(&server.username).await;
    let held = server
        .internal_json(
            Method::POST,
            &format!("/v1/namespaces/team/spaces/{space}/requests/{key}/answer"),
            json!({"option": option, "hold": true, "version": 1}),
            Some(&person),
        )
        .await;
    assert_eq!(held["hold"]["state"], "held");

    assert_success(
        &server
            .run(&["request", "answer", key, "Next release", "--space", &space])
            .await,
    );
    let shown = person_request_json(&server, &["show", key, "--space", &space]).await;
    assert_eq!(shown["resolution"]["outcome"], "Next release");
    assert_eq!(shown["hold"]["id"], held["hold"]["id"]);
    assert_eq!(shown["hold"]["state"], "beaten");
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
async fn request_decline_refuses_a_revised_knowledge_proposal() {
    let (server, space, _, env) = setup_rationale_agent("decline-revised").await;
    let [create, ..] = rationale_commands(&space, "K-1", "a.md", Some("Why"));
    assert_success(&run_shell(&server, &env, &create).await);
    let reviewed = person_request_json(&server, &["show", "R-1", "--space", &space]).await;
    let proposal = reviewed["proposals"][0]["id"].as_str().unwrap();
    let revise = [
        "request",
        "revise",
        "R-1",
        "--proposal-id",
        proposal,
        "--content",
        "C2",
        "--json",
    ];
    assert_success(&run_shell(&server, &env, &revise).await);
    let refused = server
        .run(&[
            "request",
            "decline",
            "R-1",
            "--space",
            &space,
            "--reason",
            "not_needed",
            "--json",
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    let current = show_person_request(&server, &space, "R-1").await;
    assert_eq!(current["status"], "pending");
    assert_eq!(current["proposals"][0]["new_content"], "C2");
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

#[tokio::test]
async fn request_show_prints_readable_reason_for_passed_request() {
    let mut server = Server::signed_in().await;
    server.add_users(&["anna"]).await;
    let space = create(&server, "Team").await;
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                "anna",
                "--space",
                &space,
                "--role",
                "contributor",
            ])
            .await,
    );
    let agent = server.agent("Launch agent").await;
    let people = server
        .json(
            Method::GET,
            "/api/v1/namespaces/team/people",
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    let anna_id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "anna")
        .unwrap()["id"]
        .clone();
    let asked = server
        .json(
            Method::POST,
            &format!("{}/requests/ask", space_path(&space)),
            json!({"question": "Ship on Friday?", "to": anna_id}),
            agent["access_token"].as_str(),
        )
        .await;
    server.enable_username_changes().await;
    assert_success(&server.run(&["person", "remove", "anna", "--yes"]).await);
    let key = asked["key"].as_str().unwrap();
    let shown = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8(shown.stdout).unwrap();
    assert!(
        text.contains(&format!(
            "Assignment: anna · former member -> {}: they were removed from the org at ",
            server.username
        )),
        "{text}"
    );
    assert!(!text.contains("person_removed"), "{text}");
}

#[tokio::test]
async fn decline_accepts_duplicate_short_link() {
    let (server, space) = knowledge_context().await;
    let existing = create_entry(&server, &space, "docs.old/setup.md", "Old", "Body").await;
    let link = show_entry(&server, &space, "docs.old/setup.md").await["short_link"]
        .as_str()
        .unwrap()
        .to_owned();
    let dotted = create_entry(&server, &space, "guides/c#-style.md", "C#", "Body").await;
    for (title, target, expected) in [
        ("Copy link", link.as_str(), &existing["key"]),
        ("Copy dot", "docs.old/setup.md", &existing["key"]),
        ("Copy hash", "guides/c#-style.md", &dotted["key"]),
    ] {
        let req = create_person_request(&server, &space, title, "Dup", "Body").await;
        let p = &req["proposals"][0];
        let args = [
            "knowledge",
            "decline",
            p["id"].as_str().unwrap(),
            "--space",
            &space,
            "--hash",
            p["hash"].as_str().unwrap(),
            "--reason",
            "duplicate",
            "--duplicate-of",
            target,
            "--json",
        ];
        let declined = server.run(&args).await;
        assert_success(&declined);
        assert_eq!(
            body(&declined)["proposals"][0]["decline_duplicate_of"]["key"],
            *expected
        );
    }
}
