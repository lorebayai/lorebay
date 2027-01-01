use std::fs;
use std::io::Write;
use std::sync::atomic::Ordering;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::ChildStderr;
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{body_json, method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    CREDENTIALS_FILE, FakeServer, WAIT, api, assert_json_error, assert_success, body, terminal,
    terminal_answer,
};
use crate::network::{LOSE_PERSON_REMOVE, Proxy};

#[tokio::test]
async fn setup_link_selectors_accept_matching_ids_from_personal_sign_in() {
    let fake = FakeServer::start().await;
    let person = Uuid::now_v7().to_string();
    let personal_id = Uuid::now_v7().to_string();
    let mut team = fake.credentials();
    let mut personal = team.clone();
    personal["id"] = json!(Uuid::now_v7());
    personal["namespace"] = json!(fake.username);
    personal["namespace_id"] = json!(personal_id);
    team["surfaces"] = json!(["web_api", "cli_sign_in", "oauth", "server_settings"]);
    personal["surfaces"] = json!(["web_api", "cli_sign_in", "oauth", "server_settings"]);
    fs::write(
        fake.home.home().join(CREDENTIALS_FILE),
        json!({
            "current": {"server": team["bases"]["api"], "namespace": fake.namespace_id},
            "sign_ins": [team, personal],
        })
        .to_string(),
    )
    .unwrap();
    fake.mount_json(
        "POST",
        &format!("/api{}", api(&format!("/server/accounts/{person}/setup-links"))),
        409,
        json!({"code": "setup_link.not_offered", "status": 409, "exit_code": 1, "detail": "Not offered."}),
    )
    .await;

    let refused = fake
        .run(&[
            "server",
            "setup-link",
            &person,
            "--id",
            &person,
            "--namespace",
            &fake.username,
            "--json",
        ])
        .await;

    assert_json_error(&refused, 1, "setup_link.not_offered");
}

#[tokio::test]
async fn person_remove_accepts_username_when_display_name_differs() {
    let fake = FakeServer::start().await;
    let anna_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    Mock::given(method("GET"))
        .and(path(format!("{ns_path}/people")))
        .and(query_param("former", "false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [{"id": anna_id, "username": "anna", "name": "Anna Reed"}],
            "next_cursor": null,
        })))
        .mount(&fake.server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("{ns_path}/people")))
        .and(query_param("person_id", &anna_id))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [{"id": anna_id, "username": "anna", "name": "Anna Reed"}],
            "next_cursor": null,
        })))
        .mount(&fake.server)
        .await;
    fake.mount_namespace_reads().await;
    Mock::given(method("DELETE"))
        .and(path(format!("{ns_path}/people/{anna_id}")))
        .and(body_json(json!({"confirm": false})))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "code": "validation.failed",
            "preview": [{"kind": "access_loss"}],
            "confirmation": "tok1",
        })))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("{ns_path}/people/{anna_id}")))
        .and(body_json(json!({"confirm": true, "confirmation": "tok1"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
        .mount(&fake.server)
        .await;

    let confirmed = terminal_answer(&fake.home, &["person", "remove", "anna"], b"y\n").await;

    assert_success(&confirmed);
    let done = format!("Anna Reed removed from Team by {} · ", fake.username);
    assert!(String::from_utf8_lossy(&confirmed.stdout).starts_with(&done));
}

#[tokio::test]
async fn person_remove_requires_an_id_for_an_ambiguous_selector() {
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    Mock::given(method("GET"))
        .and(path(format!("{ns_path}/people")))
        .and(query_param("former", "false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [
                {"id": Uuid::now_v7(), "username": "lee", "name": "Lee Park"},
                {"id": Uuid::now_v7(), "username": "lee-two", "name": "lee"},
            ],
            "next_cursor": null,
        })))
        .mount(&fake.server)
        .await;

    let refused = fake
        .run(&["person", "remove", "lee", "--yes", "--json"])
        .await;

    assert_json_error(&refused, 2, "validation.failed");
}

async fn mount_lost_person_remove(proxy: &Proxy, anna_id: &str, bobby_id: &str) {
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    for (times, id, username) in [(Some(1), anna_id, "anna"), (None, bobby_id, "bobby")] {
        let mock = Mock::given(method("GET"))
            .and(path(format!("{ns_path}/people")))
            .and(query_param("former", "false"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [{"id": id, "username": username, "name": "anna"}],
                "next_cursor": null,
            })));
        match times {
            Some(n) => mock.up_to_n_times(n).mount(&proxy.server.server).await,
            None => mock.mount(&proxy.server.server).await,
        }
    }
    Mock::given(method("GET"))
        .and(path(format!("{ns_path}/people")))
        .and(query_param("person_id", anna_id))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [{"id": anna_id, "username": "anna", "name": "anna"}],
            "next_cursor": null,
        })))
        .mount(&proxy.server.server)
        .await;
    proxy.server.mount_namespace_reads().await;
    Mock::given(method("DELETE"))
        .and(path(format!("{ns_path}/people/{bobby_id}")))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&proxy.server.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("{ns_path}/people/{anna_id}")))
        .and(body_json(json!({"confirm": false})))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "code": "validation.failed",
            "preview": [{"kind": "access_loss"}],
            "confirmation": "tok1",
        })))
        .mount(&proxy.server.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("{ns_path}/people/{anna_id}")))
        .and(body_json(json!({"confirm": true, "confirmation": "tok1"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
        .mount(&proxy.server.server)
        .await;
}

#[tokio::test]
async fn person_remove_keeps_to_confirmed_person_when_name_passes_on_after_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let (anna_id, bobby_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    mount_lost_person_remove(&proxy, &anna_id, &bobby_id).await;

    let confirmed = ["person", "remove", "anna", "--confirmation", "tok1"];
    proxy.fault.store(LOSE_PERSON_REMOVE, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&confirmed).await.status.code(), Some(8));

    let again = proxy.server.run(&confirmed).await;

    assert_success(&again);
    assert!(
        String::from_utf8_lossy(&again.stdout).contains("That finishes the removal sent before.")
    );
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 2);
    assert!(!requests[0]["key"].as_str().unwrap().is_empty());
    assert_eq!(requests[0]["key"], requests[1]["key"]);
    assert!(requests[1]["path"].as_str().unwrap().contains(&anna_id));
}

#[tokio::test]
async fn setup_link_selectors_report_different_visible_people() {
    let fake = FakeServer::start().await;
    let anna_id = Uuid::now_v7().to_string();
    let bobby_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    Mock::given(method("GET"))
        .and(path(format!("{ns_path}/people")))
        .and(query_param("person_id", &bobby_id))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [{"id": bobby_id, "username": "bobby", "name": "bobby"}],
            "next_cursor": null,
        })))
        .mount(&fake.server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("{ns_path}/people")))
        .and(query_param("former", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [{"id": anna_id, "username": "anna", "name": "anna"}],
            "next_cursor": null,
        })))
        .mount(&fake.server)
        .await;
    fake.mount_namespace_reads().await;

    let refused = fake
        .run(&["server", "setup-link", "anna", "--id", &bobby_id, "--json"])
        .await;

    let error = assert_json_error(&refused, 2, "validation.failed");
    assert_eq!(error["errors"][0]["field"], "id");
    assert_eq!(error["errors"][0]["code"], "disagree");
}

#[tokio::test]
async fn person_remove_asks_again_when_incoming_owner_changes() -> Result<()> {
    let fake = FakeServer::start().await;
    fake.mount_namespace_reads().await;
    let anna_id = Uuid::now_v7().to_string();
    let bobby_id = Uuid::now_v7().to_string();
    let admin_id = fake.person_id.clone();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    Mock::given(method("GET"))
        .and(path(format!("{ns_path}/people")))
        .and(query_param("person_id", &anna_id))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [{"id": anna_id, "username": "anna", "name": "anna"}],
            "next_cursor": null,
        })))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("{ns_path}/people/{anna_id}")))
        .and(body_json(json!({"confirm": false})))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "code": "validation.failed",
            "preview": [{"kind": "space_owners", "space_name": "Launch", "owners": [{"id": admin_id, "name": fake.username}]}],
            "confirmation": "c1",
        })))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    let second_preview = json!([{"kind": "space_owners", "space_name": "Launch", "owners": [{"id": bobby_id, "name": "bobby"}]}]);
    Mock::given(method("DELETE"))
        .and(path(format!("{ns_path}/people/{anna_id}")))
        .and(body_json(json!({"confirm": true, "confirmation": "c1"})))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "code": "request.preview_changed",
            "status": 409,
            "exit_code": 1,
            "detail": "Changed",
            "preview": second_preview,
            "confirmation": "c2",
        })))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("{ns_path}/people/{anna_id}")))
        .and(body_json(json!({"confirm": true, "confirmation": "c2"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
        .mount(&fake.server)
        .await;

    let remove = ["person", "remove", "--id", &anna_id, "--json"];
    let (mut child, mut keyboard) = terminal(&fake.home, &remove);
    let mut shown = BufReader::new(child.stderr.take().context("CLI stderr is missing")?).lines();
    let first: Value = serde_json::from_str(&removal_prompt(&mut shown).await?[0])?;
    assert_eq!(preview_owner(&first), Some(admin_id.as_str()));

    keyboard.write_all(b"y\n")?;
    let current: Value = serde_json::from_str(&removal_prompt(&mut shown).await?[0])?;
    assert_eq!(preview_owner(&current), Some(bobby_id.as_str()));
    keyboard.write_all(b"y\n")?;

    let confirmed = timeout(WAIT, child.wait_with_output()).await??;
    assert_success(&confirmed);
    assert_eq!(body(&confirmed)["preview"], current["preview"]);
    Ok(())
}

async fn mount_swapped_person_remove(fake: &FakeServer, anna_id: &str, bobby_id: &str) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    Mock::given(method("GET")).and(path(format!("{ns_path}/people"))).and(query_param("former", "false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items": [{"id": anna_id, "username": "anna", "name": "Anna Reed"}], "next_cursor": null})))
        .up_to_n_times(1).mount(&fake.server).await;
    Mock::given(method("GET")).and(path(format!("{ns_path}/people"))).and(query_param("former", "false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items": [{"id": bobby_id, "username": "bobby", "name": "Anna Reed"}], "next_cursor": null})))
        .mount(&fake.server).await;
    for (id, uname, name) in [
        (anna_id, "anna", "Anna Reed"),
        (bobby_id, "bobby", "Anna Reed"),
    ] {
        Mock::given(method("GET")).and(path(format!("{ns_path}/people"))).and(query_param("person_id", id))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items": [{"id": id, "username": uname, "name": name}], "next_cursor": null})))
            .mount(&fake.server).await;
    }
    fake.mount_namespace_reads().await;
    for id in [anna_id, bobby_id] {
        Mock::given(method("DELETE"))
            .and(path(format!("{ns_path}/people/{id}")))
            .and(body_json(json!({"confirm": false})))
            .respond_with(ResponseTemplate::new(422).set_body_json(
                json!({"code": "validation.failed", "preview": [{"kind": "access_loss"}], "confirmation": "tok1"}),
            ))
            .mount(&fake.server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(format!("{ns_path}/people/{id}")))
            .and(body_json(json!({"confirm": true, "confirmation": "tok1"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
            .mount(&fake.server)
            .await;
    }
}

#[tokio::test]
async fn person_remove_sends_nothing_when_another_run_confirmed_another_person() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let (anna_id, bobby_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    mount_swapped_person_remove(&proxy.server, &anna_id, &bobby_id).await;

    let remove = ["person", "remove", "Anna Reed"];
    let (mut first, mut keyboard) = terminal(&proxy.server.home, &remove);
    let mut shown = BufReader::new(first.stderr.take().unwrap()).lines();
    removal_prompt(&mut shown).await.unwrap();
    proxy.fault.store(LOSE_PERSON_REMOVE, Ordering::SeqCst);
    assert_eq!(
        terminal_answer(&proxy.server.home, &remove, b"y\n")
            .await
            .status
            .code(),
        Some(8)
    );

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
