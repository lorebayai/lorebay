use crate::helpers::WAIT;
use crate::helpers::done_body;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::iter::once;
use std::process::Output;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::time::timeout;

use serde_json::{Value, json};

use crate::helpers::{
    SECOND_USERNAME, Server, assert_removal, assert_removed, assert_space_member, assert_success,
    assert_task_error, assert_usage, body, create, list_items, output_args, run_confirmed,
    run_confirmed_with_preview, team, terminal, terminal_answer,
};

#[tokio::test]
async fn member_add_lets_second_person_list_space() {
    let server = team().await;
    let space = create(&server, "Team").await;
    for mode in ["human", "json"] {
        let users = server.run(&output_args(mode, &["person", "list"])).await;
        assert_success(&users);
        if mode == "json" {
            let people = list_items(&users);
            assert_eq!(people.len(), 2);
            assert!(people.iter().all(|person| person["id"].as_str().is_some()));
            assert!(
                people
                    .iter()
                    .any(|person| person["username"] == SECOND_USERNAME)
            );
        } else {
            assert!(String::from_utf8_lossy(&users.stdout).contains(SECOND_USERNAME));
        }
    }
    assert_member_add_roles_reach_server(&server, &space).await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--joining-role", "viewer"])
            .await,
    );
    let added = server
        .run(&[
            "member",
            "add",
            SECOND_USERNAME,
            "--space",
            &space,
            "--json",
        ])
        .await;
    assert_space_member(&added, "json", "viewer");
    let shown = server.run(&["space", "show", &space, "--json"]).await;
    assert_success(&shown);
    assert_second_person_space_list(&server, &space, &shown).await;
}

async fn assert_second_person_space_list(server: &Server, space: &str, shown: &Output) {
    for mode in ["human", "json"] {
        let list = server
            .run_as(SECOND_USERNAME, &output_args(mode, &["space", "list"]))
            .await;
        assert_success(&list);
        assert!(list.stderr.is_empty());
        if mode == "json" {
            let mut items = list_items(&list);
            assert_eq!(items.len(), 1);
            let joined_at = items[0]
                .as_object_mut()
                .and_then(|item| item.remove("joined_at"));
            assert!(
                joined_at.as_ref().is_some_and(|value| value.is_string()),
                "{joined_at:?}"
            );
            let last_change_at = items[0]
                .as_object_mut()
                .and_then(|item| item.remove("last_change_at"));
            assert!(
                last_change_at
                    .as_ref()
                    .is_some_and(|value| value.is_string() || value.is_null()),
                "{last_change_at:?}"
            );
            let goal_health = items[0]
                .as_object_mut()
                .and_then(|item| item.remove("goal_health"));
            assert!(
                goal_health.as_ref().is_some_and(|value| value.is_object()),
                "{goal_health:?}"
            );
            let mut expected = body(shown);
            expected["role"] = json!("viewer");
            expected["caller_person"] = json!(SECOND_USERNAME);
            assert_eq!(items, vec![expected]);
        } else {
            let heading = "Slug\tName\tAbout\tRole\tVisibility\tPeople\tAgents\tID";
            let shown_body = body(shown);
            let id = shown_body["id"].as_str().unwrap_or_default();
            let expected = format!("{heading}\n{space}\tTeam\t\tviewer\tOpen\t2\t0\t{id}\n");
            assert_eq!(String::from_utf8(list.stdout), Ok(expected));
        }
    }
}

#[tokio::test]
async fn space_rename_updates_name_and_about() {
    let server = team().await;
    let space = create(&server, "Team").await;
    let qualified = format!("team/{space}");
    let changed = server
        .run(&[
            "space",
            "change",
            &qualified,
            "--name",
            "Renamed",
            "--about",
            "New about",
            "--visibility",
            "private",
            "--joining-role",
            "admin",
            "--adders",
            "contributors",
            "--json",
        ])
        .await;
    assert_success(&changed);
    let expected = done_body(&changed);
    assert!(expected["id"].as_str().is_some());
    assert_eq!(expected["slug"], space);
    assert_eq!(expected["name"], "Renamed");
    assert_eq!(expected["about"], "New about");
    assert_eq!(expected["visibility"], "private");
    assert_eq!(expected["settings"]["joining_role"], "admin");
    assert_eq!(expected["settings"]["adders"], "contributors");
    assert_eq!(expected["role"], "owner");
    assert_eq!(expected["caller_person"], server.username);
    for reference in [&space, &qualified] {
        let shown = server.run(&["space", "show", reference, "--json"]).await;
        assert_success(&shown);
        assert_eq!(body(&shown), expected);
    }
    let human = server.run(&["space", "show", &space]).await;
    assert_success(&human);
    assert_eq!(
        String::from_utf8(human.stdout).unwrap(),
        format!(
            "Slug: {space}\nName: Renamed\nAbout: New about\nRole: owner\nAgent approval required: false\nAgent role: contributor\nVisibility: Private\nJoining role: admin\nAdders: contributors\nID: {}\n",
            expected["id"].as_str().unwrap()
        )
    );
    assert_space_opened(&server, &space, &expected).await;
    for arguments in [vec!["--name", "Final"], vec!["--about", "Final about"]] {
        let mut command = vec!["space", "change", &space];
        command.extend(arguments);
        assert_success(&server.run(&command).await);
    }
    assert_success(&server.run(&["space", "change", &space, "--about="]).await);
    let final_space = server.run(&["space", "show", &space, "--json"]).await;
    assert_success(&final_space);
    assert_eq!(body(&final_space)["name"], "Final");
    assert_eq!(body(&final_space).get("about"), Some(&Value::Null));
    assert_eq!(body(&final_space)["id"], expected["id"]);
    assert_join_controls(&server, &space).await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "One member lifecycle checks preview, refusal and confirmation through the CLI."
)]
async fn member_change_changes_role_in_member_list() {
    let server = team().await;
    let space = create(&server, "Team").await;
    for mode in ["human", "json"] {
        assert_success(
            &server
                .run(&output_args(
                    mode,
                    &[
                        "member",
                        "add",
                        SECOND_USERNAME,
                        "--space",
                        &space,
                        "--role",
                        "viewer",
                    ],
                ))
                .await,
        );
        for role in ["contributor", "admin", "owner"] {
            let changed = server
                .run(&output_args(
                    mode,
                    &[
                        "member",
                        "change",
                        SECOND_USERNAME,
                        "--space",
                        &space,
                        "--role",
                        role,
                    ],
                ))
                .await;
            assert_space_member(&changed, mode, role);
            let roster = server
                .run(&["member", "list", "--space", &space, "--json"])
                .await;
            assert_success(&roster);
            let items = list_items(&roster);
            assert_eq!(items.len(), 2);
            assert_eq!(items[0]["person"]["username"], server.username);
            assert_eq!(items[0]["role"], "owner");
            assert_eq!(items[1]["person"]["username"], SECOND_USERNAME);
            assert_eq!(items[1]["role"], role);
        }
        let viewer = run_confirmed(
            &server,
            &output_args(
                mode,
                &[
                    "member",
                    "change",
                    SECOND_USERNAME,
                    "--space",
                    &space,
                    "--role",
                    "viewer",
                ],
            ),
        )
        .await;
        assert_success(&viewer);
        let roster = server
            .run(&["member", "list", "--space", &space, "--json"])
            .await;
        assert_success(&roster);
        assert_eq!(list_items(&roster)[1]["role"], "viewer");
        let (preview, removed) = if mode == "json" {
            let preview = server
                .run(&[
                    "member",
                    "remove",
                    SECOND_USERNAME,
                    "--space",
                    &space,
                    "--yes",
                    "--json",
                ])
                .await;
            assert_eq!(preview.status.code(), Some(2));
            let problem: Value = serde_json::from_slice(&preview.stderr).unwrap();
            assert_eq!(problem["code"], "cli.cancelled");
            let confirmation = problem["confirmation"].as_str().unwrap().to_owned();
            let roster = server
                .run(&["member", "list", "--space", &space, "--json"])
                .await;
            assert_success(&roster);
            assert!(
                list_items(&roster)
                    .iter()
                    .any(|row| row["person"]["username"] == SECOND_USERNAME)
            );
            let removed = server
                .run(&[
                    "member",
                    "remove",
                    SECOND_USERNAME,
                    "--space",
                    &space,
                    "--yes",
                    "--confirmation",
                    &confirmation,
                    "--json",
                ])
                .await;
            (preview, removed)
        } else {
            let non_tty = server
                .run(&["member", "remove", SECOND_USERNAME, "--space", &space])
                .await;
            assert_eq!(non_tty.status.code(), Some(2));
            assert!(
                String::from_utf8_lossy(&non_tty.stderr).contains("Confirm with --confirmation ")
            );
            run_confirmed_with_preview(
                &server,
                &output_args(
                    mode,
                    &["member", "remove", SECOND_USERNAME, "--space", &space],
                ),
            )
            .await
        };
        assert_removal(&preview, &removed, mode);
        assert_removed(&server, &space).await;
    }
}

#[tokio::test]
async fn commands_preserve_server_validation_and_hidden_space_errors() {
    let server = team().await;
    let created = server
        .run(&[
            "space",
            "create",
            "Team",
            "--visibility",
            "private",
            "--json",
        ])
        .await;
    assert_success(&created);
    let created = done_body(&created);
    assert_eq!(created["visibility"], "private");
    let space = created["slug"].as_str().unwrap();
    for mode in ["human", "json"] {
        for arguments in [
            vec!["space", "create", ""],
            vec!["space", "list", "--after", "invalid"],
            vec!["person", "list", "--after", "invalid"],
            vec!["member", "list", "--space", space, "--after", "invalid"],
        ] {
            assert_task_error(
                &server.run(&output_args(mode, &arguments)).await,
                mode,
                "validation.failed",
            );
        }
        let hidden = server
            .run_as(
                SECOND_USERNAME,
                &output_args(mode, &["space", "show", space]),
            )
            .await;
        assert_task_error(&hidden, mode, "not_found.generic");
    }
    assert_usage(
        &server
            .run(&["space", "list", "--page-size", "0", "--json"])
            .await,
    );
    assert_outsider_open_and_join(&server).await;
}

async fn assert_outsider_open_and_join(server: &Server) {
    let slug = create(server, "Open plans").await;
    let address = format!("{}/team/{slug}", server.url);
    let record = server.run(&["space", "show", &slug, "--json"]).await;
    assert_success(&record);
    let record = body(&record);
    #[expect(
        clippy::unwrap_used,
        reason = "The open scenario requires the issued link."
    )]
    let short = record["short_link"].as_str().unwrap();
    for link in [&address, short] {
        let opened = server
            .run_as(SECOND_USERNAME, &["open", link, "--json"])
            .await;
        assert_success(&opened);
        assert_eq!(body(&opened)["joinable"], true);
        let shown = server.run_as(SECOND_USERNAME, &["open", link]).await;
        assert_success(&shown);
        assert!(
            String::from_utf8_lossy(&shown.stdout).contains("lorebay space join 'team/open-plans'")
        );
    }
    for link in [
        format!("{address}/feed"),
        format!("{address}/files"),
        format!("{address}/files/F-1?v=2"),
        format!("{address}/goals"),
        format!("{address}/knowledge"),
        format!("{address}/members"),
        format!("{address}/settings"),
        format!("{address}/tasks"),
        format!("{address}/goals/G-1/history"),
        format!("{address}?request=R-1"),
        format!("{short}?request=R-1"),
    ] {
        let hidden = server
            .run_as(SECOND_USERNAME, &["open", &link, "--json"])
            .await;
        assert_task_error(&hidden, "json", "not_found.generic");
    }
    assert_outsider_context(server, &slug).await;
}

async fn assert_outsider_context(server: &Server, slug: &str) {
    let revision = uuid::Uuid::now_v7().to_string();
    let context = [
        "context",
        "set",
        "--space",
        slug,
        "--revision",
        &revision,
        "--text",
        "Private notes",
        "--json",
    ];
    let cold = server.run_as(SECOND_USERNAME, &context).await;
    assert_task_error(&cold, "json", "not_found.generic");
    let joined = server
        .run_as(SECOND_USERNAME, &["space", "join", slug, "--json"])
        .await;
    assert_success(&joined);
    assert_eq!(body(&joined)["role"], "contributor");
    assert_success(
        &server
            .run_as(SECOND_USERNAME, &["space", "show", slug, "--json"])
            .await,
    );
    assert_success(
        &run_confirmed(
            server,
            &[
                "member",
                "remove",
                SECOND_USERNAME,
                "--space",
                slug,
                "--json",
            ],
        )
        .await,
    );
    let warm = server.run_as(SECOND_USERNAME, &context).await;
    assert_task_error(&warm, "json", "not_found.generic");
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reads the successful join-prompt response"
)]
async fn assert_join_controls(server: &Server, space: &str) {
    let missing = server.run(&["space", "join-prompt", space, "--json"]).await;
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("validation.failed"));
    assert_prompt_in_terminal(server, space).await;
    let prompt = server
        .run(&["space", "join-prompt", space, "--tool", "codex", "--json"])
        .await;
    assert_success(&prompt);
    assert!(
        body(&prompt)["prompt"]
            .as_str()
            .is_some_and(|prompt| prompt.contains("join_space"))
    );
    assert_join_connect_steps(server, space, &prompt).await;
    let plain = server
        .run(&[
            "space",
            "join-prompt",
            space,
            "--tool",
            "codex",
            "--prompt-only",
        ])
        .await;
    assert_success(&plain);
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout).trim(),
        body(&prompt)["prompt"].as_str().unwrap()
    );
    assert!(plain.stdout.len() < 1000);
    let rotated = server
        .run(&["space", "rotate-join-code", space, "--json"])
        .await;
    assert_success(&rotated);
    assert_ne!(body(&rotated)["join_code"], body(&prompt)["join_code"]);
    let current = server
        .run(&["space", "join-prompt", space, "--tool", "other", "--json"])
        .await;
    assert_success(&current);
    assert_eq!(body(&current)["join_code"], body(&rotated)["join_code"]);
    let changed = server
        .run(&["space", "change", space, "--agent-ok", "true", "--json"])
        .await;
    assert_success(&changed);
    assert_pending_decline(server, space).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reads the ID from the successful agent list"
)]
async fn assert_pending_decline(server: &Server, space: &str) {
    server.agent("Pending decline").await;
    let agents = server.run(&["agent", "list", "--json"]).await;
    assert_success(&agents);
    let pending = list_items(&agents)
        .into_iter()
        .find(|agent| agent["name"] == "Pending decline")
        .unwrap();
    let id = pending["id"].as_str().unwrap();
    let command = ["agent", "decline", id, "--space", space, "--json"];
    let declined = server.run(&command).await;
    assert_success(&declined);
    let declined = body(&declined);
    assert_eq!(declined["outcome"], "done");
    assert_eq!(declined["agent"]["name"], "Pending decline");
    let stale = server.run(&command).await;
    assert_eq!(stale.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&stale.stderr).contains("agent.not_waiting"));
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn agent_ok_opens_inbox_and_polls_until_web_decision() {
    let server = team().await;
    let space = create(&server, "Browser ok").await;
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
    for (name, decision, expected_verb) in [
        ("Web approve", "ok", "approved"),
        ("Web decline", "decline", "declined"),
    ] {
        let _ = fs::remove_file(&marker);
        let (agent_id, key, _) = server.pending_agent_join(&space, name).await;
        let child = server
            .cli(&["agent", "ok", name, "--space", &space])
            .env("BROWSER", &opener)
            .spawn()
            .unwrap();
        assert_eq!(server.wait_for_browser_url(&marker).await, inbox);
        server.web_decide_agent(&agent_id, &space, decision).await;
        let output = timeout(WAIT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_success(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("{key} {expected_verb} by "))
                && stdout.contains(" · on the web · "),
            "{stdout}"
        );
    }
}

async fn assert_join_connect_steps(server: &Server, space: &str, codex_prompt: &Output) {
    assert!(
        body(codex_prompt)["connect_step"]
            .as_str()
            .is_some_and(|step| step.contains("MCP servers"))
    );
    let claude = server
        .run(&[
            "space",
            "join-prompt",
            space,
            "--tool",
            "claude-code",
            "--json",
        ])
        .await;
    assert_success(&claude);
    assert!(
        body(&claude)["connect_message"]
            .as_str()
            .is_some_and(|message| {
                message.contains("claude mcp add --transport http --scope user lorebay-")
            })
    );
    let antigravity = server
        .run(&["space", "join-prompt", space, "--tool", "antigravity"])
        .await;
    assert_success(&antigravity);
    let stdout = String::from_utf8_lossy(&antigravity.stdout);
    let message = stdout.find("First run \"agy mcp list\".");
    let step = stdout.find("Run it in a terminal:");
    assert!(message.is_some() && message < step, "{stdout}");
    let cursor = server
        .run(&["space", "join-prompt", space, "--tool", "cursor"])
        .await;
    assert_success(&cursor);
    let stdout = String::from_utf8_lossy(&cursor.stdout);
    assert!(stdout.contains("join_space"), "{stdout}");
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts PTY setup, interaction and process output"
)]
async fn assert_prompt_in_terminal(server: &Server, space: &str) {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    use tokio::process::Command;
    let cli = server.cli(&["space", "join-prompt", space]);
    let cli = cli.as_std();
    let quote = |value: &OsStr| format!("'{}'", value.to_str().unwrap().replace('\'', "'\\''"));
    let command = once(cli.get_program())
        .chain(cli.get_args())
        .map(quote)
        .collect::<Vec<_>>()
        .join(" ");
    let mut child = Command::new("/usr/bin/script")
        .args(["-qefc", &command, "/dev/null"])
        .env_clear()
        .envs(
            cli.get_envs()
                .filter_map(|(key, value)| value.map(|value| (key, value))),
        )
        .current_dir(server.directory.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"3\n").await.unwrap();
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_success(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Which tool?"), "{text}");
    let message = text.find("Please connect Codex to Lorebay").unwrap();
    let steps = text.find("MCP servers").unwrap();
    assert!(message < steps, "{text}");
    assert!(!text.contains("Prompt"), "{text}");
    let omitted = server.run(&["space", "join-prompt", space, "--json"]).await;
    assert_success(&omitted);
    let omitted = body(&omitted);
    assert_eq!(omitted["last_named_tool"], "codex", "{omitted}");
    assert!(
        omitted["connect_step"]
            .as_str()
            .is_some_and(|step| step.contains("MCP servers")),
        "{omitted}"
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario opens the space's issued link."
)]
async fn assert_space_opened(server: &Server, space: &str, expected: &Value) {
    let address = format!("{}/team/{space}", server.url);
    let section = format!("{address}/tasks");
    for link in [&address, &section] {
        let opened = server.run(&["open", link, "--json"]).await;
        assert_success(&opened);
        assert_eq!(body(&opened), *expected);
    }
    let shown = server.run(&["space", "show", space]).await;
    let opened = server.run(&["open", &address]).await;
    assert_success(&opened);
    assert_eq!(opened.stdout, shown.stdout);
    let short = server
        .run(&["open", expected["short_link"].as_str().unwrap()])
        .await;
    assert_success(&short);
    assert_eq!(short.stdout, opened.stdout);
}

async fn assert_member_add_roles_reach_server(server: &Server, space: &str) {
    for role in ["admin", "owner"] {
        let added = server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                space,
                "--role",
                role,
                "--json",
            ])
            .await;
        assert_space_member(&added, "json", role);
        let roster = server
            .run(&["member", "list", "--space", space, "--json"])
            .await;
        assert_success(&roster);
        assert!(
            list_items(&roster)
                .iter()
                .any(|row| row["person"]["username"] == SECOND_USERNAME && row["role"] == role)
        );
        let (preview, removed) = run_confirmed_with_preview(
            server,
            &[
                "member",
                "remove",
                SECOND_USERNAME,
                "--space",
                space,
                "--json",
            ],
        )
        .await;
        assert_removal(&preview, &removed, "json");
        assert_removed(server, space).await;
    }
}

#[tokio::test]
async fn space_delete_returns_deleted_when_typed_name_matches() {
    let server = team().await;
    let space = create(&server, "Deletion preview").await;
    let refused = server.run(&["space", "delete", &space, "--json"]).await;
    assert_eq!(refused.status.code(), Some(1));
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(problem["code"], "space.not_archived");

    assert_success(&run_confirmed(&server, &["space", "archive", &space]).await);
    let refused = server
        .run(&["space", "delete", &space, "--yes", "--json"])
        .await;
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(problem["code"], "cli.cancelled");
    assert_eq!(
        problem["preview"][0],
        json!({
            "goals": 0, "tasks": 0, "knowledge_entries": 0, "files": 0,
        })
    );

    let deleted = terminal_answer(
        &server,
        &["space", "delete", &space, "--yes"],
        b"Deletion preview\n",
    )
    .await;
    assert_success(&deleted);
    assert_eq!(deleted.stdout, b"Space deleted.\n");
    assert!(
        String::from_utf8_lossy(&deleted.stderr).contains("Type the space's name to delete it:")
    );
    let repeated = server.run(&["space", "delete", &space, "--json"]).await;
    assert_task_error(&repeated, "json", "not_found.generic");
}

#[tokio::test]
async fn person_change_sets_name_role_and_both() {
    let server = team().await;
    let listed = server.run(&["person", "list", "--json"]).await;
    assert_success(&listed);
    let id = list_items(&listed)
        .into_iter()
        .find(|person| person["username"] == SECOND_USERNAME)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let named = server
        .run(&["person", "change", &id, "--name", "Sam Ortiz"])
        .await;
    assert_success(&named);
    assert_eq!(
        String::from_utf8_lossy(&named.stdout),
        format!("Name: Sam Ortiz\nUsername: {SECOND_USERNAME}\nRole: member\nID: {id}\n")
    );
    let promoted = server
        .run(&["person", "change", &id, "--role", "admin", "--json"])
        .await;
    assert_success(&promoted);
    assert_eq!(
        body(&promoted),
        json!({
            "outcome": "done",
            "person": {
                "id": id,
                "username": SECOND_USERNAME,
                "name": "Sam Ortiz",
                "role": "admin",
                "removed_at": null,
                "left": null,
            }
        })
    );
    let both = server
        .run(&[
            "person",
            "change",
            &id,
            "--name",
            "Sam Updated",
            "--role",
            "member",
        ])
        .await;
    assert_success(&both);
    assert_eq!(
        String::from_utf8_lossy(&both.stdout),
        format!("Name: Sam Updated\nUsername: {SECOND_USERNAME}\nRole: member\nID: {id}\n")
    );
}

#[tokio::test]
async fn member_remove_returns_not_found_when_previewed_space_is_replaced() {
    let server = team().await;
    add_viewer_in_general(&server).await;

    let (mut child, mut input) = terminal(
        &server,
        &[
            "--json",
            "member",
            "remove",
            SECOND_USERNAME,
            "--space",
            "general",
        ],
    );
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let (mut preview, mut prompt) = (String::new(), String::new());
    timeout(WAIT, async {
        stderr.read_line(&mut preview).await.unwrap();
        stderr.read_line(&mut prompt).await.unwrap();
    })
    .await
    .expect("member remove did not show its confirmation prompt");
    assert!(preview.contains("preview"), "{preview}");
    assert_eq!(
        prompt,
        format!("Remove {SECOND_USERNAME} from general? [y/N]\n")
    );

    assert_success(&run_confirmed(&server, &["space", "archive", "general"]).await);
    assert_success(
        &server
            .run(&["space", "delete", "general", "--name", "General", "--yes"])
            .await,
    );
    add_viewer_in_general(&server).await;

    input.write_all(b"y\n").unwrap();
    let mut output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    stderr.read_to_end(&mut output.stderr).await.unwrap();
    assert_task_error(&output, "json", "not_found.generic");

    let roster = server
        .run(&["member", "list", "--space", "general", "--json"])
        .await;
    assert_success(&roster);
    assert!(
        list_items(&roster)
            .iter()
            .any(|row| row["person"]["username"] == SECOND_USERNAME)
    );
}

async fn add_viewer_in_general(server: &Server) {
    assert_eq!(create(server, "General").await, "general");
    let add = [
        "member",
        "add",
        SECOND_USERNAME,
        "--space",
        "general",
        "--role",
        "viewer",
    ];
    assert_success(&server.run(&add).await);
}
