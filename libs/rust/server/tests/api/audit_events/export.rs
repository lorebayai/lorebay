use std::str::from_utf8;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::sleep;

use super::support::{
    AuditedWorld, create_space, decode_http_body, demote_person, json_get, parse_csv_rows,
    problem_get, raw_get, wait_for_export_count, wait_for_items,
};
use crate::auth_boundary::mounted_body;
use crate::listeners::request_headers;

const CSV_HEADER: &[&str] = &[
    "event_id",
    "occurred_at",
    "kind",
    "actor_kind",
    "actor_person_id",
    "actor_person_name",
    "actor_agent_id",
    "actor_agent_name",
    "actor_token_id",
    "actor_token_name",
    "target_kind",
    "target_id",
    "target_key",
    "target_name",
    "target_short_link",
    "space_id",
    "space_slug",
    "space_name",
];

pub async fn assert_csv_negotiation_and_guards(world: &AuditedWorld) {
    let q_zero = raw_get(
        world.internal,
        "/v1/namespaces/team/audit-events?limit=1",
        &world.alice,
        "Accept: application/json, text/csv;q=0\r\n",
    )
    .await;
    assert!(q_zero.starts_with("HTTP/1.1 200 OK"), "{q_zero}");
    assert!(
        q_zero
            .to_ascii_lowercase()
            .contains("content-type: application/json\r\n"),
        "{q_zero}"
    );
    let _ = mounted_body(&q_zero, 200);

    let csv_auth = format!(
        "Authorization: Bearer {}\r\nAccept: text/csv\r\n",
        world.alice
    );
    let url = "/v1/namespaces/team/audit-events";
    let head_res = request_headers(world.internal, "HEAD", url, "", &csv_auth).await;
    assert!(head_res.starts_with("HTTP/1.1 405 "), "{head_res}");
    let post_res = request_headers(world.internal, "POST", url, "", &csv_auth).await;
    let post_err = mounted_body(&post_res, 405);
    assert_eq!(post_err["code"], "validation.method_not_allowed");
    assert_eq!(post_err["exit_code"], 2);

    let invalid_json = problem_get(
        world.internal,
        "/v1/namespaces/team/audit-events?limit=0&cursor=not-a-cursor",
        &world.alice,
        422,
    )
    .await;
    assert_eq!(invalid_json["code"], "validation.failed");
    assert_eq!(invalid_json["exit_code"], 2);

    sleep(Duration::from_secs(3)).await;
    let exports = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?kind=audit_log.exported",
        &world.alice,
    )
    .await;
    assert!(
        exports["items"].as_array().unwrap().is_empty(),
        "q=0 and HEAD must not record export events: {exports}"
    );
}

pub async fn assert_csv_stream_and_cells(
    world: &AuditedWorld,
    live_task: &Value,
    visible_slug: &str,
) {
    let filter_qs = "kind=task.checkpoint_added&kind=task.started&kind=knowledge.written";
    let csv_res = raw_get(
        world.internal,
        &format!("/v1/namespaces/team/audit-events?{filter_qs}&limit=0&cursor=not-a-cursor"),
        &world.alice,
        "Accept: text/csv, application/json;q=0.5\r\n",
    )
    .await;
    let (head, body) = decode_http_body(&csv_res);
    assert_csv_headers(&head);

    let rows = parse_csv_rows(&body);
    assert_eq!(
        rows[0].iter().map(String::as_str).collect::<Vec<_>>(),
        CSV_HEADER
    );
    let data_rows = &rows[1..];
    assert!(
        data_rows.len() >= 105,
        "expected >100 rows, got {}",
        data_rows.len()
    );
    assert!(!body.contains("CSV Hidden"));
    assert!(!body.contains("Secret"));
    assert!(!body.contains('@'));

    let json_items = fetch_all_json_items(world, filter_qs).await;
    assert_eq!(data_rows.len(), json_items.len());
    for (csv_row, json_item) in data_rows.iter().zip(json_items.iter()) {
        assert_eq!(
            csv_row,
            &expected_csv_row(json_item),
            "mismatch on {json_item}"
        );
    }
    assert!(data_rows.iter().all(|row| row[2] != "space.created"));
    assert!(
        data_rows
            .iter()
            .any(|row| row[17] == "Quoted, \"Space\"\nName")
    );
    assert!(data_rows.iter().any(|row| {
        row[11] == live_task["task_id"].as_str().unwrap()
            && row[12] == live_task["key"].as_str().unwrap()
            && row[16] == visible_slug
    }));

    let exported = wait_for_export_count(world.internal, &world.alice, 1).await;
    let export_items = exported["items"].as_array().unwrap();
    assert_eq!(export_items.len(), 1);
    let event = &export_items[0];
    assert_eq!(event["kind"], "audit_log.exported");
    assert_eq!(event["actor"]["kind"], "person");
    assert_eq!(event["actor"]["person"]["id"], world.alice_id);
    assert_eq!(event["actor"]["person"]["name"], "alice");
    assert!(event.as_object().unwrap().get("target") == Some(&Value::Null));
    assert!(event.as_object().unwrap().get("space") == Some(&Value::Null));
}

pub async fn assert_interrupted_export_records(world: &AuditedWorld) {
    let mut stream = TcpStream::connect(world.internal).await.unwrap();
    let req = format!(
        "GET /v1/namespaces/team/audit-events?kind=task.checkpoint_added HTTP/1.1\r\n\
         Host: 127.0.0.1\r\n\
         Authorization: Bearer {}\r\n\
         Accept: text/csv\r\n\
         Connection: close\r\n\r\n",
        world.alice
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = [0_u8; 256];
    let n = stream.read(&mut buf).await.unwrap();
    let preview = from_utf8(&buf[..n]).unwrap();
    assert!(preview.starts_with("HTTP/1.1 200 OK"), "{preview}");
    drop(stream);

    let exported = wait_for_export_count(world.internal, &world.alice, 2).await;
    assert_eq!(exported["items"].as_array().unwrap().len(), 2);
}

pub async fn assert_demoted_export_refused(world: &AuditedWorld) {
    demote_person(world.public, &world.alice, &world.dave_id).await;
    let refused_res = raw_get(
        world.internal,
        "/v1/namespaces/team/audit-events",
        &world.dave,
        "Accept: text/csv\r\n",
    )
    .await;
    let refused = mounted_body(&refused_res, 403);
    assert_eq!(refused["code"], "access.role_not_allowed");
    assert_eq!(refused["exit_code"], 1);

    create_space(world.public, &world.alice, "Witness After Demotion").await;
    wait_for_items(
        world.internal,
        &world.alice,
        "/v1/namespaces/team/audit-events?kind=space.created&limit=10",
        2,
    )
    .await;
    let exports = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?kind=audit_log.exported&limit=50",
        &world.alice,
    )
    .await;
    assert!(
        !exports["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["actor"]["person"]["id"] == world.dave_id),
        "demoted export must not write audit_log.exported: {exports}"
    );
}

fn assert_csv_headers(head: &str) {
    let lower = head.to_ascii_lowercase();
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert!(
        lower.contains("content-type: text/csv; charset=utf-8\r\n"),
        "{head}"
    );
    assert!(
        lower.contains("content-disposition: attachment; filename=\"audit-log.csv\"\r\n"),
        "{head}"
    );
    assert!(
        lower.contains("cache-control: private, no-store\r\n"),
        "{head}"
    );
    assert!(
        lower.contains("x-content-type-options: nosniff\r\n"),
        "{head}"
    );
    assert!(
        lower.contains("content-security-policy: sandbox\r\n"),
        "{head}"
    );
}

async fn fetch_all_json_items(world: &AuditedWorld, filter_qs: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let path = match cursor {
            Some(tok) => {
                format!("/v1/namespaces/team/audit-events?{filter_qs}&limit=50&cursor={tok}")
            }
            None => format!("/v1/namespaces/team/audit-events?{filter_qs}&limit=50"),
        };
        let page = json_get(world.internal, &path, &world.alice).await;
        out.extend(page["items"].as_array().unwrap().iter().cloned());
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break out,
        }
    }
}

fn expected_csv_row(item: &Value) -> Vec<String> {
    let actor = &item["actor"];
    let actor_kind = actor["kind"].as_str().unwrap();
    let (person_id, person_name, agent_id, agent_name, token_id, token_name) = match actor_kind {
        "person" => (
            opt_str(&actor["person"]["id"]),
            opt_str(&actor["person"]["name"]),
            "",
            "",
            "",
            "",
        ),
        "agent" => (
            opt_str(&actor["sponsor"]["id"]),
            opt_str(&actor["sponsor"]["name"]),
            opt_str(&actor["agent"]["id"]),
            opt_str(&actor["agent"]["name"]),
            "",
            "",
        ),
        "token" => (
            opt_str(&actor["person"]["id"]),
            opt_str(&actor["person"]["name"]),
            "",
            "",
            opt_str(&actor["token"]["id"]),
            opt_str(&actor["token"]["name"]),
        ),
        _ => ("", "", "", "", "", ""),
    };
    let target = &item["target"];
    let space = &item["space"];
    vec![
        item["event_id"].as_str().unwrap().to_owned(),
        item["occurred_at"].as_str().unwrap().to_owned(),
        item["kind"].as_str().unwrap().to_owned(),
        actor_kind.to_owned(),
        person_id.to_owned(),
        person_name.to_owned(),
        agent_id.to_owned(),
        agent_name.to_owned(),
        token_id.to_owned(),
        token_name.to_owned(),
        opt_str(&target["kind"]).to_owned(),
        opt_str(&target["id"]).to_owned(),
        opt_str(&target["key"]).to_owned(),
        opt_str(&target["name"]).to_owned(),
        opt_str(&target["short_link"]).to_owned(),
        opt_str(&space["id"]).to_owned(),
        opt_str(&space["slug"]).to_owned(),
        opt_str(&space["name"]).to_owned(),
    ]
}

fn opt_str(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}
