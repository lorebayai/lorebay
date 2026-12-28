use serde_json::json;

use crate::helpers::{Server, assert_success, body, create, create_entry, terminal_answer};

#[tokio::test]
async fn comment_write_confirms_number_and_record() {
    let (server, space) = commented_space().await;

    let added = comment(&server, &space, &["add", "K-1", "--body", "First"]).await;
    let edit = ["edit", "K-1", "1", "--body", "Edited"];
    let edited = comment(&server, &space, &edit).await;
    let deleted = comment(&server, &space, &["delete", "K-1", "1"]).await;

    assert_eq!(added, "Added comment 1 on K-1.\n");
    assert_eq!(edited, "Edited comment 1 on K-1.\n");
    assert_eq!(deleted, "Deleted comment 1 on K-1.\n");
}

#[tokio::test]
async fn comment_list_prints_replies_under_comment_with_version() {
    let (server, space) = commented_space().await;
    comment(&server, &space, &["add", "K-1", "--body", "First"]).await;
    let reply = ["add", "K-1", "--body", "Reply", "--reply-to", "1"];
    comment(&server, &space, &reply).await;
    change_entry(&server, &space).await;
    let shown = ["knowledge", "show", "K-1", "--space", &space, "--json"];
    let entry = body(&server.run(&shown).await)["id"].clone();
    let id = entry.as_str().unwrap_or_default();
    let first_version = format!("{}/team/{space}/knowledge/{id}?r=1", server.url);
    let late = ["comment", "add", &first_version, "--body", "Late"];
    assert_success(&server.run(&late).await);

    let listed = comment(&server, &space, &["list", "K-1"]).await;

    let lines: Vec<_> = listed.lines().collect();
    assert!(lines[0].starts_with(&format!("1 · {} · ", server.username)));
    assert!(lines[0].ends_with(" · on v1 · First"), "{listed}");
    assert!(lines[1].starts_with("  2 · ") && lines[1].ends_with(" · on v1 · Reply"));
    assert!(lines[2].ends_with(" · on v1 · Late"), "{listed}");
}

#[tokio::test]
async fn comment_remove_removes_text_when_confirmed() {
    let (server, space) = commented_space().await;
    comment(&server, &space, &["add", "K-1", "--body", "Secret"]).await;
    let remove = ["comment", "remove", "K-1", "1", "--space", &space];

    let removed = terminal_answer(&server, &remove, b"y\n").await;

    assert_success(&removed);
    assert!(String::from_utf8_lossy(&removed.stderr).contains("can't be brought back"));
    let listed = comment(&server, &space, &["list", "K-1"]).await;
    assert!(listed.contains(&format!("removed by {}", server.username)));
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

async fn change_entry(server: &Server, space: &str) {
    let change = [
        "knowledge",
        "edit",
        "K-1",
        "--space",
        space,
        "--version",
        "1",
        "--content",
        "Changed",
    ];
    assert_success(&server.run(&change).await);
}
