use std::process::Output;
use std::sync::atomic::Ordering;

use serde_json::Value;

use crate::helpers::{
    SECOND_USERNAME, Server, assert_json_error, assert_success, list_items, terminal_answer,
};
use crate::network::{LOSE_PERSON_REMOVE, Proxy};

#[tokio::test]
async fn person_add_prints_setup_link_for_new_person() {
    let server = removable_team().await;

    let added = server
        .run(&["person", "add", " Lee Park ", "--username", "lee"])
        .await;
    let unknown = server
        .run(&["person", "add", "Unknown Person", "--json"])
        .await;

    assert_setup_link_lines(&added, "Lee Park", "lee");
    assert_json_error(&unknown, 2, "person.username_required");
}

#[tokio::test]
async fn setup_link_selectors_accept_matching_ids_from_personal_sign_in() {
    let server = Server::signed_in().await;
    let person = person_id(&server, SECOND_USERNAME).await;
    let personal = server.username.clone();
    server.login_in(&personal).await;

    let refused = server
        .run(&[
            "server",
            "setup-link",
            &person,
            "--id",
            &person,
            "--namespace",
            &personal,
            "--json",
        ])
        .await;

    assert_json_error(&refused, 1, "setup_link.not_offered");
}

#[tokio::test]
async fn person_remove_prints_list_and_removes_nobody_when_not_confirmed() {
    let server = removable_team().await;

    let refused = terminal_answer(&server, &["person", "remove", "anna"], b"n\n").await;

    assert_eq!(refused.status.code(), Some(2));
    let shown = String::from_utf8_lossy(&refused.stderr);
    assert!(shown.starts_with("Removing anna from Team:\n  anna loses access"));
    assert!(!person_id(&server, "anna").await.is_empty());
}

#[tokio::test]
async fn person_remove_removes_person_when_confirmed() {
    let server = removable_team().await;
    let anna = person_id(&server, "anna").await;

    let by_id = ["person", "remove", "--id", &anna];
    let confirmed = terminal_answer(&server, &by_id, b"y\n").await;

    assert_success(&confirmed);
    let done = format!("anna removed from Team by {} · ", server.username);
    assert!(String::from_utf8_lossy(&confirmed.stdout).starts_with(&done));
}

#[tokio::test]
async fn person_remove_keeps_to_confirmed_person_when_name_passes_on_after_lost_reply() {
    let mut proxy = Proxy::start().await;
    proxy.login().await;
    proxy.server.add_users(&["anna", "bobby"]).await;
    proxy.server.enable_username_changes().await;
    let bobby = person_id(&proxy.server, "bobby").await;
    let remove = ["person", "remove", "anna", "--yes"];
    proxy.fault.store(LOSE_PERSON_REMOVE, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&remove).await.status.code(), Some(8));
    let rename = ["person", "change", &bobby, "--name", "anna"];
    assert_success(&proxy.server.run(&rename).await);

    let again = proxy.server.run(&remove).await;

    assert_success(&again);
    assert!(
        String::from_utf8_lossy(&again.stdout).contains("That finishes the removal sent before.")
    );
    assert_eq!(person_id(&proxy.server, "bobby").await, bobby);
}

fn assert_setup_link_lines(added: &Output, name: &str, username: &str) {
    assert_success(added);
    let shown = String::from_utf8_lossy(&added.stdout);
    let lines: Vec<_> = shown.lines().collect();
    assert_eq!(lines.len(), 4, "{shown}");
    assert_eq!(lines[0], format!("{name} is in Team."));
    let expiry = format!("Setup link for {username}, good once until ");
    assert!(lines[1].starts_with(&expiry), "{shown}");
    assert!(lines[2].contains("/sign-in/setup?code="), "{shown}");
    assert_eq!(lines[3], format!("Pass it to {name} yourself."));
}

async fn removable_team() -> Server {
    let mut server = Server::signed_in().await;
    server.add_users(&["anna", "bobby"]).await;
    server.enable_username_changes().await;
    server
}

async fn person_id(server: &Server, username: &str) -> String {
    let listed = server.run(&["person", "list", "--json"]).await;
    assert_success(&listed);
    let person: Value = list_items(&listed)
        .into_iter()
        .find(|person| person["username"] == username)
        .unwrap_or_default();
    person["id"].as_str().unwrap_or_default().to_owned()
}
