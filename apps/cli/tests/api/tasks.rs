use crate::helpers::done_body;
use std::ops::Range;
use std::process::{Output, Stdio};

use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{
    SECOND_USERNAME, Server, abandon_task, append_checkpoint, assert_planned_task_output,
    assert_success, assert_task_error, assert_task_opened, assert_unknown_links, assert_usage,
    assert_waiting_task_listed, body, create, create_task, finish_attempts, human_files,
    human_time, list_items, next_command, output_args, read_task, result_page, run_list_hint,
    space_path, task_context, task_id_from_show, task_key, task_pages, task_waiting_for_review,
    task_with_agent_files, team, terminal_answer,
};

#[tokio::test]
async fn task_list_returns_tasks_in_activity_order() {
    let (server, space, agent) = task_context().await;
    let title = "**First**\nLine\tTab\u{1b}[0m\u{200f}";
    let first_task = create_task(&server, &space, &agent, title).await;
    for number in 2..=26 {
        create_task(&server, &space, &agent, &format!("Task {number}")).await;
    }
    let checkpoint = json!({"headline":"Newest activity"});
    let time = append_checkpoint(&server, &space, &first_task, &agent, &checkpoint).await;
    let claim = human_time(&read_task(&server, &space, &task_key(1)).await["claim"]["lapses_at"]);
    for mode in ["human", "json"] {
        let (first, last) = task_pages(&server, &["task", "list", "--space", &space], mode).await;
        if mode == "json" {
            let last_items = list_items(&last);
            assert_eq!(last_items.len(), 6);
            let items = list_items(&first);
            assert!(!String::from_utf8_lossy(&first.stdout).contains("shown."));
            let keys: Vec<_> = items
                .iter()
                .chain(&last_items)
                .map(|task| task["key"].clone())
                .collect();
            let order = [1].into_iter().chain((2..=26).rev());
            let expected: Vec<_> = order.map(|number| json!(task_key(number))).collect();
            assert_eq!(keys, expected);
            assert_task_list_summary(&server, &space, &items[0], title, &time).await;
        } else {
            let text = String::from_utf8(first.stdout).unwrap();
            assert_eq!(text.lines().count(), 22);
            assert!(text.starts_with("Group\tKey\t"));
            assert!(text.contains(&format!("working\tT-1\t**First**\\nLine\\tTab\\u{{1b}}[0m\\u{{200f}}\tUnfiled\tworking\t{}\tTask agent\tTask agent\t{claim}\t\t\t\t\t\t{}\t", server.username, human_time(&json!(time)))));
            assert!(!text.contains("T-2\tTask 2\t"));
            assert!(text.ends_with("\nworking: 20 of 26 shown.\n"));
            let last_text = String::from_utf8_lossy(&last.stdout);
            assert_eq!(last_text.lines().count(), 7);
            assert!(last_text.contains("working\tT-2\tTask 2\tUnfiled\t"));
            assert!(!last_text.contains("shown."));
        }
    }
    let empty = create(&server, "Empty").await;
    let list = server
        .run(&["task", "list", "--space", &empty, "--json"])
        .await;
    assert_success(&list);
    assert!(list.stdout.is_empty());
    assert!(list.stderr.is_empty());
}

#[tokio::test]
async fn task_list_prints_group_next_lines_in_json_and_group_counts_in_text() {
    let (server, space, agent) = task_context().await;
    let parent = create_task(&server, &space, &agent, "Working 1").await;
    let (tasks_url, token) = (
        format!("{}/tasks", space_path(&space)),
        agent["access_token"].as_str(),
    );
    for number in 2..=21 {
        create_task(&server, &space, &agent, &format!("Working {number}")).await;
    }
    for number in 1..=21 {
        let body = json!({"title": format!("Planned {number}"), "parent": parent["task_id"]});
        server.json(Method::POST, &tasks_url, body, token).await;
    }
    let json_out = server
        .run(&["task", "list", "--space", &space, "--json"])
        .await;
    assert_success(&json_out);
    assert!(json_out.stderr.is_empty());
    assert_eq!(list_items(&json_out).len(), 40);
    let json_text = String::from_utf8_lossy(&json_out.stdout);
    assert!(!json_text.contains("shown."));
    let nexts: Vec<_> = json_text
        .lines()
        .filter_map(|l| {
            serde_json::from_str::<Value>(l)
                .ok()?
                .get("next")?
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    assert_eq!(nexts.len(), 2);
    let mut groups = Vec::new();
    for hint in &nexts {
        let next = run_list_hint(&server, hint).await;
        assert_success(&next);
        assert!(next.stderr.is_empty());
        assert!(next_command(&next).is_none());
        let items = list_items(&next);
        assert_eq!(items.len(), 1);
        groups.push(items[0]["group"].as_str().unwrap().to_owned());
    }
    assert_eq!(groups, ["working", "planned"]);
    let human = server.run(&["task", "list", "--space", &space]).await;
    assert_success(&human);
    let stdout = String::from_utf8_lossy(&human.stdout);
    assert!(stdout.ends_with("\nworking: 20 of 21 shown.\nplanned: 20 of 21 shown.\n"));
    let stderr = String::from_utf8_lossy(&human.stderr);
    let prefix = format!("lorebay task list --space 'team/{space}' --after ");
    assert!(stderr.contains(&format!("Next page (working): {prefix}")));
    assert!(stderr.contains(&format!("Next page (planned): {prefix}")));
    assert!(!stderr.contains("--json"));
}

#[tokio::test]
async fn task_list_prints_count_on_later_group_part_when_more_remain() {
    let (server, space, agent) = task_context().await;
    for number in 1..=41 {
        create_task(&server, &space, &agent, &format!("Task {number}")).await;
    }
    let page1 = server.run(&["task", "list", "--space", &space]).await;
    assert_success(&page1);
    let next1 = String::from_utf8_lossy(&page1.stderr).trim().to_owned();
    let page2 = run_list_hint(&server, &next1).await;
    assert_success(&page2);
    assert!(String::from_utf8_lossy(&page2.stdout).ends_with("\nworking: 20 of 41 shown.\n"));
    let page2_json = run_list_hint(&server, &format!("{next1} --json")).await;
    assert_success(&page2_json);
    assert!(page2_json.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&page2_json.stdout).contains("shown."));
}

async fn assert_task_list_summary(
    server: &Server,
    space: &str,
    item: &Value,
    title: &str,
    time: &str,
) {
    assert_eq!(item["title"], title);
    assert_eq!(item["last_activity_at"], time);
    assert_eq!(
        item["latest_checkpoint"],
        json!({"headline":"Newest activity","at":time})
    );
    let detail = read_task(server, space, &task_key(1)).await;
    for field in [
        "group",
        "key",
        "task_id",
        "goal",
        "title",
        "state",
        "person",
        "agent_name",
        "holder",
        "claim",
        "flags",
        "state_reason",
        "planner",
        "planner_agent_name",
        "last_activity_at",
        "latest_checkpoint",
        "state_changed_at",
    ] {
        assert_eq!(item[field], detail[field]);
    }
}

#[tokio::test]
async fn task_show_prints_result_task_id_and_agent_files() {
    let (server, space, agent) = task_context().await;
    let title = "# Work\nState: canceled\n- source\ttext\u{1b}[0m\r\u{7}\u{200e}";
    let result = "# Findings\u{202e}\u{200f}\nTask ID: another-task\n\n- **Done**\tcode\u{1b}[0m\r\u{7}\u{202e}\u{200f}\n";
    let expected = task_waiting_for_review(&server, &space, &agent, title, result).await;
    let shown = server
        .run(&["task", "show", &task_key(1), "--space", &space, "--json"])
        .await;
    assert_success(&shown);
    assert!(shown.stderr.is_empty());
    assert_eq!(body(&shown), expected);
    assert_eq!(body(&shown)["files"].as_array().unwrap().len(), 3);
    let id = expected["task_id"].as_str().unwrap();
    let address = format!("{}/team/{space}/tasks/T-1", server.url);
    for args in [
        vec!["task", "show", &address],
        vec!["task", "show", id, "--space", &space],
        vec!["task", "show", "#T-1", "--space", &space],
        vec!["task", "show", &format!("team/{space}#T-1")],
    ] {
        let read = server.run(&output_args("json", &args)).await;
        assert_success(&read);
        assert_eq!(read.stdout, shown.stdout);
    }
    let another = create(&server, "Another").await;
    assert_task_error(
        &server
            .run(&["task", "show", id, "--space", &another, "--json"])
            .await,
        "json",
        "not_found.generic",
    );
    let human = server
        .run(&["task", "show", &task_key(1), "--space", &space])
        .await;
    assert_success(&human);
    assert!(human.stderr.is_empty());
    let started = human_time(&expected["started_at"]);
    let last_activity = human_time(&expected["last_activity_at"]);
    let agent_files = &expected["files"];
    assert_eq!(agent_files[0]["agent_name"], "Task agent");
    assert_eq!(agent_files[1]["agent_name"], "Task agent");
    assert_eq!(agent_files[2]["agent_name"], "Task agent");
    let changed_at = human_time(&expected["state_changed_at"]);
    let short = expected["short_link"].as_str().unwrap();
    let agent_files = human_files(agent_files);
    assert_task_opened(&server, &space, &expected, &human.stdout).await;
    assert_eq!(
        String::from_utf8(human.stdout).unwrap(),
        format!(
            "Key: T-1\nShort link: {short}\nTask ID: {id}\nGoal: Unfiled\nParent: \nTitle: # Work\n  State: canceled\n  - source\ttext\\u{{1b}}[0m\\r\\u{{7}}\\u{{200e}}\nState: waiting\nWaiting on: R-1 ({})\nPerson: {}\nAgent name: Task agent\nHolder: Task agent\nClaim: \nFlags: \nState changed by: {}\nState changed agent: Task agent\nState changed at: {changed_at}\nPlanner: \nPlanner agent: \nCreated at: {started}\nStarted at: {started}\nEnded at: \nLast activity at: {last_activity}\nHeadline: # Findings\\u{{200f}}\nDeliverables: F-1 report.txt (requested; 14 bytes)\n  F-2 chart.csv (requested; 14 bytes)\n  F-4 continued.txt (requested; 14 bytes)\nDecisions: None stated.\nVerified: None stated.\nOpen: None stated.\nNext: Task ID: another-task\n  \n  - **Done**\tcode\\u{{1b}}[0m\\r\\u{{7}}\\u{{200f}}\n  \nConfidence: None stated.\nFiles: {agent_files}\n",
            server.username, server.username, server.username
        )
    );
    assert_failed_task_show(&server, &space, &agent).await;
    assert_canceled_task_show(&server, &space, &agent).await;
}

async fn assert_failed_task_show(server: &Server, space: &str, agent: &Value) {
    assert_qualified_localhost_is_a_reference(server, space).await;
    let failed = create_task(server, space, agent, "Failed work").await;
    let id = failed["task_id"].as_str().unwrap_or_default();
    let ended = server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/finish", space_path(space)),
            json!({
                "state": "failed",
                "reason": "Build broke\u{202e}",
                "tried": "Ran checks\nChecked logs",
                "needs": "Schema key",
                "next": "Retry upload"
            }),
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(ended["state"], "failed");
    let human = server
        .run(&["task", "show", &task_key(2), "--space", space])
        .await;
    assert_success(&human);
    assert!(human.stderr.is_empty());
    let started = human_time(&ended["started_at"]);
    let finished_at = human_time(&ended["ended_at"]);
    let last_activity = human_time(&ended["last_activity_at"]);
    let short = ended["short_link"].as_str().unwrap_or_default();
    assert_eq!(
        String::from_utf8_lossy(&human.stdout),
        format!(
            "Key: T-2\nShort link: {short}\nTask ID: {id}\nGoal: Unfiled\nParent: \nTitle: Failed work\nState: failed\nPerson: {}\nAgent name: Task agent\nHolder: \nClaim: \nFlags: \nReason: Build broke (agent)\nTried: Ran checks\n  Checked logs\nNeeds: Schema key\nNext: Retry upload\nState changed by: {}\nState changed agent: Task agent\nState changed at: {finished_at}\nPlanner: \nPlanner agent: \nCreated at: {started}\nStarted at: {started}\nEnded at: {finished_at}\nLast activity at: {last_activity}\nHeadline: None stated.\nDeliverables: None stated.\nDecisions: None stated.\nVerified: None stated.\nOpen: None stated.\nNext: None stated.\nConfidence: None stated.\nFiles: \n",
            server.username, server.username
        )
    );
}

async fn assert_canceled_task_show(server: &Server, space: &str, agent: &Value) {
    let canceled = create_task(server, space, agent, "Canceled work").await;
    let id = canceled["task_id"].as_str().unwrap_or_default();
    let ended = server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/cancel", space_path(space)),
            json!({
                "reason": {
                    "code": "duplicate",
                    "words": "Covered earlier",
                    "of": task_key(1)
                },
                "side_effects": "Line 1\nLine 2"
            }),
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(ended["state"], "canceled");
    let human = server
        .run(&["task", "show", &task_key(3), "--space", space])
        .await;
    assert_success(&human);
    assert!(human.stderr.is_empty());
    let started = human_time(&ended["started_at"]);
    let canceled_at = human_time(&ended["ended_at"]);
    let last_activity = human_time(&ended["last_activity_at"]);
    let short = ended["short_link"].as_str().unwrap_or_default();
    assert_eq!(
        String::from_utf8_lossy(&human.stdout),
        format!(
            "Key: T-3\nShort link: {short}\nTask ID: {id}\nGoal: Unfiled\nParent: \nTitle: Canceled work\nState: canceled\nPerson: {}\nAgent name: Task agent\nHolder: \nClaim: \nFlags: \nReason: duplicate of T-1\nCancel words: Covered earlier\nDuplicate of: T-1\nSide effects: Line 1\n  Line 2\nState changed by: {}\nState changed agent: Task agent\nState changed at: {canceled_at}\nPlanner: \nPlanner agent: \nCreated at: {started}\nStarted at: {started}\nEnded at: {canceled_at}\nLast activity at: {last_activity}\nHeadline: None stated.\nDeliverables: None stated.\nDecisions: None stated.\nVerified: None stated.\nOpen: None stated.\nNext: None stated.\nConfidence: None stated.\nFiles: \n",
            server.username, server.username
        )
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one cancellation flow covers confirmation, both output modes and retained draft files"
)]
async fn task_cancel_cancels_task_named_by_task_id() {
    let (server, space, agent) = task_context().await;
    let people = server
        .json(
            Method::GET,
            "/api/v1/namespaces/team/people",
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    let to = &people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == server.username)
        .unwrap()["id"];
    for mode in ["human", "json"] {
        let mut expected = task_with_agent_files(
            &server,
            &space,
            &agent,
            "Keep title",
            "**Keep result**\nDetails",
        )
        .await;
        server
            .json(
                Method::POST,
                &format!("{}/requests/ask", space_path(&space)),
                json!({"task_id":expected["task_id"],"to":to,"question":"Review?","wait":true}),
                agent["access_token"].as_str(),
            )
            .await;
        expected = read_task(&server, &space, expected["key"].as_str().unwrap()).await;
        let request_key = expected["waiting_requests"][0]["key"]
            .as_str()
            .unwrap()
            .to_owned();
        let key = expected["key"].as_str().unwrap().to_owned();
        let id = task_id_from_show(&server, &space, &key, mode).await;
        abandon_task(&server, &expected).await;
        assert_cancel_confirmation(&server, &space, &key).await;
        let mut args = output_args(
            mode,
            &[
                "task",
                "cancel",
                if mode == "json" { &key } else { &id },
                "--space",
                &space,
                "--reason",
                "password=secret12",
            ],
        );
        let closed = if mode == "human" {
            terminal_answer(&server, &args, b"yes\n").await
        } else {
            args.push("--yes");
            server.run(&args).await
        };
        assert_success(&closed);
        let removed = format!("1 secret removed from {key}'s cancel reason; rotate it.");
        if mode == "human" {
            let stderr = String::from_utf8_lossy(&closed.stderr);
            assert!(stderr.contains("cannot stop its agent"));
            assert!(stderr.ends_with(&format!("{removed}\n")));
        } else {
            assert!(closed.stderr.is_empty());
        }
        assert!(!String::from_utf8_lossy(&closed.stdout).contains("secret12"));
        let receipt = server
            .run(&["request", "show", &request_key, "--space", &space])
            .await;
        assert_success(&receipt);
        assert!(
            String::from_utf8_lossy(&receipt.stdout).contains(&format!("withdrawn: {key} ended"))
        );
        let after = read_task(&server, &space, &key).await;
        let ended = after["ended_at"].as_str().unwrap().to_owned();
        assert!(ended.as_str() >= expected["started_at"].as_str().unwrap());
        expected["state"] = json!("canceled");
        expected["group"] = json!("canceled");
        expected["state_reason"] = json!("password=[secret removed by Lorebay]");
        expected["waiting_requests"] = json!([]);
        expected["claim"] = Value::Null;
        expected["flags"] = json!([]);
        expected["holder"] = serde_json::Value::Null;
        expected["holder_id"] = serde_json::Value::Null;
        expected["ended_at"] = json!(ended);
        expected["state_changed_by"] = json!(server.username);
        expected["state_changed_agent_name"] = serde_json::Value::Null;
        expected["state_changed_agent_id"] = serde_json::Value::Null;
        for field in ["state_changed_agent_vendor", "state_changed_agent_sponsor"] {
            expected.as_object_mut().unwrap().remove(field);
        }
        expected["state_changed_at"] = json!(ended);
        for files in ["/files", "/result/deliverables"] {
            for file in expected.pointer_mut(files).unwrap().as_array_mut().unwrap() {
                file["state"] = json!("canceled");
            }
        }
        assert_eq!(after, expected);
        if mode == "json" {
            expected["removed"] = json!([removed]);
            assert_eq!(done_body(&closed), expected);
        } else {
            let shown = server.run(&["task", "show", &key, "--space", &space]).await;
            assert_success(&shown);
            assert_eq!(closed.stdout, shown.stdout);
        }
    }
}

#[tokio::test]
async fn task_cancel_fails_with_server_error_when_given_unknown_task() {
    let (server, space, agent) = task_context().await;
    let task = create_task(&server, &space, &agent, "Keep task").await;
    let key = task["key"].as_str().unwrap();
    let expected = read_task(&server, &space, key).await;
    assert_eq!(expected["state"], "working");
    for mode in ["human", "json"] {
        for argument in [
            "task/id?query%fragment",
            "#T-99",
            &format!("team/{space}#T-99"),
        ] {
            let output = server
                .run(&output_args(
                    mode,
                    &[
                        "task", "cancel", argument, "--space", &space, "--reason", "Stopped",
                    ],
                ))
                .await;
            assert_task_error(&output, mode, "not_found.generic");
            if mode == "human" {
                assert!(
                    String::from_utf8_lossy(&output.stderr)
                        .starts_with("It doesn't exist or you don't have access.")
                );
            }
            assert_eq!(read_task(&server, &space, key).await, expected);
        }
    }
}

#[tokio::test]
async fn task_cancel_fails_with_server_error_when_task_belongs_to_another_person() {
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
    let agent = server.agent("Task agent").await;
    let task = create_task(&server, &space, &agent, "Keep task").await;
    let key = task["key"].as_str().unwrap();
    let id = task["task_id"].as_str().unwrap();
    let expected = read_task(&server, &space, key).await;
    assert_eq!(expected["state"], "working");
    for mode in ["human", "json"] {
        let refused = server
            .run_as(
                SECOND_USERNAME,
                &output_args(
                    mode,
                    &[
                        "task", "cancel", id, "--space", &space, "--reason", "Stopped",
                    ],
                ),
            )
            .await;
        assert_eq!(refused.status.code(), Some(1));
        assert!(refused.stdout.is_empty());
        assert_eq!(String::from_utf8_lossy(&refused.stderr).lines().count(), 1);
        if mode == "json" {
            let error: Value = serde_json::from_slice(&refused.stderr).unwrap();
            assert_eq!(error["status"], 403);
            assert_eq!(error["code"], "access.role_not_allowed");
            assert!(error.get("errors").is_none());
            assert_eq!(error["exit_code"], 1);
        } else {
            assert!(
                String::from_utf8_lossy(&refused.stderr)
                    .starts_with("The space role does not allow this operation")
            );
        }
        assert_eq!(read_task(&server, &space, key).await, expected);
    }
}

#[tokio::test]
async fn task_outline_prints_the_text_and_refuses_what_it_does_not_hold() {
    let (server, space, agent) = task_context().await;
    let task = create_task(&server, &space, &agent, "Outline").await;
    let checkpoint = json!({"headline":"Moved","body":"Guides\u{1b}[31m moved"});
    append_checkpoint(&server, &space, &task, &agent, &checkpoint).await;
    let outline = ["task", "outline", "T-1", "--space", &space];
    let printed = server.run(&outline).await;
    assert_success(&printed);
    let text = String::from_utf8(printed.stdout).unwrap();
    assert!(text.contains("T-1 · Outline · Working · "), "{text}");
    assert!(text.contains("Guides\\u{1b}[31m moved"), "{text}");
    let record = server.run(&output_args("json", &outline)).await;
    assert_success(&record);
    let record = body(&record);
    let short_link = record["short_link"].as_str().unwrap_or_default();
    assert!(!short_link.is_empty(), "{record}");
    assert!(
        text.starts_with(&format!(
            "Short link: {short_link}\nT-1 · Outline · Working · "
        )),
        "{text}"
    );
    assert!(
        !record["text"]
            .as_str()
            .unwrap_or_default()
            .contains("Short link:")
    );
    assert_eq!(record["part"], 1);
    let started = record["chapters"][0]["name"].as_str().unwrap();
    assert!(started.contains("M UTC"), "{started}");
    assert_eq!(record["chapters"][1]["number"], 2);
    let revision = record["revision"].as_str().unwrap();
    let chosen = ["--chapter", "2", "--part", "1", "--order", "newest"];
    let chapter = [&outline[..], &chosen, &["--revision", revision]].concat();
    let chapter_out = server.run(&chapter).await;
    assert_success(&chapter_out);
    let chapter_text = String::from_utf8(chapter_out.stdout).unwrap();
    assert!(chapter_text.contains("Chapter 2"), "{chapter_text}");
    assert!(
        chapter_text.contains("Guides\\u{1b}[31m moved"),
        "{chapter_text}"
    );
    assert!(!chapter_text.contains("Chapter 1"), "{chapter_text}");
    for mode in ["human", "json"] {
        for refused in [["--chapter", "9"], ["--part", "2"]] {
            let command = [&outline[..], &refused].concat();
            let output = server.run(&output_args(mode, &command)).await;
            assert_task_error(&output, mode, "validation.failed");
        }
        let missing = ["task", "outline", "T-9", "--space", &space];
        let output = server.run(&output_args(mode, &missing)).await;
        assert_task_error(&output, mode, "not_found.generic");
    }
}

#[tokio::test]
async fn task_history_prints_checkpoints_in_time_order() {
    let (server, space, agent) = task_context().await;
    let task = create_task(&server, &space, &agent, "Checkpoints").await;
    let claimed = read_task(&server, &space, task["key"].as_str().unwrap()).await;
    let author_id = claimed["holder_id"].clone();
    let sponsor = json!({"id":claimed["person_id"],"name":server.username});
    let mut contents = vec!["**First**\n- detail\tcode\u{1b}[31m\r\u{7}\u{200f}".to_owned()];
    contents.extend((2..=30).map(|number| format!("Checkpoint {number}")));
    let first = json!({"headline":"First","body":contents[0],"steps":{"done":1,"of":30}});
    let mut times = vec![append_checkpoint(&server, &space, &task, &agent, &first).await];
    for content in &contents[1..] {
        let checkpoint = json!({"headline":content,"body":content});
        times.push(append_checkpoint(&server, &space, &task, &agent, &checkpoint).await);
    }
    assert!(times.windows(2).all(|pair| pair[0] < pair[1]));
    let expected: Vec<_> = contents.iter().zip(&times).enumerate().map(|(index, (content, time))|
        json!({"at":time,"agent":{"id":&author_id,"name":"Task agent"},"agent_vendor":{"name":"Task agent","strength":"self_described"},"agent_sponsor":&sponsor,"headline":if index == 0 { "First" } else { content },"body":content,"steps":if index == 0 {json!({"done":1,"of":30})} else {Value::Null},"chapter":index+2})).collect();
    for mode in ["human", "json"] {
        let command = ["task", "history", "T-1", "--space", &space];
        let (first, last) = task_pages(&server, &command, mode).await;
        if mode == "json" {
            for (page, rows) in [(&first, 0..25), (&last, 25..30)] {
                let text = String::from_utf8_lossy(&page.stdout);
                assert_eq!(text.lines().nth(rows.len()), Some("{\"count\":30}"));
                assert_eq!(checkpoint_items(page), expected[rows]);
            }
        } else {
            let text = String::from_utf8(first.stdout).unwrap();
            assert!(text.starts_with(&format!("Chapter\tAt\tAgent name\tHeadline\tSteps\tBody\n2\t{}\tTask agent\tFirst\t1 of 30\t**First**\n- detail\tcode\\u{{1b}}[31m\\r\\u{{7}}\\u{{200f}}\n", human_time(&json!(times[0])))));
            for index in 1..25 {
                assert!(text.contains(&format!(
                    "{}\t{}\tTask agent\t{}\t\t{}\n",
                    index + 2,
                    human_time(&json!(times[index])),
                    contents[index],
                    contents[index]
                )));
            }
            assert!(text.ends_with("\nCheckpoints: 30\n"));
            let rows = checkpoint_rows(&times, &contents, 25..30);
            assert_eq!(
                String::from_utf8_lossy(&last.stdout),
                format!("Chapter\tAt\tAgent name\tHeadline\tSteps\tBody\n{rows}Checkpoints: 30\n")
            );
        }
    }
    create_task(&server, &space, &agent, "Empty checkpoints").await;
    assert_empty_history(&server, &space).await;
}

async fn assert_empty_history(server: &Server, space: &str) {
    let empty = server
        .run(&["task", "history", "T-2", "--space", space, "--json"])
        .await;
    assert_success(&empty);
    assert_eq!(String::from_utf8_lossy(&empty.stdout), "{\"count\":0}\n");
    assert!(empty.stderr.is_empty());
}

fn checkpoint_rows(times: &[String], contents: &[String], range: Range<usize>) -> String {
    range
        .map(|index| {
            format!(
                "{}\t{}\tTask agent\t{}\t\t{}\n",
                index + 2,
                human_time(&json!(times[index])),
                contents[index],
                contents[index]
            )
        })
        .collect()
}

fn checkpoint_items(output: &Output) -> Vec<Value> {
    list_items(output)
        .into_iter()
        .filter(|row| row.get("count").is_none())
        .map(|mut row| {
            assert!(
                row.as_object_mut()
                    .and_then(|row| row.remove("id"))
                    .is_some_and(|id| id.is_string())
            );
            row
        })
        .collect()
}

#[tokio::test]
async fn task_reads_preserve_server_errors_and_encoded_path_segments() {
    let key = task_key(1);
    let (server, space, agent) = task_context().await;
    create_task(&server, &space, &agent, "Keep task").await;
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    for mode in ["human", "json"] {
        for (arguments, code) in [
            (
                vec!["task", "show", &task_key(99), "--space", &space],
                "not_found.generic",
            ),
            (
                vec![
                    "task",
                    "show",
                    "T-1/../T-1?query%fragment",
                    "--space",
                    &space,
                ],
                "not_found.generic",
            ),
            (
                vec!["task", "list", "--space", "team?query%fragment"],
                "not_found.generic",
            ),
            (
                vec!["task", "list", "--space", &space, "--after", "invalid"],
                "validation.failed",
            ),
        ] {
            let mut arguments = arguments;
            arguments.extend(output_args(mode, &[]));
            assert_task_error(&server.run(&arguments).await, mode, code);
        }
        assert_checkpoint_errors(&server, &space, &key, mode).await;
        assert_hidden_tasks(&server, &space, &key, mode).await;
        assert_unknown_links(&server, &space, mode).await;
    }
    let shown = server
        .run(&["task", "show", &key, "--space", &space, "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["title"], "Keep task");
}

#[tokio::test]
async fn task_reads_planned_child_and_cancel_requires_reason() {
    let (server, space, agent) = task_context().await;
    let parent = create_task(&server, &space, &agent, "Planning work").await;
    let planned = server
        .json(
            Method::POST,
            &format!("{}/tasks", space_path(&space)),
            json!({"title":"Queued work","parent":parent["task_id"]}),
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(planned["outcome"], "done");
    finish_task_done(&server, &space, &parent, &agent).await;
    let id = planned["task_id"].as_str().unwrap().to_owned();
    let shown = read_task(&server, &space, &task_key(2)).await;
    assert_eq!(shown["state"], "planned");
    assert_planned_task_output(&server, &space, &shown).await;
    assert_eq!(shown["planner"], server.username);
    assert!(shown["holder"].is_null());
    assert_eq!(shown["parent"]["task_id"], parent["task_id"]);
    for filters in [vec!["--state", "planned"], vec!["--claimable"]] {
        let mut args = vec!["task", "list", "--space", &space, "--json"];
        args.extend(filters);
        let listed = server.run(&args).await;
        assert_success(&listed);
        assert_eq!(list_items(&listed)[0]["key"], task_key(2));
    }
    let open = server
        .run(&["task", "list", "--space", &space, "--own", "--json"])
        .await;
    assert_success(&open);
    assert!(list_items(&open).is_empty());
    assert!(open.stdout.is_empty());
    assert_waiting_task_listed(&server, &space).await;
    let missing = server
        .run(&["task", "cancel", &id, "--space", &space, "--json"])
        .await;
    assert_usage(&missing);
    abandon_task(&server, &shown).await;
    let canceled = server
        .run(&[
            "task",
            "cancel",
            &id,
            "--space",
            &space,
            "--reason",
            "No longer needed",
            "--yes",
            "--json",
        ])
        .await;
    assert_success(&canceled);
    assert_eq!(body(&canceled)["state"], "canceled");
    assert_eq!(body(&canceled)["state_reason"], "No longer needed");
    assert_removed_task_names(&server, &space, &id).await;
}

async fn finish_task_done(server: &Server, space: &str, task: &Value, agent: &Value) {
    let id = task["task_id"].as_str().unwrap_or_default();
    let finished = server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/finish", space_path(space)),
            json!({"state":"done","result":{"headline":"Parent done"}}),
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(finished["outcome"], "done");
}

async fn assert_removed_task_names(server: &Server, space: &str, id: &str) {
    for args in [
        vec![
            "task", "plan", "--space", space, "--title", "Removed", "--json",
        ],
        vec!["task", "delete", id, "--space", space, "--yes", "--json"],
        vec!["task", "results", id, "--space", space, "--json"],
        vec!["checkpoint", "delete", space, id, "0", "--yes", "--json"],
        vec!["task", "close", id, "--space", space, "--json"],
        vec![
            "task", "list", "--space", space, "--status", "working", "--json",
        ],
    ] {
        let output = server.run(&args).await;
        if args[0] == "checkpoint" {
            assert_eq!(output.status.code(), Some(7));
        } else {
            assert_usage(&output);
        }
    }
}

async fn assert_checkpoint_errors(server: &Server, space: &str, key: &str, mode: &str) {
    let unsafe_key = "T-1/../T-1?query%fragment";
    for (arguments, code) in [
        (
            vec!["task", "outline", unsafe_key, "--space", space],
            "not_found.generic",
        ),
        (
            vec!["task", "history", unsafe_key, "--space", space],
            "not_found.generic",
        ),
        (
            vec![
                "task", "history", key, "--space", space, "--after", "invalid",
            ],
            "validation.failed",
        ),
    ] {
        let mut arguments = arguments;
        arguments.extend(output_args(mode, &[]));
        assert_task_error(&server.run(&arguments).await, mode, code);
    }
}

async fn assert_hidden_tasks(server: &Server, space: &str, key: &str, mode: &str) {
    let address = format!("{}/team/{space}/tasks/{key}", server.url);
    for mut arguments in [
        vec!["task", "list", "--space", space],
        vec!["task", "show", key, "--space", space],
        vec!["task", "outline", key, "--space", space],
        vec!["task", "history", key, "--space", space],
        vec!["open", &address],
        vec!["task", "show", &address],
        vec!["task", "show", &format!("{}/t/9kd3mx2q", server.url)],
    ] {
        arguments.extend(output_args(mode, &[]));
        assert_task_error(
            &server.run_as(SECOND_USERNAME, &arguments).await,
            mode,
            "not_found.generic",
        );
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts the CLI terminal and pipe outcomes"
)]
async fn assert_cancel_confirmation(server: &Server, space: &str, key: &str) {
    let expected = read_task(server, space, key).await;
    assert_eq!(expected["state"], "waiting");
    let unconfirmed = server
        .run(&[
            "task", "cancel", key, "--space", space, "--reason", "Stopped", "--json",
        ])
        .await;
    assert_eq!(unconfirmed.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&unconfirmed.stderr).unwrap();
    assert_eq!(problem["code"], "cli.cancelled");
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("This needs confirming")
    );
    let mut child = server
        .cli(&[
            "task", "cancel", key, "--space", space, "--reason", "Stopped", "--json",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    use tokio::io::AsyncWriteExt;
    let _ = child.stdin.take().unwrap().write_all(b"yes\n").await;
    assert_eq!(
        child.wait_with_output().await.unwrap().status.code(),
        Some(2)
    );
    assert_eq!(read_task(server, space, key).await, expected);
    let refused = terminal_answer(
        server,
        &[
            "task", "cancel", key, "--space", space, "--reason", "Stopped", "--json",
        ],
        b"no\n",
    )
    .await;
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(read_task(server, space, key).await, expected);
}

#[tokio::test]
async fn task_verify_records_pass_fail_and_refuses_stale_version() {
    let server = team().await;
    let space = super::helpers::create(&server, "Team").await;
    let agent = server.agent("Task agent").await;
    let task = create_task(&server, &space, &agent, "Verify CLI work").await;
    let cp_id = finish_task_with_verified(&server, &space, &task, &agent).await;
    assert_cli_verify_pass_and_fail(&server, &space).await;
    assert_cli_verify_refusals(&server, &space).await;
    assert_cli_structured_show(&server, &space, &cp_id).await;
}

async fn assert_cli_structured_show(server: &Server, space: &str, cp_id: &str) {
    let initial = server.run(&["task", "show", "T-1", "--space", space]).await;
    assert_success(&initial);
    let initial_text = String::from_utf8_lossy(&initial.stdout);
    assert!(initial_text.contains("Deliverables: F-1"), "{initial_text}");
    assert!(
        initial_text.contains("(link: https://example.com/artifact)"),
        "{initial_text}"
    );
    assert!(
        initial_text.contains(&format!(
            "Decisions: Keep schema strict [checkpoint: {cp_id}]"
        )),
        "{initial_text}"
    );
    assert!(initial_text.contains("1 of 2 checked"), "{initial_text}");
    assert!(initial_text.contains("V-1 Unit tests ("), "{initial_text}");
    assert!(
        initial_text.contains(&format!(
            "Open: Pool lag. If that happens: Increase connections [checkpoint: {cp_id}]"
        )),
        "{initial_text}"
    );
    assert!(
        initial_text.contains("Next: Ship migration"),
        "{initial_text}"
    );
    assert!(
        initial_text.contains("Confidence: Task agent: high — All checks ran"),
        "{initial_text}"
    );
    assert!(initial_text.contains("Result version: 1"), "{initial_text}");
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper finishes task with verified items"
)]
async fn finish_task_with_verified(
    server: &Server,
    space: &str,
    task: &Value,
    agent: &Value,
) -> String {
    let id = task["task_id"].as_str().unwrap();
    let cp = server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/checkpoints", space_path(space)),
            json!({"headline": "Prepared verified run"}),
            agent["access_token"].as_str(),
        )
        .await;
    let cp_id = cp["checkpoint"]["id"].as_str().unwrap().to_owned();
    server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/link", space_path(space)),
            json!({"address": "https://example.com/artifact", "summary": "Build artifact"}),
            agent["access_token"].as_str(),
        )
        .await;
    let finished = server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/finish", space_path(space)),
            json!({
                "state": "done",
                "result": {
                    "headline": "Checks run",
                    "decisions": [{"choice": "Keep schema strict"}],
                    "verified": [
                        {"what": "Unit tests", "outcome": "pass", "evidence": "https://ci.example.com/1"},
                        {"what": "Lint pass", "outcome": "not_run", "evidence": "https://ci.example.com/2"}
                    ],
                    "open": [{"kind": "watch_for", "text": "Pool lag", "if_happens": "Increase connections"}],
                    "next": "Ship migration",
                    "confidence": {"level": "high", "reason": "All checks ran"}
                }
            }),
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(finished["outcome"], "done");
    cp_id
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts CLI task verify pass and fail outputs"
)]
async fn assert_cli_verify_pass_and_fail(server: &Server, space: &str) {
    let human = server
        .run(&[
            "task",
            "verify",
            "T-1",
            "V-1",
            "--space",
            space,
            "--pass",
            "--evidence",
            "https://ci.example.com/checked",
        ])
        .await;
    assert_success(&human);
    let human_text = String::from_utf8(human.stdout).unwrap();
    assert!(human_text.contains("Task: T-1\n"), "{human_text}");
    assert!(human_text.contains("Item: V-1\n"), "{human_text}");
    assert!(
        human_text.contains(&format!("State: {} checked this\n", server.username)),
        "{human_text}"
    );
    assert!(
        human_text.contains("Verified: 1 of 2 checked\n"),
        "{human_text}"
    );

    let json_pass = server
        .run(&[
            "task", "verify", "T-1", "V-2", "--space", space, "--pass", "--json",
        ])
        .await;
    assert_success(&json_pass);
    let pass_body = body(&json_pass);
    assert_eq!(pass_body["outcome"], "done");
    assert_eq!(pass_body["item"]["state"], "checked");
    assert_eq!(
        pass_body["item"]["outcomes"][0]["evidence"],
        "https://ci.example.com/2"
    );
    assert_eq!(pass_body["verified_count"], "2 of 2 checked");

    let failed = server
        .run(&[
            "task",
            "verify",
            "T-1",
            "V-1",
            "--space",
            space,
            "--fail",
            "--note",
            "Flaky check",
            "--json",
        ])
        .await;
    assert_success(&failed);
    let failed_body = body(&failed);
    assert_eq!(failed_body["item"]["state"], "failed");
    assert_eq!(failed_body["verified_count"], "1 of 2 checked");
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts CLI task verify refusal exit codes"
)]
async fn assert_cli_verify_refusals(server: &Server, space: &str) {
    let stale = server
        .run(&[
            "task",
            "verify",
            "T-1",
            "V-1",
            "--space",
            space,
            "--pass",
            "--version",
            "2",
            "--json",
        ])
        .await;
    assert_eq!(stale.status.code(), Some(1));
    let stale_err: Value = serde_json::from_slice(&stale.stderr).unwrap();
    assert_eq!(stale_err["code"], "task.result_changed");
    assert!(
        stale_err["detail"]
            .as_str()
            .unwrap()
            .contains("is at v1; the answer was for v2")
    );

    let unknown = server
        .run(&[
            "task", "verify", "T-1", "V-99", "--space", space, "--pass", "--json",
        ])
        .await;
    assert_task_error(&unknown, "json", "not_found.generic");

    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                space,
                "--role",
                "viewer",
            ])
            .await,
    );
    let viewer = server
        .run_as(
            SECOND_USERNAME,
            &[
                "task", "verify", "T-1", "V-2", "--space", space, "--pass", "--json",
            ],
        )
        .await;
    assert_eq!(viewer.status.code(), Some(1));
    let viewer_err: Value = serde_json::from_slice(&viewer.stderr).unwrap();
    assert_eq!(viewer_err["code"], "access.role_not_allowed");
}

#[tokio::test]
async fn task_review_opens_request_lists_to_review_and_refuses_open() {
    let server = team().await;
    let space = super::helpers::create(&server, "Team").await;
    let agent = server.agent("Task agent").await;
    let t1 = create_task(&server, &space, &agent, "CLI review 1").await;
    let t2 = create_task(&server, &space, &agent, "CLI review 2").await;
    let working = create_task(&server, &space, &agent, "CLI working").await;
    for task in [&t1, &t2] {
        finish_task_simple(&server, &space, task, &agent, false).await;
    }

    let delivered = server
        .run(&["task", "show", "T-1", "--space", &space])
        .await;
    assert_success(&delivered);
    assert!(
        String::from_utf8_lossy(&delivered.stdout)
            .contains(&format!("Delivered to {}", server.username))
    );

    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                &space,
                "--role",
                "admin",
            ])
            .await,
    );
    assert_cli_review_asks(&server, &space).await;
    assert_cli_review_list_show_and_refusals(&server, &space, &working).await;
    assert_cli_solo_no_reviewer(&server).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts human and json task review responses"
)]
async fn assert_cli_review_asks(server: &Server, space: &str) {
    let human = server
        .run(&["task", "review", "T-1", "--space", space])
        .await;
    assert_success(&human);
    let human_out = String::from_utf8_lossy(&human.stdout);
    assert!(human_out.contains("to review"));
    assert!(human_out.contains("R-1"));
    assert!(human_out.contains(SECOND_USERNAME));

    let json_ask = server
        .run(&[
            "task",
            "review",
            "T-2",
            "--reviewer",
            SECOND_USERNAME,
            "--space",
            space,
            "--json",
        ])
        .await;
    assert_success(&json_ask);
    let parsed: Value = serde_json::from_slice(&json_ask.stdout).unwrap();
    assert_eq!(parsed["review"], "unreviewed");
    assert_eq!(parsed["request"]["kind"], "result");
    assert_eq!(parsed["request"]["waits_on"]["name"], SECOND_USERNAME);
}

#[expect(clippy::unwrap_used, reason = "scenario helper finishes task")]
async fn finish_task_simple(
    server: &Server,
    space: &str,
    task: &Value,
    agent: &Value,
    review: bool,
) {
    let id = task["task_id"].as_str().unwrap();
    let mut body = json!({
        "state": "done",
        "result": {"headline": "Checks run"}
    });
    if review {
        body["review"] = json!(true);
    }
    let finished = server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/finish", space_path(space)),
            body,
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(finished["outcome"], "done");
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts list to_review group, show fields and refusal exit codes"
)]
async fn assert_cli_review_list_show_and_refusals(server: &Server, space: &str, working: &Value) {
    let listed = server.run(&["task", "list", "--space", space]).await;
    assert_success(&listed);
    let table = String::from_utf8_lossy(&listed.stdout);
    assert!(table.contains("to_review\tT-1\t"));

    let listed_json = server
        .run(&["task", "list", "--space", space, "--json"])
        .await;
    assert_success(&listed_json);
    let listed_items = list_items(&listed_json);
    let to_review_count = listed_items
        .iter()
        .filter(|item| item["group"] == "to_review")
        .count();
    assert_eq!(to_review_count, 2);

    let shown = server.run(&["task", "show", "T-1", "--space", space]).await;
    assert_success(&shown);
    let shown_out = String::from_utf8_lossy(&shown.stdout);
    assert!(shown_out.contains("to review"));
    assert!(shown_out.contains(&format!("R-1 ({SECOND_USERNAME})")));

    let repeat = server
        .run(&[
            "task",
            "review",
            "T-1",
            "--reviewer",
            SECOND_USERNAME,
            "--space",
            space,
            "--json",
        ])
        .await;
    assert_eq!(repeat.status.code(), Some(1));
    let repeat_err: Value = serde_json::from_slice(&repeat.stderr).unwrap();
    assert_eq!(repeat_err["code"], "task.review_open");

    let working_key = working["key"].as_str().unwrap();
    let non_done = server
        .run(&[
            "task",
            "review",
            working_key,
            "--reviewer",
            SECOND_USERNAME,
            "--space",
            space,
            "--json",
        ])
        .await;
    assert_eq!(non_done.status.code(), Some(1));
    let non_done_err: Value = serde_json::from_slice(&non_done.stderr).unwrap();
    assert_eq!(non_done_err["code"], "task.state_invalid");
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts No reviewer yet output on CLI show and review"
)]
async fn assert_cli_solo_no_reviewer(server: &Server) {
    let solo = super::helpers::create(server, "Solo").await;
    let agent = server.agent("Solo agent").await;
    let task = create_task(server, &solo, &agent, "Solo review task").await;
    finish_task_simple(server, &solo, &task, &agent, true).await;
    let key = task["key"].as_str().unwrap();
    let shown = server.run(&["task", "show", key, "--space", &solo]).await;
    assert_success(&shown);
    let out = String::from_utf8_lossy(&shown.stdout);
    assert!(out.contains("No reviewer yet"));
    assert!(out.contains("No reviewer besides"));

    let asked = server.run(&["task", "review", key, "--space", &solo]).await;
    assert_success(&asked);
    let asked_out = String::from_utf8_lossy(&asked.stdout);
    assert!(asked_out.contains("No reviewer yet"));
    assert!(asked_out.contains("No reviewer besides"));
}

#[tokio::test]
async fn task_verdicts_and_returned_group_over_cli() {
    let server = team().await;
    let space = super::helpers::create(&server, "Team").await;
    let agent = server.agent("Task agent").await;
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
    let second_agent = server.agent_as("Second agent", SECOND_USERNAME).await;
    let t_own = create_task(&server, &space, &agent, "Owner accept task").await;
    let t_dup = create_task(&server, &space, &agent, "Duplicate target task").await;
    let t_contrib = create_task(&server, &space, &second_agent, "Contributor task").await;
    let t_working = create_task(&server, &space, &agent, "Still working task").await;
    for (task, maker) in [
        (&t_own, &agent),
        (&t_dup, &agent),
        (&t_contrib, &second_agent),
    ] {
        finish_task_simple(&server, &space, task, maker, true).await;
    }

    assert_cli_accept_and_contributor_refusal(
        &server,
        &space,
        t_own["key"].as_str().unwrap(),
        t_contrib["key"].as_str().unwrap(),
    )
    .await;
    assert_cli_return_list_show_and_stale(
        &server,
        &space,
        (
            t_own["key"].as_str().unwrap(),
            t_working["key"].as_str().unwrap(),
        ),
    )
    .await;
    assert_cli_decline_and_next_attempt(
        &server,
        &space,
        &agent,
        (
            t_own["key"].as_str().unwrap(),
            t_dup["key"].as_str().unwrap(),
        ),
    )
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts CLI accept own-party mark and contributor own-party refusal"
)]
async fn assert_cli_accept_and_contributor_refusal(
    server: &Server,
    space: &str,
    own_key: &str,
    contrib_key: &str,
) {
    let accepted = server
        .run(&[
            "task",
            "accept",
            own_key,
            "--version",
            "v1",
            "--space",
            space,
        ])
        .await;
    assert_success(&accepted);
    let accepted_out = String::from_utf8_lossy(&accepted.stdout);
    assert!(
        accepted_out.contains(&format!(
            "accepted v1 by {} · {}'s own agent's work",
            server.username, server.username
        )),
        "{accepted_out}"
    );
    let contrib_denied = server
        .run_as(
            SECOND_USERNAME,
            &[
                "task",
                "accept",
                contrib_key,
                "--version",
                "1",
                "--space",
                space,
                "--json",
            ],
        )
        .await;
    assert_eq!(contrib_denied.status.code(), Some(1));
    let err: Value = serde_json::from_slice(&contrib_denied.stderr).unwrap();
    assert_eq!(err["code"], "access.role_not_allowed");
}

async fn assert_cli_return_list_show_and_stale(
    server: &Server,
    space: &str,
    (key, working_key): (&str, &str),
) {
    let returned = server
        .run(&[
            "task",
            "return",
            key,
            "--version",
            "v1",
            "--reason",
            "Add check 2",
            "--tag",
            "needs_evidence",
            "--after",
            "1",
            "--space",
            space,
        ])
        .await;
    assert_success(&returned);
    let listed = server.run(&["task", "list", "--space", space]).await;
    assert_success(&listed);
    let table = String::from_utf8_lossy(&listed.stdout);
    assert!(table.contains(&format!("returned\t{key}\t")), "{table}");
    assert!(table.contains("Add check 2"), "{table}");

    let shown = server.run(&["task", "show", key, "--space", space]).await;
    assert_success(&shown);
    let shown_out = String::from_utf8_lossy(&shown.stdout);
    assert!(shown_out.contains("Review: returned"), "{shown_out}");
    assert!(
        shown_out.contains("Review reason: Add check 2"),
        "{shown_out}"
    );
    assert!(shown_out.contains("Verdicts:"), "{shown_out}");
    assert_cli_stale_and_non_done_refusals(server, space, (key, working_key)).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts CLI stale and non-Done verdict refusals"
)]
async fn assert_cli_stale_and_non_done_refusals(
    server: &Server,
    space: &str,
    (key, working_key): (&str, &str),
) {
    let stale = server
        .run(&[
            "task",
            "accept",
            key,
            "--version",
            "v1",
            "--space",
            space,
            "--json",
        ])
        .await;
    assert_eq!(stale.status.code(), Some(1));
    let stale_err: Value = serde_json::from_slice(&stale.stderr).unwrap();
    assert_eq!(stale_err["code"], "request.already_decided");
    assert!(
        stale_err["detail"]
            .as_str()
            .unwrap()
            .contains(&format!("already returned by {}", server.username))
    );

    let non_done = server
        .run(&[
            "task",
            "accept",
            working_key,
            "--version",
            "1",
            "--space",
            space,
            "--json",
        ])
        .await;
    assert_eq!(non_done.status.code(), Some(1));
    let non_done_err: Value = serde_json::from_slice(&non_done.stderr).unwrap();
    assert_eq!(non_done_err["code"], "task.state_invalid");
}

async fn assert_cli_decline_and_next_attempt(
    server: &Server,
    space: &str,
    agent: &Value,
    (key, dup_key): (&str, &str),
) {
    let declined = server
        .run(&[
            "task",
            "decline",
            key,
            "--version",
            "1",
            "--reason",
            "duplicate",
            "--of",
            dup_key,
            "--after",
            "2",
            "--space",
            space,
        ])
        .await;
    assert_success(&declined);
    let declined_out = String::from_utf8_lossy(&declined.stdout);
    assert!(
        declined_out.contains(&format!("declined: duplicate of {dup_key}")),
        "{declined_out}"
    );
    let listed = server
        .run(&["task", "list", "--space", space, "--json"])
        .await;
    assert_success(&listed);
    assert!(
        !list_items(&listed)
            .iter()
            .any(|item| item["key"] == key && item["group"] == "returned")
    );
    assert_cli_next_attempt_show(server, space, agent).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts CLI next attempt show output"
)]
async fn assert_cli_next_attempt_show(server: &Server, space: &str, agent: &Value) {
    let t_next = create_task(server, space, agent, "CLI next attempt task").await;
    let next_key = t_next["key"].as_str().unwrap();
    finish_task_simple(server, space, &t_next, agent, true).await;
    assert_success(
        &server
            .run(&[
                "task",
                "return",
                next_key,
                "--version",
                "v1",
                "--reason",
                "Try attempt 2",
                "--space",
                space,
            ])
            .await,
    );
    let claimed = server
        .json(
            Method::POST,
            &format!("{}/tasks/{next_key}/claim", space_path(space)),
            json!({}),
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(claimed["attempt"], 2);
    let shown = server
        .run(&["task", "show", next_key, "--space", space])
        .await;
    assert_success(&shown);
    assert!(String::from_utf8_lossy(&shown.stdout).contains("Attempt: 2"));
}

async fn assert_qualified_localhost_is_a_reference(server: &Server, space: &str) {
    let shown = server
        .run(&["task", "show", &format!("localhost/{space}#T-1")])
        .await;
    let stderr = String::from_utf8_lossy(&shown.stderr);
    assert!(!stderr.contains("link"), "{stderr}");
}

#[tokio::test]
async fn task_show_results_lists_every_version_newest_first() {
    let (server, space, agent) = task_context().await;
    let retry = server.agent("Retry agent").await;
    let task = create_task(&server, &space, &agent, "Two attempts").await;
    finish_attempts(&server, &space, &task, &[&agent, &retry]).await;
    let args = ["task", "show", "T-1", "--space", &space, "--results"];
    let output = server.run(&output_args("json", &args)).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    assert!(next_command(&output).is_none());
    let items = list_items(&output);
    assert_eq!(
        json!(items),
        result_page(&server, &space, "T-1").await["items"]
    );
    assert_eq!(items[0]["version"], 2);
    assert_eq!(items[0]["agent_name"], "Retry agent");
    assert_eq!(items[0]["result"]["headline"], "Attempt 2");
    assert_eq!(items[1]["version"], 1);
    assert_eq!(items[1]["agent_name"], "Task agent");
    assert_eq!(items[1]["review"], "changes_requested");
    assert_eq!(items[1]["review_words"], "returned");
    assert_eq!(items[1]["verdicts"][0]["reason"], "Attempt 1 needs work");
    let expected = items.iter().map(|item| {
        let version = item["version"].as_u64().unwrap();
        let mut text = format!(
            "v{version} · {} · {} · {}\nHeadline: Attempt {version}\nDeliverables: None stated.\nDecisions: None stated.\nVerified: None stated.\nOpen: None stated.\nNext: Step {version}\nConfidence: None stated.",
            item["review_words"].as_str().unwrap(), item["agent_name"].as_str().unwrap(),
            human_time(&item["created_at"]));
        if version == 1 {
            let verdict = &item["verdicts"][0];
            text.push_str(&format!("\nVerdicts: \n  {} ({}, {})",
                verdict["words"].as_str().unwrap(), verdict["channel"].as_str().unwrap(),
                human_time(&verdict["at"])));
        }
        text
    }).collect::<Vec<_>>().join("\n\n");
    let human = server.run(&args).await;
    assert_success(&human);
    assert!(human.stderr.is_empty());
    assert_eq!(
        String::from_utf8(human.stdout).unwrap(),
        format!("{expected}\n")
    );
}

#[tokio::test]
async fn task_show_results_continues_past_one_page() {
    let (server, space, agent) = task_context().await;
    let task = create_task(&server, &space, &agent, "Many attempts").await;
    finish_attempts(&server, &space, &task, &[&agent; 26]).await;
    for mode in ["human", "json"] {
        let (first, last) = task_pages(
            &server,
            &["task", "show", "T-1", "--space", &space, "--results"],
            mode,
        )
        .await;
        if mode == "json" {
            let items = list_items(&first);
            let versions: Vec<_> = items
                .iter()
                .map(|item| item["version"].as_u64().unwrap())
                .collect();
            assert_eq!(versions, (2..=26).rev().collect::<Vec<_>>());
            let last_items = list_items(&last);
            assert_eq!(last_items.len(), 1);
            assert_eq!(last_items[0]["version"], 1);
            for item in items.iter().chain(&last_items) {
                assert_eq!(
                    item["result"]["headline"],
                    format!("Attempt {}", item["version"])
                );
            }
        } else {
            let text = String::from_utf8(first.stdout).unwrap();
            assert!(text.ends_with("\n25 of 26 shown.\n"));
            let heads: Vec<_> = text.lines().filter(|line| line.starts_with('v')).collect();
            assert_eq!(heads.len(), 25);
            for (head, version) in heads.iter().zip((2..=26).rev()) {
                assert!(head.starts_with(&format!("v{version} · ")));
            }
            let text = String::from_utf8(last.stdout).unwrap();
            assert!(text.starts_with("v1 · "));
            assert!(!text.contains("shown."));
        }
    }
}

#[tokio::test]
async fn task_show_results_reads_one_version_none_or_refuses() {
    let server = team().await;
    let space = create(&server, "Results").await;
    let agent = server.agent("Task agent").await;
    let draft = create_task(&server, &space, &agent, "Draft only").await;
    let path = format!(
        "{}/tasks/{}",
        space_path(&space),
        draft["task_id"].as_str().unwrap()
    );
    let result = json!({"result":{"headline":"Draft"}});
    server
        .json(Method::PATCH, &path, result, agent["access_token"].as_str())
        .await;
    let args = ["task", "show", "T-1", "--space", &space, "--results"];
    for mode in ["human", "json"] {
        let output = server.run(&output_args(mode, &args)).await;
        assert_success(&output);
        assert!(output.stderr.is_empty());
        let expected = if mode == "json" { "" } else { "\n" };
        assert_eq!(output.stdout, expected.as_bytes());
    }
    let plain = server
        .run(&["task", "show", "T-1", "--space", &space, "--json"])
        .await;
    assert_success(&plain);
    assert_eq!(body(&plain)["result"]["headline"], "Draft");
    assert_eq!(body(&plain)["result_version"], 0);
    let task = create_task(&server, &space, &agent, "One ending").await;
    finish_attempts(&server, &space, &task, &[&agent]).await;
    let args = ["task", "show", "T-2", "--space", &space, "--results"];
    let output = server.run(&output_args("json", &args)).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    assert!(next_command(&output).is_none());
    let items = list_items(&output);
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0],
        result_page(&server, &space, "T-2").await["items"][0]
    );
    assert_eq!(items[0]["version"], 1);
    let human = server.run(&args).await;
    assert_success(&human);
    assert!(human.stderr.is_empty());
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.starts_with("v1 · "));
    assert_eq!(text.lines().filter(|line| line.starts_with('v')).count(), 1);
    assert!(!text.contains("shown."));
    let qualified = format!("team/{space}");
    let args = [
        "task",
        "show",
        "T-2",
        "--space",
        &qualified,
        "--results",
        "--json",
    ];
    let refused = server.run_as(SECOND_USERNAME, &args).await;
    assert_task_error(&refused, "json", "not_found.generic");
}

#[tokio::test]
async fn task_list_narrows_to_a_goal_and_prints_it() {
    let (server, space, agent) = task_context().await;
    let set = server
        .run(&[
            "goal",
            "set",
            "--space",
            &space,
            "--title",
            "Launch plan",
            "--outcome",
            "Ship the release",
            "--check",
            "Tests pass",
            "--due",
            "2099-12-05",
        ])
        .await;
    assert_success(&set);
    server
        .json(
            Method::POST,
            &format!("{}/tasks", space_path(&space)),
            json!({"title":"Goal work", "goal":"G-1"}),
            agent["access_token"].as_str(),
        )
        .await;
    create_task(&server, &space, &agent, "Unfiled work").await;
    assert_goal_task_list_and_show(&server, &space).await;
}

async fn assert_goal_task_list_and_show(server: &Server, space: &str) {
    let g1 = server
        .run(&["task", "list", "--space", space, "--goal", "G-1"])
        .await;
    assert_success(&g1);
    let g1_text = String::from_utf8_lossy(&g1.stdout);
    assert!(g1_text.starts_with("Group\tKey\tTitle\tGoal\t"));
    assert!(
        g1_text.contains("working\tT-1\tGoal work\tG-1\t") && !g1_text.contains("Unfiled work")
    );

    let g1_json = server
        .run(&["task", "list", "--space", space, "--goal", "G-1", "--json"])
        .await;
    assert_success(&g1_json);
    let credentials = server.credentials();
    let web_g1 = server
        .json(
            Method::GET,
            &format!("{}/tasks?goal=G-1", space_path(space)),
            json!(null),
            credentials["access_token"].as_str(),
        )
        .await;
    assert_eq!(json!(list_items(&g1_json)), web_g1["items"]);

    let unfiled_list = server
        .run(&["task", "list", "--space", space, "--goal", "unfiled"])
        .await;
    assert_success(&unfiled_list);
    let unfiled_text = String::from_utf8_lossy(&unfiled_list.stdout);
    assert!(
        unfiled_text.contains("working\tT-2\tUnfiled work\tUnfiled\t")
            && !unfiled_text.contains("Goal work")
    );

    for (key, expected) in [
        ("T-1", "Goal: G-1 · Launch plan\n"),
        ("T-2", "Goal: Unfiled\n"),
    ] {
        let shown = server.run(&["task", "show", key, "--space", space]).await;
        assert_success(&shown);
        assert!(String::from_utf8_lossy(&shown.stdout).contains(expected));
    }
}

#[tokio::test]
async fn task_checkpoint_refuses_bad_steps_and_missing_headline() {
    let server = Server::start().await;
    for (flags, named) in [
        (
            ["--headline", "Drafted", "--steps", "3"].as_slice(),
            "Steps must be done/of, such as 3/7.",
        ),
        (["--steps", "3/7"].as_slice(), "--headline <HEADLINE>"),
    ] {
        let arguments = [["task", "checkpoint", "T-1", "--json"].as_slice(), flags].concat();
        let refused = server.run(&arguments).await;
        assert_usage(&refused);
        let error = String::from_utf8_lossy(&refused.stderr);
        assert!(error.contains(named), "{error}");
    }
}

#[tokio::test]
async fn task_show_results_names_another_persons_agent_for_cli_reader() {
    let server = team().await;
    let space = create(&server, "Team").await;
    let added = server
        .run(&[
            "member",
            "add",
            SECOND_USERNAME,
            "--space",
            &space,
            "--role",
            "contributor",
        ])
        .await;
    assert_success(&added);
    let agent = server.agent("Harbor").await;
    let task = create_task(&server, &space, &agent, "Shared task").await;
    finish_attempts(&server, &space, &task, &[&agent]).await;
    let owner = server
        .run(&["task", "show", "T-1", "--space", &space, "--results"])
        .await;
    assert_success(&owner);
    let owner_text = String::from_utf8(owner.stdout).unwrap();
    let owner_head = owner_text.lines().next().unwrap();
    assert!(owner_head.contains(" · Harbor · "), "{owner_head}");
    assert!(!owner_head.contains("'s Harbor"), "{owner_head}");
    let sponsor = &server.username;
    let other = server
        .run_as(
            SECOND_USERNAME,
            &["task", "show", "T-1", "--space", &space, "--results"],
        )
        .await;
    assert_success(&other);
    let other_text = String::from_utf8(other.stdout).unwrap();
    let other_head = other_text.lines().next().unwrap();
    let qualified = format!("{sponsor}'s Harbor");
    assert!(
        other_head.contains(&format!(" · {qualified} · ")),
        "{other_head}"
    );
    assert!(
        !other_head.contains(&format!("{sponsor}'s {qualified}")),
        "{other_head}"
    );
    assert!(
        !other_head.contains(&format!(" for {sponsor}")),
        "{other_head}"
    );
}

#[tokio::test]
async fn task_show_results_keeps_relayed_verdict_words_bare_for_cli_reader() {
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
                "owner",
            ])
            .await,
    );
    let harbor = server.agent("Harbor").await;
    let task = create_task(&server, &space, &harbor, "Relayed result").await;
    finish_attempts(&server, &space, &task, &[&harbor]).await;
    server
        .json(
            Method::POST,
            &format!("{}/tasks/T-1/return", space_path(&space)),
            json!({"version":1,"reason":"Add evidence.","quote":"Return it for evidence."}),
            harbor["access_token"].as_str(),
        )
        .await;
    let sponsor = &server.username;
    let other = server
        .run_as(
            SECOND_USERNAME,
            &[
                "task",
                "show",
                "T-1",
                "--space",
                &space,
                "--results",
                "--json",
            ],
        )
        .await;
    assert_success(&other);
    let verdict = &list_items(&other)[0]["verdicts"][0];
    assert_eq!(
        verdict["relay"]["agent"]["name"],
        format!("{sponsor}'s Harbor")
    );
    assert_eq!(verdict["channel"], "relayed by Harbor (Harbor)");
}
