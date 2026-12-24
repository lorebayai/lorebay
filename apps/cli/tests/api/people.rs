use std::io::Write;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::time::timeout;

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, assert_json_error, assert_success, body, list_items, terminal,
    terminal_answer,
};
use crate::network::{LOSE_PERSON_REMOVE, Proxy};

#[tokio::test]
async fn person_add_brings_back_removed_person() {
    let server = removable_team().await;
    let anna = person_id(&server, "anna").await;
    assert_success(&server.run(&["person", "remove", "anna", "--yes"]).await);

    let added = server.run(&["person", "add", "anna"]).await;
    assert_success(&added);
    let shown = String::from_utf8_lossy(&added.stdout);
    assert_eq!(shown.trim(), "anna is in Team.");
    assert!(!shown.contains("setup"));

    let listed = server.run(&["person", "list", "--json"]).await;
    assert_success(&listed);
    let restored = list_items(&listed)
        .into_iter()
        .find(|person| person["username"] == "anna")
        .unwrap_or_default();
    assert_eq!(restored["id"], anna);
    assert_eq!(restored["role"], "member");

    let new_person = server
        .run(&["person", "add", "Lee Park", "--username", "lee"])
        .await;
    assert_success(&new_person);
    assert_eq!(
        String::from_utf8_lossy(&new_person.stdout).trim(),
        "Lee Park is in Team."
    );

    let unknown = server
        .run(&["person", "add", "Unknown Person", "--json"])
        .await;
    assert_json_error(&unknown, 2, "person.username_required");
}

#[tokio::test]
async fn person_remove_fails_when_name_is_shared() {
    let server = removable_team().await;
    let anna = person_id(&server, "anna").await;
    let bobby = person_id(&server, "bobby").await;
    for id in [&anna, &bobby] {
        let change = ["person", "change", id, "--name", "Sam Lee"];
        assert_success(&server.run(&change).await);
    }

    let remove = ["person", "remove", "sam lee", "--yes", "--json"];
    let refused = server.run(&remove).await;

    let error = assert_json_error(&refused, 2, "validation.failed");
    let detail = error["detail"].as_str().unwrap_or_default();
    assert!(
        detail.contains(&anna) && detail.contains(&bobby),
        "{detail}"
    );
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
async fn person_remove_returns_id_and_list_when_told_yes() {
    let server = removable_team().await;
    let anna = person_id(&server, "anna").await;

    let remove = ["person", "remove", "anna", "--yes", "--json"];
    let removed = server.run(&remove).await;

    assert_success(&removed);
    assert_eq!(body(&removed)["id"], json!(anna));
    assert!(body(&removed)["preview"].is_array());
}

#[tokio::test]
async fn person_remove_fails_when_server_refuses() {
    let server = Server::signed_in().await;
    let remove = ["person", "remove", SECOND_USERNAME, "--yes", "--json"];

    let refused = server.run(&remove).await;

    assert_json_error(&refused, 1, "person.users_file");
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

#[tokio::test]
async fn person_remove_sends_nothing_when_another_run_confirmed_another_person() {
    let mut proxy = Proxy::start().await;
    proxy.login().await;
    proxy.server.add_users(&["anna", "bobby"]).await;
    proxy.server.enable_username_changes().await;
    let anna = person_id(&proxy.server, "anna").await;
    let bobby = person_id(&proxy.server, "bobby").await;
    let remove = ["person", "remove", "anna"];
    let (mut first, mut keyboard) = terminal(&proxy.server, &remove);
    let mut shown = BufReader::new(first.stderr.take().unwrap()).lines();
    let asked = async { while !shown.next_line().await.unwrap().unwrap().ends_with("[y/N]") {} };
    timeout(WAIT, asked).await.unwrap();
    for (id, name) in [(&anna, "zed"), (&bobby, "anna")] {
        let rename = ["person", "change", id, "--name", name];
        assert_success(&proxy.server.run(&rename).await);
    }
    proxy.fault.store(LOSE_PERSON_REMOVE, Ordering::SeqCst);
    let second = terminal_answer(&proxy.server, &remove, b"y\n").await;
    assert_eq!(second.status.code(), Some(8));

    keyboard.write_all(b"y\n").unwrap();
    let refused = timeout(WAIT, shown.next_line()).await.unwrap().unwrap();

    assert!(refused.unwrap_or_default().contains("nothing was sent"));
    assert!(
        !timeout(WAIT, first.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert_eq!(person_id(&proxy.server, "anna").await, anna);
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
