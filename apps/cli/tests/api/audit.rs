use std::process::Output;

use serde_json::{Value, json};
use tokio::time::timeout;
use wiremock::matchers::{header, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    FakeServer, WAIT, api, assert_success, assert_usage, list_items, next_command, run_list_hint,
};

const CSV_HEADER: &str = "event_id,occurred_at,kind,actor_kind,actor_person_id,actor_person_name,actor_person_former,actor_agent_id,actor_agent_name,actor_token_id,actor_token_name,target_kind,target_id,target_key,target_name,target_former,target_short_link,space_id,space_slug,space_name,actor_operator_name,actor_operator_reason\r\n";

#[tokio::test]
async fn audit_list_reads_filters_exports_and_refuses() {
    let fake = FakeServer::start().await;
    mount_audit_pages(&fake).await;
    let first = fake.run(&["audit", "list", "--json"]).await;
    assert_success(&first);
    assert_audit_pages(&fake, &first).await;
    assert_audit_filters(&fake).await;
    assert_audit_csv(&fake).await;
    assert_audit_refusals(&fake).await;
}

async fn mount_audit_pages(fake: &FakeServer) {
    let route = format!(
        "/api{}",
        api(&format!("/namespaces/{}/audit-events", fake.namespace_id))
    );
    let items: Vec<Value> = (0..26)
        .map(|index| {
            json!({
                "event_id": format!("ev_{index:02}"),
                "occurred_at": format!("2026-12-01T12:{:02}:00Z", 59 - index),
                "actor": if index == 25 {
                    json!({"kind": "agent", "agent": {"name": "Audit agent"}, "sponsor": {"name": fake.username}})
                } else if index == 24 {
                    json!({"kind": "token", "person": {"name": fake.username}, "token": {"name": "release-bot"}})
                } else {
                    json!({"kind": "person", "person": {"name": fake.username}})
                },
                "kind": if index == 25 { "task.started" } else { "space.changed" },
                "target": if index == 25 {
                    json!({"key": "T-1", "name": "Audited\u{1b}task"})
                } else {
                    json!({"name": format!("Audit visible {}", 25 - index)})
                },
                "space": {"slug": "audit-visible", "name": "Audit visible"},
            })
        })
        .collect();
    Mock::given(method("GET"))
        .and(path(route.clone()))
        .and(query_param_is_missing("cursor"))
        .and(query_param_is_missing("kind"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": &items[..25],
            "next_cursor": "cursor-2",
            "hidden": {"events": 3, "private_spaces": 2},
        })))
        .mount(&fake.server)
        .await;
    Mock::given(method("GET"))
        .and(path(route))
        .and(query_param("cursor", "cursor-2"))
        .and(query_param_is_missing("kind"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": &items[25..],
            "next_cursor": null,
        })))
        .mount(&fake.server)
        .await;
}

async fn assert_audit_pages(fake: &FakeServer, first: &Output) {
    assert!(first.stderr.is_empty());
    let lines = list_items(first);
    assert_eq!(lines.len(), 26);
    assert_eq!(
        lines.last().unwrap(),
        &json!({"hidden":{"events":3,"private_spaces":2}})
    );
    let next = next_command(first).unwrap();
    let last = run_list_hint(&fake.home, &next).await;
    assert_success(&last);
    assert!(last.stderr.is_empty());
    assert!(next_command(&last).is_none());
    assert!(
        list_items(&last)
            .iter()
            .all(|item| item.get("hidden").is_none())
    );
    let human = fake.run(&["audit", "list"]).await;
    assert_success(&human);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.starts_with("Time\tActor\tKind\tTarget\tSpace\n"));
    let time_cell = text.lines().nth(1).unwrap().split('\t').next().unwrap();
    assert!(
        !time_cell.ends_with('Z') && (time_cell.ends_with(" AM") || time_cell.ends_with(" PM"))
    );
    assert!(text.ends_with("3 events in 2 private spaces\n"));
    assert!(text.contains(&format!("{} by token release-bot", fake.username)));
    let last = run_list_hint(&fake.home, &String::from_utf8_lossy(&human.stderr)).await;
    assert_success(&last);
    let text = String::from_utf8_lossy(&last.stdout);
    assert!(!text.contains("private spaces"));
    assert!(text.contains(&format!("Audit agent ({})", fake.username)));
    assert!(text.contains("Audited\\u{1b}task") && text.contains("T-1"));
}

async fn assert_audit_filters(fake: &FakeServer) {
    let route = format!(
        "/api{}",
        api(&format!("/namespaces/{}/audit-events", fake.namespace_id))
    );
    Mock::given(method("GET"))
        .and(path(route))
        .and(query_param("person", &fake.username))
        .and(query_param("actor", "people"))
        .and(query_param("from", "2026-12-01T00:00:00.000Z"))
        .and(query_param("to", "2026-12-01T23:59:59.999Z"))
        .and(query_param("kind", "space.changed"))
        .and(query_param("kind", "space.created"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [{"event_id": "ev_1", "occurred_at": "2026-12-01T12:00:00Z", "actor": {"kind": "person", "name": fake.username}, "kind": "space.changed"}],
            "next_cursor": "p2",
            "hidden": {"events": 0, "private_spaces": 0},
        })))
        .mount(&fake.server)
        .await;
    let filters = [
        "audit",
        "list",
        "--person",
        &fake.username,
        "--actor",
        "people",
        "--kind",
        "space.changed",
        "--kind",
        "space.created",
        "--from",
        "2026-12-01",
        "--to",
        "2026-12-01",
        "--json",
    ];
    let output = fake.run(&filters).await;
    assert_success(&output);
    let hint = next_command(&output).unwrap();
    for flag in [
        "--person",
        "--actor 'people'",
        "--kind 'space.changed'",
        "--kind 'space.created'",
        "--from",
        "T00:00:00.000Z",
        "--to",
        "T23:59:59.999Z",
    ] {
        assert!(hint.contains(flag), "{hint}");
    }
}

async fn assert_audit_csv(fake: &FakeServer) {
    fake.reset_default().await;
    let route = format!(
        "/api{}",
        api(&format!("/namespaces/{}/audit-events", fake.namespace_id))
    );
    let row = "ev_1,2026-12-01T12:00:00Z,task.started,agent,,,,ag_1,Audit agent,,,,,T-1,Audited\\u{1b}task,,,,,,\r\n";
    Mock::given(method("GET"))
        .and(path(route.clone()))
        .and(header("accept", "text/csv"))
        .and(query_param("kind", "task.started"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Lorebay-Hidden-Events", "0")
                .insert_header("Lorebay-Hidden-Private-Spaces", "0")
                .set_body_string(format!("{CSV_HEADER}{row}")),
        )
        .mount(&fake.server)
        .await;
    let zero = fake
        .run(&["audit", "list", "--kind", "task.started", "--csv"])
        .await;
    assert_success(&zero);
    assert!(zero.stdout.starts_with(CSV_HEADER.as_bytes()));
    assert!(zero.stderr.is_empty());

    Mock::given(method("GET"))
        .and(path(route))
        .and(header("accept", "text/csv"))
        .and(query_param_is_missing("kind"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Lorebay-Hidden-Events", "3")
                .insert_header("Lorebay-Hidden-Private-Spaces", "2")
                .set_body_string(format!("{CSV_HEADER}{row}")),
        )
        .mount(&fake.server)
        .await;
    let all = fake.run(&["audit", "list", "--csv"]).await;
    assert_success(&all);
    assert!(!all.stdout.contains(&0x1b));
    assert!(String::from_utf8_lossy(&all.stdout).contains("Audited\\u{1b}task"));
    assert_eq!(all.stderr, b"3 events in 2 private spaces\n");
}

async fn assert_audit_refusals(fake: &FakeServer) {
    let route = format!(
        "/api{}",
        api(&format!("/namespaces/{}/audit-events", fake.namespace_id))
    );
    fake.server.reset().await;
    fake.mount_discovery(fake.default_discovery()).await;
    fake.mount_json(
        "GET",
        &route,
        403,
        json!({
            "code": "access.role_not_allowed",
            "status": 403,
            "exit_code": 1,
            "detail": "Only organization admins can read the audit log.",
        }),
    )
    .await;
    let human = fake.run(&["audit", "list", "--csv"]).await;
    assert_eq!(human.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&human.stderr),
        "Only organization admins can read the audit log.\n"
    );
    let json_out = fake.run(&["audit", "list", "--json"]).await;
    assert_eq!(json_out.status.code(), Some(1));
    let problem: Value = serde_json::from_slice(&json_out.stderr).unwrap();
    assert_eq!(problem["code"], "access.role_not_allowed");

    assert_usage(&fake.run(&["audit", "list", "--csv", "--json"]).await);
    assert_usage(&fake.run(&["--json", "audit", "list", "--csv"]).await);
    let after_err = fake
        .run(&["audit", "list", "--csv", "--after", "tok"])
        .await;
    assert_eq!(after_err.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&after_err.stderr).starts_with("error:"));

    fake.server.reset().await;
    fake.mount_discovery(fake.default_discovery()).await;
    Mock::given(method("GET"))
        .and(path(route))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Lorebay-Hidden-Events", "0")
                .insert_header("Lorebay-Hidden-Private-Spaces", "0")
                .set_body_string(CSV_HEADER),
        )
        .mount(&fake.server)
        .await;
    let mut command = fake.cli(&["audit", "list", "--csv"]);
    command.env("TMPDIR", fake.home.directory.path().join("missing-tmp"));
    let spool_failed = timeout(WAIT, command.output()).await.unwrap().unwrap();
    assert_eq!(spool_failed.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&spool_failed.stderr)
            .starts_with("Could not spool the CSV response:")
    );
}
