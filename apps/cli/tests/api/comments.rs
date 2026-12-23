use reqwest::Method;
use serde_json::{Value, json};

use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use crate::helpers::{
    Server, assert_json_error, assert_success, body, create, create_entry, list_items,
    next_command, space_path, terminal_answer,
};

#[tokio::test]
async fn comment_writes_list_in_threads_and_confirm_number_and_record() {
    let (server, space) = commented_space().await;
    let add = comment(&server, &space, &["add", "K-1", "--body", "First"]).await;
    assert_eq!(add, "Added comment 1 on K-1.\n");
    let reply = ["add", "K-1", "--body", "Reply", "--reply-to", "1"];
    comment(&server, &space, &reply).await;
    let edit = comment(&server, &space, &["edit", "K-1", "2", "--body", "Edited"]).await;
    assert_eq!(edit, "Edited comment 2 on K-1.\n");
    let revision = server
        .run(&["knowledge", "show", "K-1", "--space", &space, "--json"])
        .await;
    let version = body(&revision)["version"].to_string();
    let change = [
        "knowledge",
        "edit",
        "K-1",
        "--space",
        &space,
        "--version",
        &version,
        "--content",
        "Changed",
    ];
    assert_success(&server.run(&change).await);

    let listed = comment(&server, &space, &["list", "K-1"]).await;
    let lines: Vec<_> = listed.lines().collect();
    assert!(lines[0].starts_with(&format!("1 · {} · ", server.username)));
    assert!(lines[0].ends_with(" · on v1 · First"), "{listed}");
    assert!(lines[1].starts_with("  2 · ") && lines[1].ends_with(" · on v1 · Edited"));
    for record in [
        format!("team/{space}#K-1"),
        format!("{}/team/{space}/knowledge/K-1", server.url),
    ] {
        let output = server.run(&["comment", "list", &record]).await;
        assert_success(&output);
        assert_eq!(String::from_utf8_lossy(&output.stdout), listed, "{record}");
    }
    let json_list = ["comment", "list", "K-1", "--space", &space, "--json"];
    assert_eq!(list_items(&server.run(&json_list).await).len(), 2);

    let deleted = comment(&server, &space, &["delete", "K-1", "1"]).await;
    assert_eq!(deleted, "Deleted comment 1 on K-1.\n");
    let listed = comment(&server, &space, &["list", "K-1"]).await;
    assert!(
        listed.starts_with("1 · Comment deleted\n  2 · "),
        "{listed}"
    );

    propose(&server, &space).await;
    let proposed = comment(&server, &space, &["add", "R-1", "--body", "Why?"]).await;
    assert!(proposed.starts_with("Added comment 1 on the change to K-"));
}

#[tokio::test]
async fn comment_list_next_page_names_the_kept_space_by_id() {
    let (server, space) = commented_space().await;
    for number in 0..26 {
        let body = format!("Note {number}");
        comment(&server, &space, &["add", "K-1", "--body", &body]).await;
    }
    assert_success(&server.run(&["space", "use", &space]).await);

    let listed = server.run(&["comment", "list", "K-1", "--json"]).await;

    let id = server.credentials()["kept_space"]["id"].clone();
    let by_id = format!("--space 'team/{}'", id.as_str().unwrap_or_default());
    assert!(next_command(&listed).unwrap_or_default().contains(&by_id));
}

#[tokio::test]
async fn comment_remove_calls_nothing_without_terminal_or_yes() {
    let (server, space) = commented_space().await;
    comment(&server, &space, &["add", "K-1", "--body", "Secret"]).await;
    let remove = ["comment", "remove", "K-1", "1", "--space", &space];
    let refused = server.run(&[&remove[..], &["--json"]].concat()).await;
    assert_json_error(&refused, 2, "cli.cancelled");
    let listed = comment(&server, &space, &["list", "K-1"]).await;
    assert!(listed.contains("Secret"));

    let removed = terminal_answer(&server, &remove, b"y\n").await;

    assert_success(&removed);
    assert_eq!(
        String::from_utf8_lossy(&removed.stdout),
        "Removed the text of comment 1 on K-1.\n"
    );
    assert!(String::from_utf8_lossy(&removed.stderr).contains("can't be brought back"));
    let listed = comment(&server, &space, &["list", "K-1"]).await;
    assert!(listed.contains(&format!("removed by {}", server.username)));
}

#[tokio::test]
async fn comment_is_refused_when_off_or_its_record_body_or_caller_is_not_allowed() {
    let off = Server::signed_in().await;
    let list = ["comment", "list", "K-1", "--space", "team", "--json"];
    assert_json_error(&off.run(&list).await, 7, "server.feature_unsupported");

    let (server, space) = commented_space().await;
    let goal = ["comment", "list", "G-1", "--space", &space, "--json"];
    assert_json_error(&server.run(&goal).await, 2, "comment.not_offered");
    let long = "x".repeat(5001);
    let add = [
        "comment", "add", "K-1", "--space", &space, "--body", &long, "--json",
    ];
    assert_json_error(&server.run(&add).await, 1, "comment.too_long");
    let tokens = server.agent("Harbor").await;
    let agent = find_agent_id(&server, "Harbor").await;
    let choice = (Some(agent.as_str()), Some(space.as_str()));
    let shell = agent_shell(&server, Some(&tokens), choice, "comments").await;
    let list = ["comment", "list", "K-1", "--json"];
    let refused = run_shell(&server, &shell, &list).await;
    assert_json_error(&refused, 1, "caller.person_only");
}

/// A space whose entry K-1 takes comments.
async fn commented_space() -> (Server, String) {
    let server = Server::signed_in_with(json!({"release": {"comments": true}})).await;
    let space = create(&server, "Team").await;
    create_entry(&server, &space, "page.md", "Page", "Content").await;
    (server, space)
}

async fn comment(server: &Server, space: &str, command: &[&str]) -> String {
    let output = server
        .run(&[&["comment"], command, &["--space", space]].concat())
        .await;
    assert_success(&output);
    String::from_utf8_lossy(&output.stdout).into_owned()
}

async fn propose(server: &Server, space: &str) {
    let token = server.credentials()["access_token"].clone();
    let proposal =
        json!({"action": "create", "path": "new.md", "summary": "New", "content": "Body"});
    let _: Value = server
        .json(
            Method::POST,
            &format!("{}/knowledge/propose", space_path(space)),
            json!({"proposals": [proposal]}),
            token.as_str(),
        )
        .await;
}
