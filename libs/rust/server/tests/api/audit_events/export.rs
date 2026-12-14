use std::collections::{BTreeMap, HashSet};
use std::str::from_utf8;
use std::sync::atomic::Ordering;
use std::time::Duration;

use lorebay_core::{Caller, SpaceAccessError, check_audit_read};
use lorebay_database::begin_read;
use reqwest::{Client, StatusCode};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use tokio::spawn;
use tokio::time::{Instant, sleep, timeout};

use super::support::{
    AuditedWorld, EXPORT_TIMEOUT, create_space, decode_http_body, demote_person, json_get,
    parse_csv_rows, problem_get, raw_get, seed_csv_backpressure_rows, wait_for_export_count_until,
    wait_for_items,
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
    for accept in [
        "Accept: application/json, text/csv;q=0\r\n",
        "Accept: application/json;charset=utf-8, text/csv;q=0.5\r\n",
        "Accept: */*, text/csv;q=0\r\n",
        "Accept: text/*;q=1, text/csv;q=0., application/json;q=0.5\r\n",
        "Accept: text/csv;charset=utf-8;q=0, text/csv;q=1, application/json;q=0.5\r\n",
    ] {
        let res = raw_get(
            world.internal,
            "/v1/namespaces/team/audit-events?limit=1",
            &world.alice,
            accept,
        )
        .await;
        assert!(res.starts_with("HTTP/1.1 200 OK"), "{accept}: {res}");
        assert!(
            res.to_ascii_lowercase()
                .contains("content-type: application/json\r\n"),
            "{accept}: {res}"
        );
        let page = mounted_body(&res, 200);
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert!(page["next_cursor"].is_string());
    }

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
    batch_ids: &[String],
    short_links: &[(&'static str, String, String)],
) {
    let filter_qs =
        "kind=task.checkpoint_added&kind=task.started&kind=knowledge.written&kind=space.changed";
    let export_deadline = Instant::now() + EXPORT_TIMEOUT;
    let csv_res = raw_get(
        world.internal,
        &format!("/v1/namespaces/team/audit-events?{filter_qs}&limit=0&cursor=not-a-cursor"),
        &world.alice,
        "Accept: text/csv, application/json;q=0.5\r\n",
    )
    .await;
    let (head, body) = decode_http_body(&csv_res);
    assert_csv_headers(&head, 1, 1);

    let exported =
        wait_for_export_count_until(world.internal, &world.alice, 1, export_deadline).await;
    assert_export_event_recorded(world, &exported);

    let rows = parse_csv_rows(&body);
    assert_eq!(
        rows[0].iter().map(String::as_str).collect::<Vec<_>>(),
        CSV_HEADER
    );
    let data_rows = &rows[1..];
    assert!(data_rows.len() >= 112, "got {}", data_rows.len());
    assert!(!body.contains("CSV Hidden"));
    assert!(!body.contains("Secret"));
    assert!(!body.contains('@'));
    let knowledge_names: HashSet<_> = data_rows
        .iter()
        .filter(|row| row[2] == "knowledge.written")
        .map(|row| row[13].as_str())
        .collect();
    assert_eq!(
        knowledge_names,
        HashSet::from(["'=CSV Entry 1", "'-CSV Entry 2"])
    );
    let exported_ids: HashSet<&str> = data_rows.iter().map(|row| row[0].as_str()).collect();
    assert!(
        batch_ids
            .iter()
            .all(|id| exported_ids.contains(id.as_str()))
    );

    let row_links: BTreeMap<&str, &str> = data_rows
        .iter()
        .map(|row| (row[0].as_str(), row[14].as_str()))
        .collect();
    for (_, event_id, expected_link) in short_links {
        assert_eq!(
            row_links.get(event_id.as_str()).copied(),
            Some(expected_link.as_str())
        );
    }

    assert_csv_matches_json(world, filter_qs, data_rows, live_task, visible_slug).await;
    assert_csv_hidden_counts(world, filter_qs).await;
}

fn assert_export_event_recorded(world: &AuditedWorld, exported: &Value) {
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

async fn assert_csv_matches_json(
    world: &AuditedWorld,
    filter_qs: &str,
    data_rows: &[Vec<String>],
    live_task: &Value,
    visible_slug: &str,
) {
    let json_items = fetch_all_json_items(world, filter_qs).await;
    assert_eq!(data_rows.len(), json_items.len());
    for (csv_row, json_item) in data_rows.iter().zip(json_items.iter()) {
        assert_eq!(csv_row, &expected_csv_row(json_item), "{json_item}");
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
}

pub async fn assert_interrupted_export_records(world: &AuditedWorld, space_slug: &str) {
    assert_export_excludes_later_entry(world).await;
    seed_csv_backpressure_rows(world, space_slug).await;
    let path = "/v1/namespaces/team/audit-events?kind=space.changed";
    let (stream, _) = open_csv_export(world, path).await;
    sleep(Duration::from_millis(500)).await;
    timeout(
        Duration::from_secs(3),
        json_get(
            world.internal,
            "/v1/namespaces/team/audit-events",
            &world.alice,
        ),
    )
    .await
    .expect("an unread CSV response must not block a JSON audit read");
    drop(stream);

    let exported = wait_for_export_count_until(
        world.internal,
        &world.alice,
        5,
        Instant::now() + EXPORT_TIMEOUT,
    )
    .await;
    assert_eq!(exported["items"].as_array().unwrap().len(), 5);
}

async fn assert_export_excludes_later_entry(world: &AuditedWorld) {
    let (mut stream, mut raw) =
        open_csv_export(world, "/v1/namespaces/team/audit-events?kind=space.created").await;
    let space = create_space(world.public, &world.alice, "After Export Started").await;
    let page = wait_for_items(
        world.internal,
        &world.alice,
        "/v1/namespaces/team/audit-events?kind=space.created&limit=100",
        2,
    )
    .await;
    let later = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["target"]["id"] == space["id"])
        .expect("the later entry must be visible through JSON");
    timeout(Duration::from_secs(10), stream.read_to_end(&mut raw))
        .await
        .unwrap()
        .unwrap();
    let response = from_utf8(&raw).unwrap();
    let (_, body) = decode_http_body(response);
    assert!(
        !body.contains(later["event_id"].as_str().unwrap()),
        "{body}"
    );
    assert!(!body.contains("After Export Started"), "{body}");
}

async fn open_csv_export(world: &AuditedWorld, path: &str) -> (TcpStream, Vec<u8>) {
    let socket = TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(1024).unwrap();
    let mut stream = socket.connect(world.internal).await.unwrap();
    let req = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: 127.0.0.1\r\n\
         Authorization: Bearer {}\r\n\
         Accept: text/csv\r\n\
         Connection: close\r\n\r\n",
        world.alice
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    let mut chunk = [0_u8; 64];
    timeout(Duration::from_secs(2), async {
        while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut chunk).await.unwrap();
            assert!(n > 0, "EOF before headers");
            raw.extend_from_slice(&chunk[..n]);
        }
    })
    .await
    .unwrap();
    let preview = from_utf8(&raw).unwrap();
    assert!(preview.starts_with("HTTP/1.1 200 OK"), "{preview}");
    (stream, raw)
}

pub async fn assert_demoted_export_refused(world: &AuditedWorld, dave_before: &Caller) {
    let refused_res = if world.fixture.postgres.is_some() {
        world.pause.arm();
        let (internal, dave) = (world.internal, world.dave.clone());
        let pending = spawn(async move {
            raw_get(
                internal,
                "/v1/namespaces/team/audit-events",
                &dave,
                "Accept: text/csv\r\n",
            )
            .await
        });
        world.pause.entered.notified().await;
        demote_person(world.public, &world.alice, &world.dave_id).await;
        world.pause.release.notify_one();
        pending.await.unwrap()
    } else {
        demote_person(world.public, &world.alice, &world.dave_id).await;
        raw_get(
            world.internal,
            "/v1/namespaces/team/audit-events",
            &world.dave,
            "Accept: text/csv\r\n",
        )
        .await
    };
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
    assert_demoted_checks(world, dave_before).await;
    assert_export_access_loss(world).await;
}

async fn assert_demoted_checks(world: &AuditedWorld, dave_before: &Caller) {
    let tx = begin_read(world.auth.database.connection()).await.unwrap();
    let stale_err = check_audit_read(&world.auth.library, &tx, dave_before, "team", None)
        .await
        .expect_err(
            "previously verified demoted admin must be refused at library read & stream recheck",
        );
    tx.rollback().await.unwrap();
    assert!(
        matches!(stale_err, SpaceAccessError::PermissionRequired),
        "{stale_err}"
    );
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

async fn assert_export_access_loss(world: &AuditedWorld) {
    let response = Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!(
            "http://{}/v1/namespaces/team/audit-events",
            world.internal
        ))
        .bearer_auth(&world.alice)
        .header("Accept", "text/csv")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    world.policy.refuse_reads.store(true, Ordering::SeqCst);
    let body = timeout(Duration::from_secs(10), response.bytes()).await;
    world.policy.refuse_reads.store(false, Ordering::SeqCst);
    assert!(
        body.expect("access-loss body read must finish within ten seconds")
            .is_err(),
        "losing access after CSV headers must fail the body read"
    );
}

pub(super) fn assert_csv_headers(head: &str, events: u64, private_spaces: u64) {
    for (name, count) in [("events", events), ("private-spaces", private_spaces)] {
        assert!(
            head.to_ascii_lowercase()
                .contains(&format!("lorebay-hidden-{name}: {count}\r\n")),
            "{head}"
        );
    }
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

async fn assert_csv_hidden_counts(world: &AuditedWorld, filter_qs: &str) {
    let page = json_get(
        world.internal,
        &format!("/v1/namespaces/team/audit-events?{filter_qs}"),
        &world.alice,
    )
    .await;
    assert_eq!(page["hidden"]["events"], 1);
    assert_eq!(page["hidden"]["private_spaces"], 1);
    assert_hidden_csv_counts(world, "", 2, 1).await;
    assert_hidden_csv_counts(world, "kind=task.started", 0, 0).await;
}

pub(super) async fn assert_hidden_csv_counts(
    world: &AuditedWorld,
    query: &str,
    events: u64,
    spaces: u64,
) {
    let path = format!("/v1/namespaces/team/audit-events?{query}");
    let page = json_get(world.internal, &path, &world.alice).await;
    assert_eq!(page["hidden"]["events"], events);
    assert_eq!(page["hidden"]["private_spaces"], spaces);
    let response = raw_get(
        world.internal,
        &format!("{path}&limit=0&cursor=not-a-cursor"),
        &world.alice,
        "Accept: text/csv\r\n",
    )
    .await;
    let (head, _) = decode_http_body(&response);
    assert_csv_headers(&head, events, spaces);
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
        match opt_str(&target["name"]) {
            "=CSV Entry 1" => "'=CSV Entry 1",
            "-CSV Entry 2" => "'-CSV Entry 2",
            name => name,
        }
        .to_owned(),
        opt_str(&target["short_link"]).to_owned(),
        opt_str(&space["id"]).to_owned(),
        opt_str(&space["slug"]).to_owned(),
        opt_str(&space["name"]).to_owned(),
    ]
}

fn opt_str(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}
