use std::process::Output;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::{Duration, Instant, sleep};

use crate::helpers::{
    Server, WAIT, assert_success, body, create, create_task, finish_attempts, human_time,
    list_items,
};

#[tokio::test]
async fn inbox_list_and_show_read_updates_without_marking_them() {
    let server = Server::signed_in().await;
    let space = create(&server, "Annual plans").await;
    let agent = server.agent("Harbor").await;
    let task = create_task(&server, &space, &agent, "Launch report").await;
    finish_attempts(&server, &space, &task, &[&agent]).await;
    let items = wait_for_updates(&server).await;
    let output = server.run(&["inbox", "list"]).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    assert_list(&server, &items, &output).await;
    let result = items.iter().find(|item| item["kind"] == "result").unwrap();
    let shown_task = server
        .run(&["task", "show", "T-1", "--space", &space, "--json"])
        .await;
    assert_success(&shown_task);
    assert_eq!(result["short_link"], body(&shown_task)["short_link"]);
    assert!(result["short_link"].is_string());
    assert_show(&server, result).await;
    let security = items
        .iter()
        .find(|item| item["kind"] == "security")
        .unwrap();
    assert_show(&server, security).await;
    assert_unread_and_refusal(&server, &items).await;
}

async fn assert_unread_and_refusal(server: &Server, items: &[Value]) {
    let web = server.web_session(&server.username).await;
    let unread = server
        .internal_json(
            Method::GET,
            "/v1/namespaces/team/inbox",
            Value::Null,
            Some(&web),
        )
        .await;
    assert!(
        unread["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["read"] == false)
    );
    assert!(items.iter().all(|item| item.get("read").is_none()));
    let missing = server.run(&["inbox", "show", "up_zzzz"]).await;
    assert_eq!(missing.status.code(), Some(4));
    assert!(
        String::from_utf8_lossy(&missing.stderr)
            .contains("Update up_zzzz doesn't exist or you don't have access.")
    );
    let help = server.run(&["--help"]).await;
    assert_success(&help);
    assert!(
        String::from_utf8_lossy(&help.stdout)
            .contains("Read your Inbox in the namespace the CLI acts in")
    );
}

async fn assert_list(server: &Server, items: &[Value], output: &Output) {
    let expected = items.iter().map(update_line).collect::<Vec<_>>().join("\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "Your Inbox in Team, newest first. Requests are in lorebay request list.\n{expected}\n"
        )
    );
    assert!(
        items
            .windows(2)
            .all(|pair| pair[0]["occurred_at"].as_str() >= pair[1]["occurred_at"].as_str())
    );
    let api = server
        .json(
            Method::GET,
            "/v1/namespaces/team/inbox?limit=50",
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    assert_eq!(json!(items), api["items"]);
    let page = server
        .run(&[
            "inbox",
            "list",
            "--after",
            items[0]["id"].as_str().unwrap(),
            "--json",
        ])
        .await;
    assert_success(&page);
    assert_eq!(list_items(&page), items[1..]);
}

async fn wait_for_updates(server: &Server) -> Vec<Value> {
    let deadline = Instant::now() + WAIT;
    loop {
        let output = server.run(&["inbox", "list", "--json"]).await;
        assert_success(&output);
        let items = list_items(&output);
        if items.iter().any(|item| item["kind"] == "result")
            && items.iter().any(|item| item["kind"] == "security")
        {
            return items;
        }
        assert!(
            Instant::now() < deadline,
            "Inbox indexing did not finish: {output:?}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}

fn update_line(item: &Value) -> String {
    let text = item["text"]
        .as_str()
        .unwrap()
        .lines()
        .collect::<Vec<_>>()
        .join(" · ");
    let time = human_time(&item["occurred_at"]);
    [
        item["id"].as_str(),
        item["label"].as_str(),
        Some(text.as_str()),
        item["space"]["name"].as_str(),
        Some(time.as_str()),
        item["short_link"].as_str(),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

async fn assert_show(server: &Server, item: &Value) {
    let id = item["id"].as_str().unwrap();
    let api = server
        .json(
            Method::GET,
            &format!("/v1/namespaces/team/inbox/{id}"),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    let json = server.run(&["inbox", "show", id, "--json"]).await;
    assert_success(&json);
    assert_eq!(body(&json), api);
    let output = server.run(&["inbox", "show", id]).await;
    assert_success(&output);
    let mut lines = vec![update_line(item)];
    for record in api["records"].as_array().unwrap() {
        lines.push(
            ["key", "title", "state", "short_link"]
                .into_iter()
                .filter_map(|field| record[field].as_str())
                .collect::<Vec<_>>()
                .join(" · "),
        );
        lines.push(format!(
            "Read it: {}",
            record["read_command"].as_str().unwrap()
        ));
        if item["kind"] == "result" {
            assert_eq!(record["key"], "T-1");
            assert_eq!(record["title"], "Launch report");
            assert_eq!(record["state"], "Done");
        }
    }
    if let Some(action) = api["action"].as_object() {
        lines.push(format!(
            "{}: {}",
            action["label"].as_str().unwrap(),
            action["url"].as_str().unwrap()
        ));
    }
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{}\n", lines.join("\n"))
    );
}
