use std::fs;
use std::io::Write;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::time::timeout;

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, active_knowledge_space, assert_cancelled,
    assert_changed_history, assert_foreign_knowledge_id, assert_history_pages, assert_json_error,
    assert_knowledge_error, assert_knowledge_prefix_pages, assert_restored_removal_version,
    assert_rollback_content, assert_rollback_refusals, assert_success, confirm_deletion, create,
    create_entry, create_person_request, done_body, knowledge_context, knowledge_json,
    knowledge_key, list_items, next_command, output_args, pages, person_request_json, piped_yes,
    request_key, rollback_second_version, run_in_home, run_list_hint, save_agent_credentials,
    show_entry, space_path, terminal, without_health_fields,
};
use crate::network::{Proxy, assert_rule_continuation};
use reqwest::Method;

#[tokio::test]
async fn knowledge_reads_prints_agent_reads_per_day() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let entry = create_entry(&server, &space, "guide.md", "Guide", "Read me").await;
    let agent_home = save_agent_credentials(&server, "agent-home", &server.agent("Reader").await);
    let shown = run_in_home(
        &server,
        &agent_home,
        &["knowledge", "show", &knowledge_key(1), "--space", &space],
        None,
    )
    .await;
    assert_success(&shown);
    let result = server
        .run(&["knowledge", "reads", "--space", &space, "--json"])
        .await;
    assert_success(&result);
    let body: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(body["entries"].as_array().unwrap().len(), 1);
    assert_eq!(body["entries"][0]["id"], entry["id"]);
    assert_eq!(body["entries"][0]["key"], knowledge_key(1));
    assert_eq!(body["entries"][0]["path"], "guide.md");
    assert_eq!(
        body["entries"][0]["daily"],
        json!([{ "day": body["last_day"], "reads": 1 }])
    );
    let result = server.run(&["knowledge", "reads", "--space", &space]).await;
    assert_success(&result);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains(&format!(
        "{}  guide.md  1  {} 1",
        knowledge_key(1),
        body["last_day"].as_str().unwrap(),
    )));
}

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
async fn knowledge_move_prints_redirect_effect() {
    let (server, space) = knowledge_context().await;
    create_entry(&server, &space, "guide", "Guide", "Guide body").await;
    create_entry(&server, &space, "index", "Index", "[Guide](entry:guide)").await;
    let moved = server
        .run(&[
            "knowledge",
            "move",
            &knowledge_key(1),
            "--space",
            &space,
            "--to",
            "docs/guide",
        ])
        .await;
    assert_success(&moved);
    assert!(
        String::from_utf8(moved.stdout)
            .unwrap()
            .contains("1 entry links here; its links redirect to the new path.\n")
    );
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
    let args = [
        "knowledge",
        "list",
        "--space",
        &space,
        "--keyword",
        "zzzqqq",
    ];
    let empty = server.run(&args).await;
    assert_success(&empty);
    assert_eq!(
        String::from_utf8_lossy(&empty.stdout),
        "No entries match 'zzzqqq' in Team.\n"
    );
    let json = server.run(&output_args("json", &args)).await;
    assert_success(&json);
    assert!(json.stdout.is_empty());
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
}

#[tokio::test]
async fn knowledge_approve_applies_edits_to_a_reviewed_proposal() {
    let (server, space) = knowledge_context().await;
    seed_cli_proposals(&server, &space, 1).await;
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
    let groups = list_items(&batch);
    assert_eq!(groups[0]["request"]["key"], request_key(1));
    let proposal = &groups[0]["proposals"][0];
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
                "--content",
                "Deployment checklist",
            ])
            .await,
    );
    let entry = show_entry(&server, &space, "guides/deploy.md").await;
    assert_eq!(entry["content"], "Deployment checklist");
    assert_eq!(entry["provenance"]["edited_by"]["name"], server.username);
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

#[tokio::test]
async fn knowledge_erase_version_prints_erased_history_line() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let entry = erasable_rule(&server, &space, "Guide", 6000).await.unwrap();
    let key = entry["key"].as_str().unwrap();
    let edit = server
        .run(&[
            "knowledge",
            "edit",
            key,
            "--space",
            &space,
            "--version",
            "2",
            "--content",
            "Revised",
        ])
        .await;
    assert_success(&edit);
    erasable_rule(&server, &space, "Other", 5000).await.unwrap();
    let erase = server
        .run(&[
            "knowledge",
            "erase",
            key,
            "--space",
            &space,
            "--version",
            "3",
            "--name",
            "Guide",
            "--yes",
        ])
        .await;
    assert_success(&erase);
    assert!(String::from_utf8_lossy(&erase.stdout).contains("plain entry"));
    let history = server
        .run(&["knowledge", "history", key, "--space", &space])
        .await;
    assert_success(&history);
    assert!(String::from_utf8_lossy(&history.stdout).contains("v3 erased by"));
}

async fn erasable_rule(
    server: &Server,
    space: &str,
    name: &str,
    length: usize,
) -> anyhow::Result<Value> {
    let entry = create_entry(server, space, name, "Summary", &"x".repeat(length)).await;
    knowledge_json(
        server,
        &[
            "rule",
            entry["key"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("entry key is missing"))?,
            "--space",
            space,
            "--version",
            "1",
            "--rule",
            "true",
        ],
    )
    .await;
    Ok(entry)
}

#[tokio::test]
async fn knowledge_erase_proposal_needs_no_entry_argument() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let pending =
        create_person_request(&server, &space, "Private draft", "Summary", "Private text").await;
    let key = pending["key"].as_str().unwrap();
    person_request_json(&server, &["decline", key, "--space", &space]).await;
    let child = &pending["proposals"][0];
    let erased = server
        .run(&[
            "knowledge",
            "erase",
            "--proposal",
            child["id"].as_str().unwrap(),
            "--space",
            &space,
            "--name",
            child["proposed_title"].as_str().unwrap(),
            "--yes",
        ])
        .await;
    assert_success(&erased);
    let shown = server
        .run(&["request", "show", key, "--space", &space])
        .await;
    assert_success(&shown);
    assert!(String::from_utf8_lossy(&shown.stdout).contains("Change erased by"));
}

#[tokio::test]
async fn knowledge_erase_returns_not_found_when_previewed_entry_is_replaced() {
    let (server, space) = knowledge_context().await;
    let entry = create_entry(&server, &space, "Guide", "Summary", "Original").await;
    let (mut child, mut input) = terminal(
        &server,
        &["--json", "knowledge", "erase", "Guide", "--space", &space],
    );
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut preview = String::new();
    let mut prompt = Vec::new();
    timeout(WAIT, async {
        stderr.read_line(&mut preview).await.unwrap();
        stderr.read_until(b':', &mut prompt).await.unwrap();
    })
    .await
    .expect("knowledge erase did not show its confirmation prompt");
    assert!(preview.contains("can't be recalled"), "{preview}");
    assert_eq!(prompt, b"Type the entry's name to erase it:");

    let id = entry["id"].as_str().unwrap();
    let erased = server
        .run(&[
            "knowledge",
            "erase",
            id,
            "--space",
            &space,
            "--name",
            "Guide",
            "--yes",
        ])
        .await;
    assert_success(&erased);
    let replacement = create_entry(&server, &space, "Guide", "Summary", "Replacement").await;
    input.write_all(b"Guide\n").unwrap();

    let mut output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    stderr.read_to_end(&mut output.stderr).await.unwrap();
    assert_json_error(&output, 4, "not_found.generic");
    assert_eq!(
        show_entry(&server, &space, "Guide").await["id"],
        replacement["id"]
    );
}

#[tokio::test]
async fn knowledge_attach_shows_file_and_edit_removes_it_by_name() {
    let (server, space) = knowledge_context().await;
    let entry = create_entry(&server, &space, "Guide", "Summary", "Text").await;
    let key = entry["key"].as_str().unwrap();
    let file_path = server.directory.path().join("evidence.txt");
    fs::write(&file_path, b"hello").unwrap();
    let file = file_path.to_str().unwrap();
    assert_success(
        &server
            .run(&["knowledge", "attach", key, file, "--space", &space])
            .await,
    );
    let attached = show_entry(&server, &space, key).await["files"][0].clone();
    let id = attached["id"].as_str().unwrap();
    let shown = server
        .run(&["knowledge", "show", key, "--space", &space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("evidence.txt") && text.contains(id), "{text}");
    let shown = server.run(&["file", "show", id, "--space", &space]).await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains(&format!("Attached to: {key}")), "{text}");

    let removed = server
        .run(&[
            "knowledge",
            "edit",
            key,
            "--space",
            &space,
            "--version",
            "2",
            "--remove-file",
            "evidence.txt",
        ])
        .await;
    assert_success(&removed);
    assert!(show_entry(&server, &space, key).await["files"][0].is_null());
}

#[tokio::test]
async fn knowledge_edit_removes_file_by_id_when_another_file_is_named_like_it() {
    let (server, space) = knowledge_context().await;
    let entry = create_entry(&server, &space, "Guide", "Summary", "Text").await;
    let key = entry["key"].as_str().unwrap();
    let attach = async |name: &str| {
        let path = server.directory.path().join(name);
        fs::write(&path, b"hello").unwrap();
        let file = path.to_str().unwrap();
        assert_success(
            &server
                .run(&["knowledge", "attach", key, file, "--space", &space])
                .await,
        );
    };
    attach("evidence.txt").await;
    let id = show_entry(&server, &space, key).await["files"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    attach(&id).await;

    let removed = server
        .run(&[
            "knowledge",
            "edit",
            key,
            "--space",
            &space,
            "--version",
            "3",
            "--remove-file",
            &id,
        ])
        .await;

    assert_success(&removed);
    let kept = show_entry(&server, &space, key).await["files"].clone();
    assert_eq!(kept.as_array().unwrap().len(), 1);
    assert_eq!(kept[0]["name"], id.as_str());
}

#[tokio::test]
async fn knowledge_edit_refuses_removal_of_file_entry_does_not_have() {
    let (server, space) = knowledge_context().await;
    let entry = create_entry(&server, &space, "Guide", "Summary", "Text").await;
    let key = entry["key"].as_str().unwrap();
    let refused = server
        .run(&[
            "knowledge",
            "edit",
            key,
            "--space",
            &space,
            "--version",
            "1",
            "--remove-file",
            "evidence.txt",
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(show_entry(&server, &space, key).await["version"], 1);
}
