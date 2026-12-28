use std::io::Write;
use std::process::Output;
use std::sync::atomic::Ordering;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::ChildStderr;
use tokio::time::timeout;
use uuid::Uuid;

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, assert_json_error, assert_success, body, list_items, terminal,
    terminal_answer,
};
use crate::network::{LOSE_PERSON_REMOVE, Proxy};

#[tokio::test]
async fn person_add_brings_back_removed_person() {
    let server = removable_team().await;
    let anna = person_id(&server, "anna").await;
    let bobby = person_id(&server, "bobby").await;
    assert_success(&server.run(&["person", "remove", "anna", "--yes"]).await);
    assert_success(&server.run(&["person", "remove", "bobby", "--yes"]).await);

    let by_name = server.run(&["person", "add", "anna"]).await;
    let by_id = ["person", "add", "bobby", "--id", &bobby];
    let by_id = server.run(&by_id).await;

    assert_setup_link_lines(&by_name, "anna", "anna");
    assert_setup_link_lines(&by_id, "bobby", "bobby");
    assert_eq!(person_id(&server, "anna").await, anna);
    assert_eq!(person_id(&server, "bobby").await, bobby);
}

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
async fn setup_link_selectors_refuse_missing_name_or_id() {
    let server = removable_team().await;
    let anna = person_id(&server, "anna").await;
    let missing = Uuid::now_v7().to_string();
    for (name, id) in [
        ("Unknown Person", anna.as_str()),
        ("anna", missing.as_str()),
    ] {
        let refused = server
            .run(&["server", "setup-link", name, "--id", id, "--json"])
            .await;
        assert_json_error(&refused, 4, "not_found.generic");
    }
}

#[tokio::test]
async fn setup_link_selectors_report_different_visible_people() {
    let server = removable_team().await;
    let bobby = person_id(&server, "bobby").await;

    let refused = server
        .run(&["server", "setup-link", "anna", "--id", &bobby, "--json"])
        .await;

    let error = assert_json_error(&refused, 2, "validation.failed");
    assert_eq!(error["errors"][0]["field"], "id");
    assert_eq!(error["errors"][0]["code"], "disagree");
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
async fn person_remove_asks_again_when_incoming_owner_changes() -> Result<()> {
    let mut server = Server::signed_in().await;
    server.add_users(&["anna", "bobby"]).await;
    server.seed_cli_sign_in("anna").await;
    server.enable_username_changes().await;
    let anna = person_id(&server, "anna").await;
    let bobby = person_id(&server, "bobby").await;
    let admin = person_id(&server, &server.username).await;
    assert_success(&server.run_as("anna", &["space", "create", "Launch"]).await);
    let add = [
        "member",
        "add",
        "bobby",
        "--space",
        "launch",
        "--role",
        "contributor",
    ];
    assert_success(&server.run_as("anna", &add).await);

    let remove = ["person", "remove", "--id", &anna, "--json"];
    let (mut child, mut keyboard) = terminal(&server, &remove);
    let mut shown = BufReader::new(child.stderr.take().context("CLI stderr is missing")?).lines();
    let first: Value = serde_json::from_str(&removal_prompt(&mut shown).await?[0])?;
    assert_eq!(preview_owner(&first), Some(admin.as_str()));

    let promote = [
        "member", "change", "bobby", "--space", "launch", "--role", "admin",
    ];
    assert_success(&server.run_as("anna", &promote).await);
    keyboard.write_all(b"y\n")?;
    let current: Value = serde_json::from_str(&removal_prompt(&mut shown).await?[0])?;
    assert_eq!(preview_owner(&current), Some(bobby.as_str()));
    keyboard.write_all(b"y\n")?;

    let confirmed = timeout(WAIT, child.wait_with_output()).await??;
    assert_success(&confirmed);
    assert_eq!(body(&confirmed)["preview"], current["preview"]);
    Ok(())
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
    removal_prompt(&mut shown).await.unwrap();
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

async fn removal_prompt(shown: &mut Lines<BufReader<ChildStderr>>) -> Result<Vec<String>> {
    timeout(WAIT, async {
        let mut lines = Vec::new();
        loop {
            let line = shown
                .next_line()
                .await?
                .context("CLI exited before the removal prompt")?;
            if line.ends_with("[y/N]") {
                return Ok(lines);
            }
            lines.push(line);
        }
    })
    .await
    .context("Timed out waiting for the removal prompt")?
}

fn preview_owner(response: &Value) -> Option<&str> {
    let space = response["preview"]
        .as_array()?
        .iter()
        .find(|item| item["kind"] == "space_owners")?;
    let owners = space["owners"].as_array()?;
    assert_eq!(owners.len(), 1);
    owners[0]["id"].as_str()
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
