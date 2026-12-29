use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::{Duration, Instant, sleep};

use crate::helpers::{
    Server, WAIT, assert_success, create, create_task, finish_attempts, human_time, list_items,
};

#[tokio::test]
async fn feed_list_prints_cards_newest_first_across_spaces() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team work").await;
    let other = create(&server, "Annual plans").await;
    let agent = server.agent("Harbor").await;
    for space in [&space, &other] {
        let task = create_task(&server, space, &agent, "Launch report").await;
        finish_attempts(&server, space, &task, &[&agent]).await;
    }
    let cards = wait_for_cards(&server, &["--kind", "results"], 2).await;
    assert!(
        cards
            .windows(2)
            .all(|pair| pair[0]["newest_at"].as_str() >= pair[1]["newest_at"].as_str())
    );
    assert_success(&server.run(&["space", "use", &space]).await);
    let output = server.run(&["feed", "list"]).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.starts_with("What changed in Team, newest first\n"));
    let all = server.run(&["feed", "list", "--json"]).await;
    assert_success(&all);
    let api = server
        .json(
            Method::GET,
            "/v1/namespaces/team/feed?limit=20",
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    assert_eq!(json!(list_items(&all)), api["items"]);
    let mut previous = 0;
    for card in list_items(&all) {
        let record = &card["record"];
        let name = card["space"]["name"].as_str().unwrap();
        let anchor = if record["kind"] == "space" {
            format!("{name} · outside any goal or task")
        } else {
            format!(
                "{} · {} · {} · {} · {name}",
                record["key"].as_str().unwrap(),
                record["title"].as_str().unwrap(),
                record["state"].as_str().unwrap(),
                record["short_link"].as_str().unwrap()
            )
        };
        let index = text.find(&anchor).unwrap();
        assert!(index > previous);
        previous = index;
        for line in card["lines"].as_array().unwrap() {
            assert!(text.contains(&format!(
                "  {} · {}\n",
                line["text"].as_str().unwrap(),
                human_time(&line["at"])
            )));
        }
        assert!(card.get("seen").is_none());
    }
    assert!(text.contains("Annual plans") && text.contains("outside any goal or task"));
    assert!(!text.contains("caught up") && !text.contains("seen"));
}

#[tokio::test]
async fn feed_list_prints_returned_task_as_returned() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team work").await;
    let agent = server.agent("Harbor").await;
    let task = create_task(&server, &space, &agent, "Launch report").await;
    finish_attempts(&server, &space, &task, &[&agent]).await;
    wait_for_cards(&server, &["--kind", "results"], 1).await;
    let key = task["key"].as_str().unwrap();
    let returned = server
        .run(&[
            "task",
            "return",
            key,
            "--version",
            "v1",
            "--reason",
            "Too short",
            "--space",
            &space,
        ])
        .await;
    assert_success(&returned);

    let output = server.run(&["feed", "list", "--space", &space]).await;

    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Launch report · returned · "), "{text}");
}

async fn wait_for_cards(server: &Server, options: &[&str], count: usize) -> Vec<Value> {
    let deadline = Instant::now() + WAIT;
    loop {
        let output = server
            .run(&[&["feed", "list", "--json"][..], options].concat())
            .await;
        assert_success(&output);
        let cards = list_items(&output);
        if cards.len() == count {
            return cards;
        }
        assert!(
            Instant::now() < deadline,
            "Feed indexing did not finish: {output:?}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}
