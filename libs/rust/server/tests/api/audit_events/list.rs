use std::collections::{BTreeMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::Ordering;

use lorebay_storage::{ErasureCause, ScopeKind};
use serde_json::{Value, json};
use tokio::spawn;
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::export::{assert_csv_headers, assert_hidden_csv_counts};
use super::support::{
    AuditedWorld, ExpectedEvents, create_space, decode_http_body, delete_file_version_in_host,
    delete_task_in_host, erase_scope_in_host, json_get, parse_csv_rows, problem_get, raw_get,
    remove_space_member, rename_knowledge, restart_with_accounts, wait_for_audit_page,
    wait_for_items,
};
use crate::helpers::{ConfigurableReadPolicy, json_call};

pub fn assert_actor_variants_and_nulls(first_page: &Value, expected: &ExpectedEvents) {
    let items = first_page["items"].as_array().unwrap();
    assert_eq!(
        first_page["hidden"],
        json!({"events": 2, "private_spaces": 1})
    );
    assert!(!first_page.to_string().contains("Secret Guide"));
    assert!(!first_page.to_string().contains('@'));

    for pair in items.windows(2) {
        let left = pair[0]["occurred_at"].as_str().unwrap();
        let right = pair[1]["occurred_at"].as_str().unwrap();
        assert!(
            left >= right,
            "expected descending order: {left} vs {right}"
        );
    }
    for item in items {
        assert_explicit_item_keys(item);
    }

    let token_item = find_event(items, &expected.host_ids.token_actor_event);
    assert_eq!(
        token_item["actor"],
        json!({
            "kind": "token",
            "person": {"id": expected.carol_id, "name": "carol"},
            "token": {"id": expected.host_ids.token_id, "name": "Deploy key"}
        })
    );
    let lorebay_item = find_event(items, &expected.host_ids.lorebay_event);
    assert_eq!(lorebay_item["actor"], json!({"kind": "lorebay"}));

    let agent_task = items
        .iter()
        .find(|item| {
            item["kind"] == "task.started" && item["actor"]["sponsor"]["id"] == expected.alice_id
        })
        .expect("alice agent task");
    assert_eq!(agent_task["actor"]["kind"], "agent");
    assert_eq!(agent_task["actor"]["agent"]["name"], "Scout");
    assert_eq!(agent_task["actor"]["agent"]["vendor"]["name"], "Scout");
    assert!(agent_task["actor"]["agent"]["id"].as_str().is_some());
    assert_eq!(agent_task["actor"]["sponsor"]["name"], "alice");
}

fn assert_explicit_item_keys(item: &Value) {
    let obj = item.as_object().unwrap();
    for key in [
        "event_id",
        "occurred_at",
        "kind",
        "actor",
        "target",
        "space",
    ] {
        assert!(obj.contains_key(key), "missing key {key}: {item}");
    }
    let actor = item["actor"].as_object().unwrap();
    assert!(matches!(
        actor["kind"].as_str(),
        Some("person" | "agent" | "token" | "lorebay")
    ));
    if let Some(person) = actor.get("person") {
        assert!(!person.as_object().unwrap().contains_key("former"));
    }
    if let Some(sponsor) = actor.get("sponsor") {
        assert!(!sponsor.as_object().unwrap().contains_key("former"));
    }
    if let Some(target) = obj.get("target").and_then(Value::as_object) {
        for key in ["kind", "id", "key", "name", "short_link"] {
            assert!(target.contains_key(key), "missing target key {key}: {item}");
        }
    }
}

pub fn assert_targets_and_links(first_page: &Value, expected: &ExpectedEvents, web_base: &str) {
    let items = first_page["items"].as_array().unwrap();
    let live_task = items
        .iter()
        .find(|item| {
            item["kind"] == "task.started" && item["target"]["key"] == expected.alice_task["key"]
        })
        .unwrap();
    assert_eq!(live_task["target"]["kind"], "task");
    assert_eq!(live_task["target"]["id"], expected.alice_task["task_id"]);
    assert_eq!(live_task["target"]["key"], expected.alice_task["key"]);
    assert_eq!(live_task["target"]["name"], "Agent task");
    assert_eq!(
        live_task["target"]["short_link"],
        expected.alice_task["short_link"]
    );
    assert_eq!(live_task["space"]["name"], "Visible Space");

    let live_file = items
        .iter()
        .find(|item| {
            item["kind"] == "file.uploaded" && item["target"]["id"] == expected.uploaded_file["id"]
        })
        .unwrap();
    assert_eq!(live_file["target"]["kind"], "file");
    assert_eq!(live_file["target"]["id"], expected.uploaded_file["id"]);
    assert_eq!(live_file["target"]["name"], "task-note.txt");

    assert_request_target(items, expected, web_base);

    let facts_only = find_event(items, &expected.host_ids.facts_only_event);
    assert_eq!(
        facts_only["target"]["id"],
        expected.host_ids.facts_only_target_id
    );
    assert_eq!(facts_only["target"]["name"], "Facts Only Goal");

    let erased = find_event(items, &expected.host_ids.erased_event);
    assert_eq!(erased["target"]["id"], expected.host_ids.erased_target_id);
    assert_eq!(erased["target"]["name"], Value::Null);
    assert_eq!(erased["target"]["short_link"], Value::Null);

    for (kind, event_id, expected_link) in &expected.host_ids.short_link_events {
        let item = find_event(items, event_id);
        assert_eq!(item["target"]["kind"], *kind, "{event_id}");
        assert_eq!(
            item["target"]["short_link"],
            expected_link.as_str(),
            "{web_base}"
        );
    }
    assert!(items.iter().any(|item| item["target"]["kind"] == "space"));
    assert!(items.iter().any(|item| item["target"]["kind"] == "tenant"));
    assert!(items.iter().any(|item| item["target"]["kind"] == "agent"
        && item["target"]["vendor"]["name"] == item["target"]["name"]));
    assert!(items.iter().any(|item| item["target"]["kind"] == "person"));
    assert!(items.iter().any(|item| {
        item["target"]["kind"] == "knowledge"
            && item["kind"] == "knowledge.removed"
            && item["target"]["name"] == "Deleted Guide"
    }));
}

pub async fn assert_filtered_space_pages(world: &AuditedWorld, newer: &Value, older: &Value) {
    let path = "/v1/namespaces/team/audit-events?kind=space.created&person=alice&actor=people";
    let page_one = json_get(world.internal, &format!("{path}&limit=1"), &world.alice).await;
    assert_eq!(
        page_one["hidden"],
        json!({"events": 0, "private_spaces": 0})
    );
    assert_eq!(page_target_ids(&page_one), [&newer["id"]]);
    let cursor = page_one["next_cursor"].as_str().unwrap();

    let appended = create_space(world.public, &world.alice, "Appended Space").await;
    let with_max = wait_for_audit_page(
        world.internal,
        &world.alice,
        &format!("{path}&to=9999-12-31T23:59:59.999Z"),
        |page| page_target_ids(page).contains(&&appended["id"]),
    )
    .await;
    assert_eq!(
        page_target_ids(&with_max),
        [&appended["id"], &newer["id"], &older["id"]]
    );

    let page_two = json_get(
        world.internal,
        &format!("{path}&limit=1&cursor={cursor}"),
        &world.alice,
    )
    .await;
    assert_eq!(page_target_ids(&page_two), [&older["id"]]);
    assert!(page_two["next_cursor"].is_null());
    assert!(page_two.get("hidden").is_none());

    let occurred_at = page_one["items"][0]["occurred_at"].as_str().unwrap();
    let window = json_get(
        world.internal,
        &format!("{path}&from={occurred_at}&to={occurred_at}"),
        &world.alice,
    )
    .await;
    assert!(page_target_ids(&window).contains(&&newer["id"]));
    assert!(
        window["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["occurred_at"] == occurred_at)
    );

    let wrong_cursor = problem_get(
        world.internal,
        &format!("/v1/namespaces/team/audit-events?kind=space.created&person=bob&actor=people&cursor={cursor}"),
        &world.alice,
        422,
    )
    .await;
    assert_eq!(wrong_cursor["errors"][0]["field"], "cursor");
}

pub fn page_target_ids(page: &Value) -> Vec<&Value> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["target"]["id"])
        .collect()
}

fn assert_request_target(items: &[Value], expected: &ExpectedEvents, web_base: &str) {
    let req = items
        .iter()
        .find(|item| item["kind"] == "request.created")
        .unwrap();
    assert_eq!(req["target"]["kind"], "request");
    assert_eq!(req["target"]["key"], expected.created_request["key"]);
    assert_eq!(req["target"]["name"], Value::Null);
    let link = &expected.created_request["short_link"];
    let prefix = format!("{web_base}/r/");
    assert!(link.as_str().unwrap().starts_with(&prefix));
    assert_eq!(&req["target"]["short_link"], link);
}

pub async fn assert_kind_filters(world: &AuditedWorld) {
    let multi_kind = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?kind=space.created&kind=knowledge.written&limit=100",
        &world.alice,
    )
    .await;
    let kinds: HashSet<&str> = multi_kind["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, HashSet::from(["space.created", "knowledge.written"]));

    let mixed_bad = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?kind=knowledge.written&kind=knowledge.written&kind=bad%00&limit=100",
        &world.alice,
    )
    .await;
    assert!(
        mixed_bad["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["kind"] == "knowledge.written")
    );
    assert!(!mixed_bad["items"].as_array().unwrap().is_empty());

    let only_bad = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?kind=%00",
        &world.alice,
    )
    .await;
    assert!(only_bad["items"].as_array().unwrap().is_empty());
    assert_eq!(
        only_bad["hidden"],
        json!({"events": 0, "private_spaces": 0})
    );
}

pub async fn assert_deleted_task_and_file_names(world: &AuditedWorld, expected: &ExpectedEvents) {
    let task_id = expected.alice_task["task_id"].as_str().unwrap();
    let before = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?limit=100",
        &world.alice,
    )
    .await;
    let items = before["items"].as_array().unwrap();
    let started_ev_id = find_target_event(
        items,
        "task.started",
        expected.alice_task["key"].as_str().unwrap(),
        "key",
    );
    let file_ev_id = find_target_event(
        items,
        "file.uploaded",
        expected.uploaded_file["id"].as_str().unwrap(),
        "id",
    );

    let direct_del_ev = delete_direct_file_and_check_facts(world, expected).await;
    let task_scope = delete_task_in_host(world, &expected.visible_slug, task_id).await;
    let after = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?limit=100",
        &world.alice,
    )
    .await;
    let after_items = after["items"].as_array().unwrap();
    let deleted_task = find_event(after_items, &started_ev_id);
    assert_eq!(deleted_task["target"]["id"], expected.alice_task["task_id"]);
    assert_eq!(deleted_task["target"]["name"], "Agent task");
    assert_eq!(
        find_event(after_items, &file_ev_id)["target"]["name"],
        "task-note.txt"
    );

    assert_csv_deleted_task(world, &started_ev_id, &file_ev_id, expected).await;
    assert_post_projection_erasure_and_removal(world, expected, &direct_del_ev, task_scope).await;
}

async fn delete_direct_file_and_check_facts(
    world: &AuditedWorld,
    expected: &ExpectedEvents,
) -> String {
    let pins = format!("/v1/namespaces/team/spaces/{}/pins", expected.visible_slug);
    for file in [&expected.direct_file, &expected.uploaded_file] {
        json_call(
            world.internal,
            ("POST", &pins),
            &world.alice,
            json!({"target":file["key"]}),
            201,
        )
        .await;
    }
    delete_file_version_in_host(
        world,
        &expected.visible_slug,
        expected.direct_file["key"].as_str().unwrap(),
    )
    .await;
    let remaining = json_get(world.internal, &pins, &world.alice).await;
    assert_eq!(remaining["count"], 1);
    assert_eq!(
        remaining["items"][0]["target"]["id"],
        expected.uploaded_file["id"]
    );
    assert_eq!(remaining["items"][0]["place"], 1);
    let direct_del = wait_for_items(
        world.internal,
        &world.alice,
        "/v1/namespaces/team/audit-events?kind=file.version_deleted",
        1,
    )
    .await;
    let direct_del_ev = direct_del["items"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(direct_del["items"][0]["target"]["name"], "direct-file.txt");
    direct_del_ev
}

async fn assert_csv_deleted_task(
    world: &AuditedWorld,
    started_ev_id: &str,
    file_ev_id: &str,
    expected: &ExpectedEvents,
) {
    let csv_res = raw_get(
        world.internal,
        "/v1/namespaces/team/audit-events?kind=task.started&kind=file.uploaded&kind=file.version_deleted",
        &world.alice,
        "Accept: text/csv\r\n",
    )
    .await;
    let (_, body) = decode_http_body(&csv_res);
    let rows = parse_csv_rows(&body);
    let row_map: BTreeMap<String, Vec<String>> = rows
        .into_iter()
        .skip(1)
        .map(|row| (row[0].clone(), row))
        .collect();
    assert_eq!(row_map[started_ev_id][12], expected.alice_task["task_id"]);
    assert_eq!(row_map[started_ev_id][14], "Agent task");
    assert_eq!(row_map[file_ev_id][14], "task-note.txt");
    assert!(body.contains("direct-file.txt"));
}

async fn assert_post_projection_erasure_and_removal(
    world: &AuditedWorld,
    expected: &ExpectedEvents,
    direct_del_ev: &str,
    task_scope: Uuid,
) {
    erase_scope_in_host(
        world,
        ScopeKind::Record,
        &task_scope.to_string(),
        ErasureCause::Removal,
    )
    .await;
    let direct_file_id = expected.direct_file["id"].as_str().unwrap();
    erase_scope_in_host(
        world,
        ScopeKind::File,
        direct_file_id,
        ErasureCause::Erasure,
    )
    .await;
    erase_scope_in_host(
        world,
        ScopeKind::Record,
        &expected.host_ids.facts_only_target_id,
        ErasureCause::Removal,
    )
    .await;

    let page = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?limit=100",
        &world.alice,
    )
    .await;
    let items = page["items"].as_array().unwrap();
    assert_eq!(
        find_event(items, direct_del_ev)["target"]["name"],
        Value::Null
    );
    assert_eq!(
        find_event(items, &expected.host_ids.facts_only_event)["target"]["name"],
        Value::Null
    );

    let csv_res = raw_get(
        world.internal,
        "/v1/namespaces/team/audit-events?kind=file.version_deleted&kind=space.changed&kind=file.uploaded&kind=task.started",
        &world.alice,
        "Accept: text/csv\r\n",
    )
    .await;
    assert!(!csv_res.contains("direct-file.txt"));
    assert!(!csv_res.contains("Facts Only Goal"));
    assert_removed_task_file_names(items, &csv_res, expected);
}

fn assert_removed_task_file_names(items: &[Value], csv: &str, expected: &ExpectedEvents) {
    let (_, body) = decode_http_body(csv);
    let rows = parse_csv_rows(&body);
    for (kind, id) in [
        (
            "task.started",
            expected.alice_task["task_id"].as_str().unwrap(),
        ),
        (
            "file.uploaded",
            expected.uploaded_file["id"].as_str().unwrap(),
        ),
    ] {
        let event_id = find_target_event(items, kind, id, "id");
        assert_eq!(find_event(items, &event_id)["target"]["name"], Value::Null);
        let row = rows.iter().skip(1).find(|row| row[0] == event_id).unwrap();
        assert_eq!(row[12], id);
        assert!(row[14].is_empty());
    }
}

fn assert_marked_former(items: &[Value], person_id: &str) {
    for actor in items.iter().map(|item| &item["actor"]) {
        for role in ["person", "sponsor"] {
            if actor[role]["id"] == person_id {
                assert_eq!(actor[role]["former"], true, "{actor}");
            }
        }
        for role in ["agent", "token"] {
            assert!(actor[role].get("former").is_none(), "{actor}");
        }
    }
}

pub async fn assert_removed_person_history(world: &mut AuditedWorld, expected: &ExpectedEvents) {
    restart_with_accounts(world).await;
    let path =
        "/v1/namespaces/team/audit-events?person=carol&kind=knowledge.written&kind=task.started";
    let before = json_get(world.internal, path, &world.alice).await;
    let expected_ids: Vec<String> = item_ids(&before).into_iter().map(str::to_owned).collect();
    assert!(!expected_ids.is_empty());

    let removal_path = format!("/api/v1/namespaces/team/people/{}", expected.carol_id);
    let preview = json_call(
        world.public,
        ("DELETE", &removal_path),
        &world.alice,
        json!({"confirm":false}),
        422,
    )
    .await;
    let confirmation = preview["confirmation"].as_str().unwrap();
    json_call(
        world.public,
        ("DELETE", &removal_path),
        &world.alice,
        json!({"confirm":true, "confirmation":confirmation}),
        200,
    )
    .await;

    let page = json_get(world.internal, path, &world.alice).await;
    let after_ids: Vec<String> = item_ids(&page).into_iter().map(str::to_owned).collect();
    assert_eq!(after_ids, expected_ids);
    let items = page["items"].as_array().unwrap();
    assert!(items.iter().any(|item| item["kind"] == "knowledge.written"
        && item["actor"]["person"]["id"] == expected.carol_id));
    assert!(items.iter().any(|item| item["kind"] == "task.started"
        && item["actor"]["sponsor"]["id"] == expected.carol_id));
    assert_marked_former(items, &expected.carol_id);

    let csv_res = raw_get(world.internal, path, &world.alice, "Accept: text/csv\r\n").await;
    let (_, body) = decode_http_body(&csv_res);
    let rows = parse_csv_rows(&body);
    let csv_ids: Vec<String> = rows.iter().skip(1).map(|row| row[0].clone()).collect();
    assert_eq!(csv_ids, expected_ids);
    assert!(rows.iter().skip(1).all(|row| row[6] == "true"), "{body}");
    assert!(body.contains("carol"), "{body}");
    assert!(body.contains("CarolBot"), "{body}");

    let refused = problem_get(
        world.internal,
        "/v1/namespaces/team/audit-events",
        &expected.carol_token,
        401,
    )
    .await;
    assert_eq!(refused["code"], "cli_sign_in.ended");
    assert_eq!(refused["exit_code"], 3);
}

pub async fn assert_paused_read_and_hidden_move(world: &AuditedWorld, expected: &ExpectedEvents) {
    let url = "/v1/namespaces/team/audit-events?kind=knowledge.written&limit=100";
    let filtered_before = json_get(world.internal, url, &world.alice).await;
    assert_eq!(
        filtered_before["hidden"],
        json!({"events": 1, "private_spaces": 1})
    );
    let csv_path = "/v1/namespaces/team/audit-events?kind=knowledge.written";
    assert_hidden_csv_counts(world, "kind=knowledge.written", 1, 1).await;
    let visible_before = filtered_before["items"].as_array().unwrap().len();
    assert!(
        filtered_before.to_string().contains("Before Removal Name"),
        "{filtered_before}"
    );

    let paused = pause_audit_reads(world, url, csv_path).await;

    remove_space_member(world.public, &world.bob, &expected.shared_slug, "alice").await;
    rename_knowledge(
        world.public,
        &world.bob,
        &expected.shared_slug,
        &expected.shared_knowledge_key,
        "After Removal Name",
    )
    .await;
    if let Some((task, csv)) = paused {
        world.pause.release.notify_one();
        world.pause.release.notify_one();
        let page = task.await.unwrap();
        let csv = csv.await.unwrap();
        assert_csv_headers(&decode_http_body(&csv).0, 1, 1);
        assert!(
            page.to_string().contains("Before Removal Name"),
            "paused snapshot should retain pre-removal target: {page}"
        );
        assert!(!page.to_string().contains("After Removal Name"), "{page}");
    }

    let filtered_after = json_get(world.internal, url, &world.alice).await;
    assert!(!filtered_after.to_string().contains("After Removal Name"));
    assert_eq!(
        filtered_after["hidden"],
        json!({"events": 2, "private_spaces": 2})
    );
    assert_hidden_csv_counts(world, "kind=knowledge.written", 2, 2).await;
    assert_eq!(
        filtered_after["items"].as_array().unwrap().len(),
        visible_before - 1
    );
}

pub async fn assert_host_named_reader(
    internal: SocketAddr,
    bob: &str,
    policy: &ConfigurableReadPolicy,
) {
    policy.override_permissions.store(true, Ordering::SeqCst);
    let res = json_get(internal, "/v1/namespaces/team/audit-events", bob).await;
    assert!(!res["items"].as_array().unwrap().is_empty());
    policy.override_permissions.store(false, Ordering::SeqCst);
}

async fn pause_audit_reads(
    world: &AuditedWorld,
    url: &'static str,
    csv_path: &'static str,
) -> Option<(JoinHandle<Value>, JoinHandle<String>)> {
    // SQLite pools a single connection, so holding a paused read blocks concurrent writers there.
    if world.fixture.postgres.is_some() {
        world.pause.arm();
        let (internal, alice) = (world.internal, world.alice.clone());
        let task = spawn(async move { json_get(internal, url, &alice).await });
        world.pause.entered.notified().await;
        world.pause.arm_after(2);
        let (internal, alice) = (world.internal, world.alice.clone());
        let csv =
            spawn(async move { raw_get(internal, csv_path, &alice, "Accept: text/csv\r\n").await });
        world.pause.entered.notified().await;
        Some((task, csv))
    } else {
        None
    }
}

fn find_event<'a>(items: &'a [Value], event_id: &str) -> &'a Value {
    items
        .iter()
        .find(|item| item["event_id"] == event_id)
        .unwrap_or_else(|| panic!("missing event_id {event_id} in items"))
}

fn item_ids(page: &Value) -> Vec<&str> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["event_id"].as_str().unwrap())
        .collect()
}

fn find_target_event(items: &[Value], kind: &str, expected: &str, field: &str) -> String {
    items
        .iter()
        .find(|item| item["kind"] == kind && item["target"][field] == expected)
        .unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_owned()
}
