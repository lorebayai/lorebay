use reqwest::Method;
use serde_json::{Value, json};

use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use crate::helpers::{
    Server, add_namespace, assert_json_error, assert_success, body, create, create_entry,
    next_command, space_path, terminal_answer,
};
use crate::network::{LOSE_COMMENT_ADD, Proxy};
use std::sync::atomic::Ordering;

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
async fn comment_list_takes_record_by_id_or_address() {
    let (server, space) = commented_space().await;
    comment(&server, &space, &["add", "K-1", "--body", "First"]).await;
    let shown = ["knowledge", "show", "K-1", "--space", &space, "--json"];
    let entry = body(&server.run(&shown).await)["id"].clone();
    let id = entry.as_str().unwrap_or_default();

    for record in [
        format!("team/{space}#K-1"),
        format!("{}/team/{space}/knowledge/{id}", server.url),
    ] {
        let output = server.run(&["comment", "list", &record]).await;
        assert_success(&output);
        assert!(String::from_utf8_lossy(&output.stdout).ends_with(" · First\n"));
    }
}

#[tokio::test]
async fn comment_list_takes_named_space_when_device_has_two_namespaces() {
    let (server, space) = commented_space().await;
    add_namespace(&server);

    let list = [
        "comment",
        "list",
        "K-1",
        "--space",
        &format!("team/{space}"),
    ];
    let listed = server.run(&list).await;

    assert_success(&listed);
}

#[tokio::test]
async fn comment_add_names_proposal_when_record_is_request() {
    let (server, space) = commented_space().await;
    propose(&server, &space).await;

    let added = comment(&server, &space, &["add", "R-1", "--body", "Why?"]).await;

    assert!(added.starts_with("Added comment 1 on the change to K-"));
}

#[tokio::test]
async fn comment_list_next_page_names_kept_space_by_id() {
    let (server, space) = commented_space().await;
    for number in 0..26 {
        let body = format!("Note {number}");
        comment(&server, &space, &["add", "K-1", "--body", &body]).await;
    }
    assert_success(&server.run(&["space", "use", &space]).await);

    let listed = server.run(&["comment", "list", "K-1", "--json"]).await;
    let text = server.run(&["comment", "list", "K-1"]).await;

    assert!(String::from_utf8_lossy(&text.stdout).contains("25 of 26 shown."));
    let id = server.credentials()["kept_space"]["id"].clone();
    let by_id = format!("--space 'team/{}'", id.as_str().unwrap_or_default());
    assert!(next_command(&listed).unwrap_or_default().contains(&by_id));
}

#[tokio::test]
async fn comment_remove_changes_nothing_without_terminal_or_yes() {
    let (server, space) = commented_space().await;
    comment(&server, &space, &["add", "K-1", "--body", "Secret"]).await;
    let remove = ["comment", "remove", "K-1", "1", "--space", &space, "--json"];

    let refused = server.run(&remove).await;

    assert_json_error(&refused, 2, "cli.cancelled");
    let listed = comment(&server, &space, &["list", "K-1"]).await;
    assert!(listed.contains("Secret"));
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

#[tokio::test]
async fn comment_remove_addresses_space_by_id_when_space_named_by_slug() {
    let proxy = Proxy::configured(json!({"release": {"comments": true}})).await;
    proxy.login().await;
    let space = create(&proxy.server, "Team").await;
    create_entry(&proxy.server, &space, "page.md", "Page", "Content").await;
    comment(&proxy.server, &space, &["add", "K-1", "--body", "First"]).await;
    let shown = ["space", "show", &space, "--json"];
    let id = body(&proxy.server.run(&shown).await)["id"].clone();
    proxy.requests.lock().await.clear();

    comment(&proxy.server, &space, &["remove", "K-1", "1", "--yes"]).await;

    let requests = proxy.requests.lock().await;
    let by_id = format!("/spaces/{}/", id.as_str().unwrap_or_default());
    assert_eq!(requests.len(), 2);
    for request in requests.iter() {
        let path = request["path"].as_str().unwrap_or_default();
        assert!(path.contains(&by_id), "{path}");
    }
}

#[tokio::test]
async fn comment_add_resends_to_entry_when_moved_after_lost_reply() {
    let proxy = Proxy::configured(json!({"release": {"comments": true}})).await;
    proxy.login().await;
    let space = create(&proxy.server, "Team").await;
    create_entry(&proxy.server, &space, "page.md", "Page", "Content").await;
    let add = [
        "comment", "add", "page.md", "--body", "Once", "--space", &space,
    ];
    proxy.fault.store(LOSE_COMMENT_ADD, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&add).await.status.code(), Some(8));
    let to = ["move", "K-1", "--space", &space, "--to", "moved.md"];
    assert_success(&proxy.server.run(&[&["knowledge"], &to[..]].concat()).await);

    let again = proxy.server.run(&add).await;

    assert_success(&again);
    let added = String::from_utf8_lossy(&again.stdout).into_owned();
    assert_eq!(added, "Added comment 1 on K-1.\n");

    let fresh = proxy.server.run(&[&add[..], &["--json"]].concat()).await;
    assert_json_error(&fresh, 4, "not_found.generic");
}

#[tokio::test]
async fn comment_list_fails_when_server_has_comments_off() {
    let server = Server::signed_in().await;
    let list = ["comment", "list", "K-1", "--space", "team", "--json"];

    let refused = server.run(&list).await;

    assert_json_error(&refused, 7, "server.feature_unsupported");
}

#[tokio::test]
async fn comment_list_fails_when_record_takes_no_comments() {
    let (server, space) = commented_space().await;
    let list = ["comment", "list", "G-1", "--space", &space, "--json"];

    let refused = server.run(&list).await;

    assert_json_error(&refused, 2, "comment.not_offered");
}

#[tokio::test]
async fn comment_list_fails_when_caller_is_agent() {
    let (server, space) = commented_space().await;
    let tokens = server.agent("Harbor").await;
    let agent = find_agent_id(&server, "Harbor").await;
    let choice = (Some(agent.as_str()), Some(space.as_str()));
    let shell = agent_shell(&server, Some(&tokens), choice, "comments").await;

    let refused = run_shell(&server, &shell, &["comment", "list", "K-1", "--json"]).await;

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
