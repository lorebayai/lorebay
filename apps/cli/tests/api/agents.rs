use std::io::Write;
use std::process::Output;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::time::timeout;

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, assert_success, assert_write_retries, body, create, create_task,
    list_items, terminal,
};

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
    assert!(text.contains(" in Work"), "{text}");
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
async fn agent_remove_with_sponsor_succeeds_for_org_admin_outside_private_space() {
    let server = Server::signed_in().await;
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let created = server
        .run_as(
            SECOND_USERNAME,
            &["space", "create", "Hidden", "--visibility", "private"],
        )
        .await;
    assert_success(&created);
    let agent = server.agent_as("Hidden helper", SECOND_USERNAME).await;
    create_task(&server, "hidden", &agent, "Work in hidden").await;
    let listed = server
        .run_as(SECOND_USERNAME, &["agent", "list", "--json"])
        .await;
    assert_success(&listed);
    let agent_id = list_items(&listed)[0]["id"].as_str().unwrap().to_owned();

    let (mut child, mut input) = terminal(
        &server,
        &[
            "agent",
            "remove",
            &agent_id,
            "--space",
            "hidden",
            "--sponsor",
            SECOND_USERNAME,
        ],
    );
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut preview = String::new();
    timeout(WAIT, async {
        loop {
            let mut line = String::new();
            let read = stderr.read_line(&mut line).await.unwrap();
            assert_ne!(read, 0, "agent remove did not show its prompt: {preview}");
            preview.push_str(&line);
            if line == "Confirm agent control? [y/N]\n" {
                break;
            }
        }
    })
    .await
    .expect("agent remove timed out waiting for confirmation prompt");
    assert!(preview.contains("Outcome: preview"), "{preview}");
    input.write_all(b"y\n").unwrap();
    let mut output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    stderr.read_to_end(&mut output.stderr).await.unwrap();
    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("Outcome: done"));
}
