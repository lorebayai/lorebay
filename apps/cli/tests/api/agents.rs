use std::process::{Output, Stdio};

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, assert_success, assert_write_retries, body, create, create_task,
    list_items, next_command, run_list_hint,
};

#[tokio::test]
async fn agent_list_returns_next_page_when_cursor_is_given() {
    let server = Server::signed_in_with(json!({
        "identity": {"agent_sign_in_limit": 50, "agent_sign_in_rate_limit": 50}
    }))
    .await;
    for number in 0..26 {
        server.agent(&format!("Agent {number:02}")).await;
    }
    for mode in ["human", "json"] {
        let arguments = if mode == "json" {
            vec!["agent", "list", "--namespace", "team", "--json"]
        } else {
            vec!["agent", "list", "--namespace", "team"]
        };
        let first = server.run(&arguments).await;
        assert_success(&first);
        let next = if mode == "json" {
            assert!(first.stderr.is_empty());
            assert_eq!(list_items(&first).len(), 25);
            let first_stdout = String::from_utf8_lossy(&first.stdout);
            assert!(!first_stdout.contains("shown."));
            let lines: Vec<Value> = first_stdout
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(lines.len(), 26);
            assert_eq!(lines.last().unwrap().as_object().unwrap().len(), 1);
            next_command(&first).unwrap()
        } else {
            let first_stdout = String::from_utf8_lossy(&first.stdout);
            assert_eq!(first_stdout.lines().count(), 27);
            assert!(first_stdout.ends_with("\n25 of 26 shown.\n"));
            String::from_utf8_lossy(&first.stderr)
                .trim()
                .strip_prefix("Next page: ")
                .unwrap()
                .to_owned()
        };
        assert!(next.starts_with("lorebay agent list --namespace 'team' --after '"));
        assert_eq!(next.ends_with(" --json"), mode == "json");
        let last = run_list_hint(&server, &next).await;
        assert_success(&last);
        assert!(last.stderr.is_empty());
        if mode == "json" {
            assert_eq!(list_items(&last).len(), 1);
            assert_eq!(list_items(&last)[0]["name"], "Agent 25");
            assert!(next_command(&last).is_none());
        } else {
            let table = String::from_utf8_lossy(&last.stdout);
            assert_eq!(table.lines().count(), 2);
            assert!(table.lines().nth(1).unwrap().contains("\tAgent 25\t"));
            assert!(!table.contains("shown."));
            assert!(!next.contains("--json"));
        }
    }
}

#[tokio::test]
async fn agent_list_prints_count_on_later_part_when_more_remain() {
    let server = Server::signed_in_with(json!({
        "identity": {"agent_sign_in_limit": 60, "agent_sign_in_rate_limit": 60}
    }))
    .await;
    for number in 0..51 {
        server.agent(&format!("Agent {number:02}")).await;
    }
    let page1 = server.run(&["agent", "list", "--namespace", "team"]).await;
    assert_success(&page1);
    assert!(String::from_utf8_lossy(&page1.stdout).ends_with("\n25 of 51 shown.\n"));
    let next1 = String::from_utf8_lossy(&page1.stderr).trim().to_owned();
    let page2 = run_list_hint(&server, &next1).await;
    assert_success(&page2);
    assert!(String::from_utf8_lossy(&page2.stdout).ends_with("\n25 of 51 shown.\n"));
    let next2 = String::from_utf8_lossy(&page2.stderr).trim().to_owned();
    let page2_json = run_list_hint(&server, &format!("{next1} --json")).await;
    assert_success(&page2_json);
    assert!(page2_json.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&page2_json.stdout).contains("shown."));
    let page3 = run_list_hint(&server, &next2).await;
    assert_success(&page3);
    assert!(page3.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&page3.stdout).contains("shown."));
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one disconnect scenario checks first human output and retained JSON history"
)]
async fn agent_disconnect_keeps_agent_and_connection_history() {
    let server = Server::signed_in().await;
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let name = "Claude Code / home? #+%";
    let space = create(&server, "Work").await;
    let tokens = server.agent(name).await;
    let task = create_task(&server, &space, &tokens, "Work before disconnect").await;
    server.agent("Zulu live").await;
    let before = server.run(&["agent", "list", "--json"]).await;
    assert_success(&before);
    assert_eq!(list_items(&before)[0]["name"], name);
    let id = list_items(&before)[0]["id"].as_str().unwrap().to_owned();
    let human = server.run(&["agent", "disconnect", &id, "--yes"]).await;
    assert_success(&human);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("Goals released: 0"));
    assert!(text.contains("Tasks canceled: 1"));
    assert!(text.contains(task["key"].as_str().unwrap()));
    assert!(text.contains("(space "));
    let output = server
        .run(&["agent", "disconnect", &id, "--yes", "--json"])
        .await;
    assert_success(&output);
    assert_eq!(body(&output)["agent"]["id"], id);
    assert_eq!(body(&output)["agent"]["state"], "disconnected");
    assert!(body(&output)["agent"]["sign_ins"].is_array());
    let repeated = server
        .run_as(
            SECOND_USERNAME,
            &[
                "agent",
                "disconnect",
                &id,
                "--sponsor",
                &server.username,
                "--yes",
                "--json",
            ],
        )
        .await;
    assert_eq!(repeated.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&repeated.stderr).unwrap();
    assert_eq!(error["code"], "access.role_not_allowed");
    assert_human_and_repeated_disconnect(&server, &id, &output).await;
    assert!(
        server.credentials()["pending"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let after = server.run(&["agent", "list", "--json"]).await;
    assert_success(&after);
    let items = list_items(&after);
    assert_eq!(
        items
            .iter()
            .map(|agent| agent["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Zulu live", name]
    );
    assert_eq!(items[1]["id"], id);
    assert_eq!(items[1]["state"], "disconnected");
    let shown = server.run(&["agent", "show", &id, "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["sign_ins"][0]["state"], "disconnected");
    assert_write_retries(&server).await;
}

async fn assert_human_and_repeated_disconnect(server: &Server, id: &str, first: &Output) {
    let human = server.run(&["agent", "disconnect", id, "--yes"]).await;
    assert_success(&human);
    let out = String::from_utf8_lossy(&human.stdout);
    assert!(out.contains("Outcome: done") && out.contains("State: disconnected"));
    let repeated = server
        .run(&["agent", "disconnect", id, "--yes", "--json"])
        .await;
    assert_success(&repeated);
    assert_eq!(body(&repeated)["agent"], body(first)["agent"]);
    assert_eq!(body(first)["outcome"], "done");
}

#[tokio::test]
async fn agent_disconnect_fails_with_server_error_when_agent_is_unknown() {
    let server = Server::signed_in().await;
    server.agent("Keep me").await;
    for mode in ["human", "json"] {
        let mut arguments = vec![
            "agent",
            "disconnect",
            "00000000-0000-0000-0000-000000000001",
            "--yes",
        ];
        if mode == "json" {
            arguments.push("--json");
        }
        let output = server.run(&arguments).await;
        assert_eq!(output.status.code(), Some(4));
        assert!(output.stdout.is_empty());
        assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
        if mode == "json" {
            let error: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(error["code"], "not_found.generic");
            assert_eq!(error["exit_code"], 4);
            assert!(error["detail"].is_string());
            assert_eq!(error["status"], 404);
        } else {
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("It doesn't exist or you don't have access.")
            );
        }
        assert!(
            server.credentials()["pending"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    for id in ["not-a-uuid", "00000000000000000000000000000001"] {
        for sub in ["disconnect", "disconnect-sign-in"] {
            let out = server.run(&["agent", sub, id, "--yes", "--json"]).await;
            assert_eq!(out.status.code(), Some(4), "{out:?}");
            assert!(String::from_utf8_lossy(&out.stderr).contains("not_found.generic"));
        }
    }
    let list = server.run(&["agent", "list", "--json"]).await;
    assert_success(&list);
    assert_eq!(list_items(&list)[0]["name"], "Keep me");
}

#[tokio::test]
async fn agent_disconnect_cancels_when_input_is_not_terminal() {
    let server = Server::signed_in().await;
    server.agent("Keep me").await;
    let listed = server.run(&["agent", "list", "--json"]).await;
    assert_success(&listed);
    let id = list_items(&listed)[0]["id"].as_str().unwrap().to_owned();
    let mut command = server.cli(&["agent", "disconnect", &id, "--json"]);
    let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
    let _ = child.stdin.take().unwrap().write_all(b"yes\n").await;
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(
        error["detail"],
        "This needs confirming. Run it again with --yes."
    );
    assert_eq!(error["code"], "cli.cancelled");
    assert_eq!(error["exit_code"], 2);
    let list = server.run(&["agent", "list", "--json"]).await;
    assert_success(&list);
    assert_eq!(list_items(&list)[0]["name"], "Keep me");
}

#[tokio::test]
async fn agent_list_escapes_control_characters_in_server_text() {
    let server = Server::signed_in().await;
    let name = "Agent\u{1b}[31m\n\t\r\u{7}";
    server.agent(name).await;
    let saved = server.run(&["agent", "list", "--json"]).await;
    assert_success(&saved);
    let id = list_items(&saved)[0]["id"].as_str().unwrap().to_owned();
    let human = server.run(&["agent", "list"]).await;
    assert_success(&human);
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("Agent\\u{1b}[31m\\n\\t\\r\\u{7}"));
    assert!(text.contains(&id));
    assert_eq!(text.lines().count(), 2);
    let json = server.run(&["agent", "list", "--json"]).await;
    assert_success(&json);
    assert_eq!(list_items(&json)[0]["name"], name);
    let cancelled = server.run(&["agent", "disconnect", &id]).await;
    assert_eq!(cancelled.status.code(), Some(2));
    let stderr = String::from_utf8(cancelled.stderr).unwrap();
    assert!(!stderr.contains('\u{1b}'));
    assert_eq!(stderr.lines().count(), 1);
    assert!(stderr.contains("This needs confirming. Run it again with --yes."));
}

#[tokio::test]
async fn agent_list_preserves_field_errors_when_after_is_invalid() {
    let server = Server::signed_in().await;
    for mode in ["human", "json"] {
        let mut arguments = vec!["agent", "list", "--after", "invalid"];
        if mode == "json" {
            arguments.push("--json");
        }
        let output = server.run(&arguments).await;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
        if mode == "json" {
            let error: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(error["code"], "validation.failed");
            assert_eq!(error["exit_code"], 2);
            assert_eq!(error["errors"][0]["field"], "cursor");
            assert!(error["errors"][0]["detail"].is_string());
        } else {
            assert_eq!(
                String::from_utf8_lossy(&output.stderr),
                "Send a cursor this list returned.\n"
            );
        }
    }
}
