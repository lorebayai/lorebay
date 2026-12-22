use crate::helpers as api_helpers;
use crate::idempotency;
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use lorebay_core::{Position, head_position};
use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Order, Query};
use serde_json::{Value, json};
use tokio::task::yield_now;
use tokio::time::{sleep, timeout};

use api_helpers::join_agent_in_space;
use api_helpers::named_agent_id;
use api_helpers::{
    Server, TEST_PASSWORD, assert_invalid_cursor_times, assert_problem, authorize_for,
    call as call_tool, create_space, list_page, list_response, login, millis, namespace_path,
    namespace_space_path, request, task_key, walk,
};

use helpers::*;

pub(crate) mod helpers;

mod attribution;
mod change;
mod filters;
mod passages;
mod results;

#[tokio::test]
async fn create_task_returns_task_id_and_key() {
    let (server, person, agent) = setup().await;
    let created = create(&server, &agent, SPACE, "Research #K-999").await;
    let id = created["task_id"].as_str().unwrap();
    assert_eq!(id.len(), 26);
    assert!(
        id.bytes()
            .all(|byte| b"0123456789abcdefghjkmnpqrstvwxyz".contains(&byte))
    );
    assert!(created.get("id").is_none());
    assert_eq!(created.get("parent"), Some(&Value::Null));
    assert_eq!(created["key"], task_key(1));
    assert_eq!(created["title"], "Research #K-999");
    let task = read(&server, &person, &task_key(1)).await;
    assert_eq!(task["latest_checkpoint"], Value::Null);
    assert_eq!(
        list_page(&server, &person, &tasks_path(), &[]).await["items"][0]["latest_checkpoint"],
        Value::Null
    );
    assert_eq!(task["title"], "Research #K-999");
    assert_eq!(task["state"], "working");
    assert_eq!(task["person"], "alice");
    assert_eq!(task["agent_name"], "Research agent");
    assert_eq!(task["task_id"], id);
    assert_eq!(task["started_at"], task["last_activity_at"]);
    assert!(millis(&task["started_at"]).as_i64().unwrap() > 0);
    assert!(task["ended_at"].is_null());
    assert_eq!(task["result"], Value::Null);
    assert_eq!(task["files"], json!([]));
    assert!(task.get("outline").is_none());
    assert_eq!(read(&server, &agent, &task_key(1)).await, task);
    assert_eq!(outline(&server, &person, &task_key(1)).await, json!([]));
    assert_task_paths(&server, &[&person, &agent], &task).await;
    let renamed = request(
        &server,
        &person,
        Method::PATCH,
        &namespace_space_path(SPACE),
        json!({"slug":"research", "name":"Research space"}),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    let renamed = renamed.json::<Value>().await.unwrap();
    assert_eq!(renamed["id"], task["space"]["id"]);
    let mut expected = task;
    expected["space"]["slug"] = json!("research");
    expected["space"]["name"] = json!("Research space");
    assert_task_paths(&server, &[&person, &agent], &expected).await;
    assert_task_schema(&server).await;
    assert_keyed_task_writes(&server, &person, &agent, "research", &expected).await;
    server.stop().await;
}

#[tokio::test]
async fn create_task_takes_next_key_in_space() {
    let (server, person, agent) = setup().await;
    create_space(&server, &person, "Other").await;
    join_agent_in_space(&server, &person, &agent, "other", "Research agent").await;
    let first = create(&server, &agent, SPACE, "First").await;
    assert_eq!(first["key"], task_key(1));
    let path = format!("{}/tasks", namespace_space_path("other"));
    for parent in [
        first["task_id"].as_str().unwrap(),
        "00000000000000000000000000",
    ] {
        let body = json!({"title":"Wrong parent","parent":parent});
        let refusal = request(&server, &agent, Method::POST, &path, body).await;
        assert_problem(refusal, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    let (second, third) = tokio::join!(
        create(&server, &agent, SPACE, "Second"),
        create(&server, &agent, SPACE, "Third")
    );
    let mut keys = [
        second["key"].as_str().unwrap(),
        third["key"].as_str().unwrap(),
    ];
    keys.sort_unstable();
    assert_eq!(keys, [task_key(2), task_key(3)]);
    assert_ne!(second["task_id"], third["task_id"]);
    let other = create(&server, &agent, "other", "Other first").await;
    assert_eq!(other["key"], task_key(1));
    assert_space_task_counts(&server, &person, 3, 1).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(
        directory,
        &[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)],
    )
    .await;
    assert_eq!(
        create(&server, &agent, SPACE, "After restart").await["key"],
        task_key(4)
    );
    assert_eq!(
        create(&server, &agent, "other", "Other second").await["key"],
        task_key(2)
    );
    let person = server.tokens().await;
    assert_space_task_counts(&server, &person, 4, 2).await;
    server.stop().await;
}

async fn assert_space_task_counts(server: &Server, person: &Value, team: u64, other: u64) {
    let page = list_page(server, person, &namespace_path("/spaces"), &[]).await;
    let by_slug: HashMap<&str, u64> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|space| space["role"].is_string())
        .map(|space| {
            (
                space["slug"].as_str().unwrap(),
                space["counts"]["tasks"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(by_slug[SPACE], team);
    assert_eq!(by_slug["other"], other);
    assert_eq!(
        list_page(server, person, &namespace_space_path(SPACE), &[]).await["counts"]["tasks"],
        team
    );
    assert_eq!(
        list_page(server, person, &namespace_space_path("other"), &[]).await["counts"]["tasks"],
        other
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API scenario keeps keyed refusal ordering beside its existing unkeyed flow"
)]
async fn create_task_fails_when_caller_is_person() {
    let (server, person, agent) = setup().await;
    let bob = login(&server, "bob").await;
    let task = create(&server, &agent, SPACE, "Original").await;
    let mut observed = Vec::new();
    let mut expected = Vec::new();
    for (suffix, body) in [
        ("", json!({"title":"Forbidden"})),
        ("", json!({"title":"Forbidden","parent":task["task_id"]})),
        ("/T-999/claim", Value::Null),
        ("/T-999/checkpoints", json!({"headline":"Forbidden"})),
    ] {
        let path = format!("{}/tasks{suffix}", namespace_space_path("missing"));
        let response = idempotency::send(
            &server,
            &person,
            (Method::POST, &path, &uuid::Uuid::now_v7().to_string()),
            body,
        )
        .await;
        let status = response.status();
        let problem = response.json::<Value>().await.unwrap();
        observed.push((path.clone(), status, problem["code"].clone()));
        expected.push((path, StatusCode::FORBIDDEN, json!("task.agent_only")));
    }
    assert_eq!(observed, expected);
    let mut expected = None;
    for tokens in [&person, &bob] {
        for space in [SPACE, "missing"] {
            let response = request(
                &server,
                tokens,
                Method::POST,
                &format!("{}/tasks", namespace_space_path(space)),
                json!({"title":"Forbidden"}),
            )
            .await;
            let refusal = assert_problem(response, StatusCode::FORBIDDEN, "task.agent_only").await;
            if let Some(expected) = &expected {
                assert_eq!(&refusal, expected);
            } else {
                expected = Some(refusal.clone());
            }
            assert_eq!(
                assert_problem(
                    checkpoint_request(
                        &server,
                        tokens,
                        space,
                        task["task_id"].as_str().unwrap(),
                        "Forbidden"
                    )
                    .await,
                    StatusCode::FORBIDDEN,
                    "task.agent_only"
                )
                .await,
                refusal
            );
        }
    }
    assert_eq!(outline(&server, &person, &task_key(1)).await, json!([]));
    assert_eq!(
        list_page(&server, &person, &tasks_path(), &[]).await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API scenario keeps keyed refusal ordering beside its existing unkeyed flow"
)]
async fn create_task_fails_when_title_is_empty() {
    let (server, person, agent) = setup().await;
    let mut observed = Vec::new();
    let mut expected = Vec::new();
    for (method, suffix, body) in [
        (Method::POST, "", json!({"title":""})),
        (Method::PATCH, "/T-999", json!({"title":""})),
        (Method::POST, "/T-999/finish", json!({"state":"invalid"})),
        (
            Method::POST,
            "/T-999/finish",
            json!({"state":"failed","reason":""}),
        ),
        (Method::POST, "/T-999/cancel", json!({"reason":""})),
    ] {
        let path = format!("{}/tasks{suffix}", namespace_space_path("missing"));
        let response = idempotency::send(
            &server,
            &agent,
            (method, &path, &uuid::Uuid::now_v7().to_string()),
            body,
        )
        .await;
        let status = response.status();
        let problem = response.json::<Value>().await.unwrap();
        observed.push((path.clone(), status, problem["code"].clone()));
        expected.push((
            path,
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("validation.failed"),
        ));
    }
    assert_eq!(observed, expected);
    for body in [
        json!({"title":""}),
        json!({"title":"  "}),
        json!({"title":"x".repeat(201)}),
        json!({"title":"\u{4e2d}".repeat(201)}),
    ] {
        let error = assert_problem(
            request(&server, &agent, Method::POST, &tasks_path(), body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert!(!error["errors"].as_array().unwrap().is_empty());
    }
    for body in [
        json!({}),
        json!({"title":null}),
        json!({"title":"Valid","parent":null}),
        json!({"title":"Valid","planned":false}),
    ] {
        assert_problem(
            request(&server, &agent, Method::POST, &tasks_path(), body).await,
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        )
        .await;
    }
    assert_eq!(
        list_page(&server, &person, &tasks_path(), &[]).await["items"],
        json!([])
    );
    let title = "\u{4e2d}".repeat(200);
    let task = create(&server, &agent, SPACE, &title).await;
    assert_eq!(task["key"], task_key(1));
    assert_eq!(read(&server, &person, &task_key(1)).await["title"], title);
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one Viewer change checks task cleanup, request withdrawal and write refusals"
)]
async fn create_task_fails_when_person_is_viewer() {
    let (server, person, _) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let task = create(&server, &agent, SPACE, "Bob task").await;
    let (_, bob_key) = idempotency::replay(
        &server,
        &agent,
        (Method::POST, &tasks_path()),
        (json!({"title":"Planned key"}), None),
        StatusCode::CREATED,
    )
    .await;
    let pending = call_tool(&server, &agent, "propose_knowledge", json!({"task_id":task["task_id"],"action":"create","path":"viewer-work","summary":"Review","content":"Body","rationale":"Review the guide"})).await;
    space_member(&server, &person, Method::PATCH, "viewer").await;
    assert_problem(
        idempotency::send(
            &server,
            &agent,
            (Method::POST, &tasks_path(), &bob_key),
            json!({"title":"Denied"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let original = read(&server, &person, &task_key(1)).await;
    assert_eq!(original["state"], "canceled");
    assert_eq!(original["state_reason"], "bob became a Viewer of Team");
    assert!(original["holder_id"].is_null());
    let withdrawn = request(
        &server,
        &person,
        Method::GET,
        &format!(
            "{}/requests/{}",
            namespace_space_path(SPACE),
            pending["id"].as_str().unwrap()
        ),
        Value::Null,
    )
    .await;
    assert_eq!(withdrawn.status(), StatusCode::OK);
    let withdrawn = withdrawn.json::<Value>().await.unwrap();
    assert_eq!(withdrawn["status"], "withdrawn");
    assert_eq!(withdrawn["cause"], "sponsor_role_changed");
    assert_eq!(withdrawn["reason"], "bob became a Viewer of Team");

    for response in [
        request(
            &server,
            &agent,
            Method::POST,
            &tasks_path(),
            json!({"title":"Forbidden"}),
        )
        .await,
        checkpoint_request(
            &server,
            &agent,
            SPACE,
            task["task_id"].as_str().unwrap(),
            "Forbidden",
        )
        .await,
    ] {
        assert_problem(response, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
    }
    assert_eq!(read(&server, &bob, &task_key(1)).await, original);
    assert_eq!(outline(&server, &bob, &task_key(1)).await, json!([]));
    server.stop().await;
}

#[tokio::test]
async fn add_checkpoint_fails_when_task_id_does_not_exist() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Original").await;
    create_space(&server, &person, "Other").await;
    let id = task["task_id"].as_str().unwrap();
    let mut expected = None;
    for (space, id) in [
        (SPACE, "unknown"),
        ("other", id),
        (SPACE, &id.to_uppercase()),
    ] {
        let error = assert_problem(
            checkpoint_request(&server, &agent, space, id, "Forbidden").await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
        if let Some(expected) = &expected {
            assert_eq!(&error, expected);
        } else {
            expected = Some(error);
        }
    }
    assert_eq!(outline(&server, &person, &task_key(1)).await, json!([]));
    server.stop().await;
}

#[tokio::test]
async fn add_checkpoint_fails_when_task_belongs_to_another_party() {
    let (server, person, agent) = setup().await;
    let bob = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    let task = create(&server, &agent, SPACE, "Alice task").await;
    let id = task["task_id"].as_str().unwrap();

    space_member(&server, &person, Method::POST, "contributor").await;
    join_agent_in_space(&server, &bob, &bob_agent, server.space_id(), "Bob agent").await;
    for role in ["contributor", "admin"] {
        space_member(&server, &person, Method::PATCH, role).await;
        let refused = assert_problem(
            request(
                &server,
                &bob_agent,
                Method::POST,
                &format!("{}/{id}/checkpoints", tasks_path()),
                json!({"headline":"Forbidden","body":"x".repeat(20_001)}),
            )
            .await,
            StatusCode::CONFLICT,
            "task.not_holder",
        )
        .await;
        assert!(refused["detail"].as_str().unwrap().contains("T-1"));
    }

    space_member(&server, &person, Method::DELETE, "").await;
    create_space(&server, &bob, "Bob only").await;
    assert_problem(
        checkpoint_request(&server, &bob_agent, "bob-only", id, "Forbidden").await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let missing = assert_problem(
        checkpoint_request(&server, &bob_agent, SPACE, "unknown", "Forbidden").await,
        StatusCode::FORBIDDEN,
        "space.sponsor_removed",
    )
    .await;
    assert_eq!(
        assert_problem(
            checkpoint_request(&server, &bob_agent, SPACE, id, "Forbidden").await,
            StatusCode::FORBIDDEN,
            "space.sponsor_removed"
        )
        .await,
        missing
    );
    assert_eq!(outline(&server, &person, &task_key(1)).await, json!([]));
    server.stop().await;
}

#[tokio::test]
async fn add_checkpoint_refuses_takeover_by_another_agent_of_same_person() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Shared party").await;
    let second = authorize_for(&server, &person, "Other agent").await;
    let author_id = named_agent_id(&server, &second).await;
    assert_problem(
        checkpoint_request(
            &server,
            &second,
            SPACE,
            task["task_id"].as_str().unwrap(),
            "Before claim",
        )
        .await,
        StatusCode::CONFLICT,
        "task.not_holder",
    )
    .await;
    assert_eq!(outline(&server, &person, &task_key(1)).await, json!([]));
    let claimed = request(
        &server,
        &second,
        Method::POST,
        &format!(
            "{}/{}/claim",
            tasks_path(),
            task["task_id"].as_str().unwrap()
        ),
        json!({}),
    )
    .await;
    let refused = assert_problem(claimed, StatusCode::CONFLICT, "task.held").await;
    assert!(
        refused["detail"]
            .as_str()
            .unwrap()
            .contains("Research agent since")
    );
    let checkpoint = append(&server, &agent, &task, "Continuing").await;
    assert_ne!(checkpoint["checkpoint"]["agent"]["id"], author_id);
    assert_eq!(
        read(&server, &person, &task_key(1)).await["agent_name"],
        "Research agent"
    );
    assert_eq!(
        outline(&server, &second, &task_key(1)).await,
        json!([checkpoint["checkpoint"]])
    );
    server.stop().await;
}

#[tokio::test]
async fn add_checkpoint_fails_when_person_was_removed_from_space() {
    let (server, person, _) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let task = create(&server, &agent, SPACE, "Bob task").await;
    space_member(&server, &person, Method::DELETE, "").await;
    assert_problem(
        checkpoint_request(&server, &agent, SPACE, "unknown", "Forbidden").await,
        StatusCode::FORBIDDEN,
        "space.sponsor_removed",
    )
    .await;
    let missing = assert_problem(
        checkpoint_request(&server, &agent, SPACE, "unknown", "Forbidden").await,
        StatusCode::FORBIDDEN,
        "agent.no_space",
    )
    .await;
    assert_eq!(
        assert_problem(
            checkpoint_request(
                &server,
                &agent,
                SPACE,
                task["task_id"].as_str().unwrap(),
                "Forbidden"
            )
            .await,
            StatusCode::FORBIDDEN,
            "agent.no_space"
        )
        .await,
        missing
    );
    for (caller, status, code) in [
        (&bob, StatusCode::NOT_FOUND, "not_found.generic"),
        (&agent, StatusCode::FORBIDDEN, "agent.no_space"),
    ] {
        let refusal = assert_problem(
            request(
                &server,
                caller,
                Method::GET,
                &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
                Value::Null,
            )
            .await,
            status,
            code,
        )
        .await;
        if caller == &agent {
            assert_eq!(refusal, missing);
        }
    }
    assert_eq!(read(&server, &person, &task_key(1)).await["person"], "bob");
    assert_eq!(outline(&server, &person, &task_key(1)).await, json!([]));
    server.stop().await;
}

#[tokio::test]
async fn read_task_returns_outline_page_when_requested() {
    let (server, person, agent) = setup().await;
    let author_id = named_agent_id(&server, &agent).await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "viewer").await;
    let other = authorize_for(&server, &bob, "Bob agent").await;
    let task = create(&server, &agent, SPACE, "Paged Outline").await;
    let outline_path = format!("{}/{}/outline", tasks_path(), task_key(1));
    let since = assert_initial_outline(&server, &bob, &agent, &outline_path, &task).await;
    let mut expected = Vec::new();
    for number in 0..5 {
        let content = format!("Checkpoint {number}");
        let checkpoint = append(&server, &agent, &task, &content).await;
        assert_eq!(checkpoint["checkpoint"]["agent"]["id"], author_id);
        expected.push(checkpoint["checkpoint"].clone());
    }
    read_checkpoint_pages(&server, &bob, &task_key(1), &expected).await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    let read = list_page(&server, &other, &path, &[("include_outline", "true")]).await;
    let newest: Vec<_> = expected.iter().rev().collect();
    assert_eq!(read["outline"], json!({"items":newest,"omitted":0}));
    assert_task_history_reads(&server, (&bob, &other), &path, &expected).await;
    assert!(
        expected
            .windows(2)
            .all(|pair| pair[0]["at"].as_str() < pair[1]["at"].as_str())
    );
    assert_typed_outline(&server, &bob, &outline_path, &expected).await;
    assert_checkpoint_cursors(&server, (&person, &bob, &agent), &expected).await;
    let sponsor_id =
        call_tool(&server, &agent, "list_spaces", json!({})).await["items"][0]["caller_person_id"]
            .clone();
    let paged = list_page(
        &server,
        &person,
        &format!("{}/{}", tasks_path(), task_key(1)),
        &[("include_outline", "true"), ("limit", "2")],
    )
    .await;
    assert_eq!(paged["person_id"], sponsor_id);
    assert_eq!(paged["checkpoint_count"], 5);
    assert_eq!(paged["outline"]["items"].as_array().unwrap().len(), 2);
    assert_outline_changes(
        &server,
        (&bob, &person, &agent),
        (&task, &outline_path),
        &since,
        &expected,
    )
    .await;
    server.stop().await;
}

async fn assert_task_history_reads(
    server: &Server,
    (bob, other): (&Value, &Value),
    path: &str,
    expected: &[Value],
) {
    for (tokens, includes) in [
        (bob, "`include_outline` or `include_results`"),
        (other, "`include_results`"),
    ] {
        assert_eq!(
            walk(server, tokens, &format!("{path}/history"), "2", 5).await,
            expected
        );
        let refused = assert_problem(
            list_response(path, server, tokens, &[("cursor", "invalid")]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        let detail = format!("Send a cursor with {includes}.");
        assert_eq!(refused["errors"][0]["detail"], detail);
    }
}

async fn assert_outline_changes(
    server: &Server,
    (bob, person, agent): (&Value, &Value, &Value),
    (task, path): (&Value, &str),
    since: &str,
    expected: &[Value],
) {
    let last = &expected.last().unwrap()["id"];
    wait_for_outline_changes(server, bob, (path, since), "the last checkpoint", |page| {
        outline_has_object(page, last)
    })
    .await;
    let first = list_page(server, bob, path, &[("since", since), ("limit", "2")]).await;
    let cursor = first["next_cursor"].as_str().unwrap();
    assert!(first["header"].get("waits").is_none());
    assert!(first["header"].get("files").is_none());
    assert_eq!(first["chapters"][0]["state"], "closed");
    let checkpoint = append(server, agent, task, "Checkpoint after the first page").await;
    let revision = first["revision"].as_str().unwrap();
    let later = wait_for_outline_changes(
        server,
        bob,
        (path, revision),
        "the later checkpoint",
        |page| outline_has_object(page, &checkpoint["checkpoint"]["id"]),
    )
    .await;
    let tail = list_page(server, bob, path, &[("since", since), ("cursor", cursor)]).await;
    assert_eq!(tail["revision"], first["revision"]);
    let items = first["objects"]
        .as_array()
        .unwrap()
        .iter()
        .chain(tail["objects"].as_array().unwrap())
        .map(|row| row["record"].clone())
        .collect::<Vec<_>>();
    assert_eq!(items, expected);
    assert_eq!(
        later["objects"][0]["record"]["headline"],
        "Checkpoint after the first page"
    );
    for (reader, query) in [
        (person, vec![("since", since)]),
        (bob, vec![("since", "")]),
        (bob, vec![("since", since), ("since", since)]),
        (bob, vec![("since", since), ("chapter", "1")]),
    ] {
        assert_outline_reset(server, reader, path, &query).await;
    }
}

pub(crate) async fn assert_outline_reset(
    server: &Server,
    reader: &Value,
    path: &str,
    query: &[(&str, &str)],
) {
    check_outline_reset(list_response(path, server, reader, query).await).await;
}

pub(crate) async fn assert_outline_reset_after_write(
    server: &Server,
    reader: &Value,
    path: &str,
    since: &str,
) {
    let response = wait_for_outline("the outline reset", async || {
        let response = list_response(path, server, reader, &[("since", since)]).await;
        (response.status() != StatusCode::OK).then_some(response)
    })
    .await;
    check_outline_reset(response).await;
}

async fn check_outline_reset(response: reqwest::Response) {
    let reset = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        reset["errors"],
        json!([{"field":"since", "code":"invalid", "detail":"Read the outline again."}])
    );
    assert!(reset.get("objects").is_none());
}

/// Reads the outline once every event written so far is visible, so its revision covers them all.
pub(crate) async fn read_settled_outline(server: &Server, reader: &Value, path: &str) -> Value {
    let db = server.open_database().await;
    let newest = Query::select()
        .columns(["xid", "seq"])
        .from("event")
        .order_by("xid", Order::Desc)
        .order_by("seq", Order::Desc)
        .limit(1)
        .to_owned();
    let row = db.query_one(&newest).await.unwrap().unwrap();
    let written = Position {
        xid: row.try_get_by_index(0).unwrap(),
        seq: row.try_get_by_index(1).unwrap(),
    };
    wait_for_outline("every written event", async || {
        (head_position(&db).await.unwrap() >= written).then_some(())
    })
    .await;
    list_page(server, reader, path, &[]).await
}

pub(crate) async fn wait_for_outline_changes(
    server: &Server,
    reader: &Value,
    (path, since): (&str, &str),
    expected: &str,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    wait_for_outline(expected, async || {
        let page = list_page(server, reader, path, &[("since", since)]).await;
        ready(&page).then_some(page)
    })
    .await
}

async fn wait_for_outline<T>(expected: &str, read: impl AsyncFn() -> Option<T>) -> T {
    // An earlier PostgreSQL transaction can hold back the committed prefix after the write returns.
    let result = timeout(Duration::from_secs(60), async {
        loop {
            if let Some(value) = read().await {
                return value;
            }
            yield_now().await;
        }
    })
    .await;
    assert!(
        result.is_ok(),
        "Timed out waiting for {expected} in the committed outline"
    );
    result.unwrap()
}

pub(crate) fn outline_has_object(page: &Value, id: &Value) -> bool {
    outline_objects(page).iter().any(|row| row["id"] == *id)
}

pub(crate) fn outline_objects(page: &Value) -> &[Value] {
    page["objects"].as_array().unwrap()
}

pub(crate) fn outline_files<'a>(
    pages: impl IntoIterator<Item = &'a Value>,
) -> BTreeMap<&'a str, &'a Value> {
    pages
        .into_iter()
        .flat_map(outline_objects)
        .filter(|row| row["kind"] == "file")
        .map(|row| (row["id"].as_str().unwrap(), row))
        .collect()
}

async fn assert_initial_outline(
    server: &Server,
    bob: &Value,
    agent: &Value,
    outline_path: &str,
    task: &Value,
) -> String {
    let before = read_settled_outline(server, bob, outline_path).await;
    assert_eq!(before["kind"], "task");
    assert_eq!(before["task_id"], task["task_id"]);
    assert_eq!(before["key"], task["key"]);
    assert_eq!(before["header"]["latest_chapter"], 1);
    assert_eq!(before["chapters"][0]["headline"], "Starting");
    let child = plan(server, agent, task, "Check delivery").await;
    let child_path = format!(
        "{}/{}/outline",
        tasks_path(),
        child["key"].as_str().unwrap()
    );
    let planned = list_page(server, bob, &child_path, &[]).await;
    assert_eq!(planned["header"]["summary"]["state"], "planned");
    assert!(planned["header"]["latest_chapter"].is_null());
    assert_eq!(planned["chapters"], json!([]));
    let saved = wait_for_outline_changes(
        server,
        bob,
        (outline_path, before["revision"].as_str().unwrap()),
        "the planned child",
        |page| {
            outline_objects(page)
                .iter()
                .any(|row| row["kind"] == "child" && row["record"]["task_id"] == child["task_id"])
        },
    )
    .await;
    let since = saved["revision"].as_str().unwrap();
    let unchanged = list_page(server, bob, outline_path, &[("since", since)]).await;
    assert!(unchanged.get("header").is_none());
    assert_eq!(unchanged["chapters"], json!([]));
    assert_eq!(unchanged["objects"], json!([]));
    assert!(unchanged["next_cursor"].is_null());
    since.to_owned()
}

async fn assert_typed_outline(server: &Server, tokens: &Value, path: &str, checkpoints: &[Value]) {
    let outline = list_page(server, tokens, path, &[]).await;
    assert_eq!(outline["header"]["latest_chapter"], 6);
    let chapters = outline["chapters"].as_array().unwrap();
    assert_eq!(chapters.len(), 6);
    for (heading, checkpoint) in chapters.iter().skip(1).zip(checkpoints) {
        assert_eq!(heading["headline"], checkpoint["headline"]);
        assert_eq!(heading["at"], checkpoint["at"]);
    }
    assert_eq!(chapters[0]["state"], "closed");
    assert_eq!(chapters[0]["closed_at"], checkpoints[0]["at"]);
    assert_eq!(chapters[5]["state"], "live");
    assert_eq!(outline["objects"][0]["kind"], "child");
    assert!(outline.get("items").is_none());

    let first = list_page(server, tokens, path, &[("chapter", "2"), ("limit", "1")]).await;
    assert!(first.get("header").is_none());
    assert_eq!(first["chapters"], json!([chapters[1]]));
    assert_eq!(first["objects"], json!([]));
    let cursor = first["next_cursor"].as_str().unwrap();
    let tail = list_page(
        server,
        tokens,
        path,
        &[("chapter", "2"), ("cursor", cursor)],
    )
    .await;
    assert_eq!(tail["revision"], first["revision"]);
    assert_eq!(
        tail["objects"],
        json!([{
            "id":checkpoints[0]["id"], "at":checkpoints[0]["at"], "chapter":2,
            "kind":"checkpoint", "record":checkpoints[0]
        }])
    );
    assert!(tail["next_cursor"].is_null());

    for (field, query) in [
        ("chapter", vec![("chapter", "7")]),
        ("order", vec![("order", " "), ("order", "oldest")]),
        ("limit", vec![("limit", "0")]),
        ("cursor", vec![("cursor", cursor)]),
    ] {
        let refused = assert_problem(
            list_response(path, server, tokens, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(refused["errors"][0]["field"], field);
    }
}

#[tokio::test]
async fn read_task_fails_when_task_is_in_another_space() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Original").await;
    create_space(&server, &person, "Other").await;
    let mut expected = None;
    for path in [
        format!("{}/tasks/{}", namespace_space_path("other"), task_key(1)),
        format!("{}/{}", tasks_path(), task_key(999)),
        format!("{}/T-01", tasks_path()),
    ] {
        for suffix in [
            "",
            "/outline",
            "/outline?chapter=0&order=bad&cursor=invalid",
            "/outline?since=&since=invalid",
            "/history",
            "/history?limit=0&limit=1&cursor=invalid",
        ] {
            let error = assert_problem(
                request(
                    &server,
                    &person,
                    Method::GET,
                    &format!("{path}{suffix}"),
                    Value::Null,
                )
                .await,
                StatusCode::NOT_FOUND,
                "not_found.generic",
            )
            .await;
            if let Some(expected) = &expected {
                assert_eq!(&error, expected);
            } else {
                expected = Some(error);
            }
        }
    }
    assert_task_tenant_boundary(&server, &person, &task, &expected.unwrap()).await;
    assert_eq!(
        read(&server, &person, &task_key(1)).await["task_id"],
        task["task_id"]
    );
    server.stop().await;
}

#[tokio::test]
async fn list_namespace_tasks_returns_own_active_tasks_across_readable_spaces() {
    let (server, person, reader) = setup().await;
    let path = namespace_path("/tasks");
    assert_eq!(
        list_page(&server, &person, &path, &[]).await,
        json!({"items":[], "next_cursor":null})
    );
    create_space(&server, &person, "Other").await;
    let worker = authorize_for(&server, &person, "Worker").await;
    let oldest = create(&server, &worker, SPACE, "Older work").await;
    let waiting = plan(&server, &worker, &oldest, "Waiting work").await;
    call_tool(
        &server,
        &worker,
        "claim_task",
        json!({"task_id":waiting["task_id"]}),
    )
    .await;
    call_tool(
        &server,
        &worker,
        "ask_question", json!({"space_id":server.space_id(),"task_id":waiting["task_id"],"to":call_tool(&server, &worker, "list_spaces", json!({})).await["items"][0]["caller_person_id"],"question":"Review?","wait":true}),
    )
    .await;
    sleep(Duration::from_millis(2)).await;
    create(&server, &worker, "other", "Other work").await;
    let bob = namespace_task_exclusions(&server, &person, &worker).await;
    sleep(Duration::from_millis(2)).await;
    append(&server, &worker, &oldest, "Latest activity across spaces").await;
    let expected = namespace_task_items(&server, &person).await;
    assert_eq!(expected.len(), 3);
    assert!(expected.windows(2).all(|pair|
        pair[0]["last_activity_at"].as_str() > pair[1]["last_activity_at"].as_str()));
    assert_eq!(expected[0]["task_id"], oldest["task_id"]);
    assert_eq!(
        expected[0]["latest_checkpoint"]["headline"],
        "Latest activity across spaces"
    );
    assert_eq!(
        list_page(&server, &person, &path, &[]).await["items"],
        json!(expected)
    );
    let visible = list_page(&server, &reader, &path, &[]).await;
    let shared: Vec<_> = expected
        .iter()
        .filter(|task| task["space"]["slug"] == SPACE)
        .collect();
    assert_eq!(visible["items"], json!(shared));
    assert!(
        shared
            .iter()
            .any(|task| task["task_id"] == waiting["task_id"]
                && task["parent"] == json!({"task_id":oldest["task_id"],"key":oldest["key"]}))
    );
    assert_namespace_task_pages(&server, &person, &worker, &bob, &expected).await;
    assert_namespace_task_spaceless(&server, &person, &reader).await;
    server.stop().await;
}

async fn namespace_task_exclusions(server: &Server, person: &Value, worker: &Value) -> Value {
    let ended = create(server, worker, SPACE, "Ended work").await;
    plan(server, worker, &ended, "Planned work").await;
    abandon(server, &ended).await;
    let canceled = request(
        server,
        person,
        Method::POST,
        &format!(
            "{}/{}/cancel",
            tasks_path(),
            ended["task_id"].as_str().unwrap()
        ),
        json!({"reason":"No longer needed", "confirm":true}),
    )
    .await;
    assert_eq!(canceled.status(), StatusCode::OK);
    let bob = login(server, "bob").await;
    space_member(server, person, Method::POST, "contributor").await;
    let other = authorize_for(server, &bob, "Bob worker").await;
    create(server, &other, SPACE, "Bob work").await;
    let renamed = request(
        server,
        person,
        Method::PATCH,
        &namespace_space_path("other"),
        json!({"slug":"elsewhere","name":"Elsewhere"}),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    bob
}

async fn namespace_task_items(server: &Server, person: &Value) -> Vec<Value> {
    let mut expected = Vec::new();
    for slug in [SPACE, "elsewhere"] {
        let space = list_page(server, person, &namespace_space_path(slug), &[]).await;
        let page = list_page(
            server,
            person,
            &format!("{}/tasks", namespace_space_path(slug)),
            &[("own", "true")],
        )
        .await;
        for task in page["items"].as_array().unwrap() {
            let mut item = task.clone();
            assert!(item.get("id").is_none());
            assert!(item["task_id"].is_string());
            let summary = item.as_object_mut().unwrap();
            summary.remove("group");
            summary.remove("state_changed_at");
            item["space"] = active_task_space(&space);
            expected.push(item);
        }
    }
    expected.sort_by(|a, b| {
        b["last_activity_at"]
            .as_str()
            .cmp(&a["last_activity_at"].as_str())
    });
    expected
}

async fn assert_namespace_task_pages(
    server: &Server,
    person: &Value,
    worker: &Value,
    bob: &Value,
    expected: &[Value],
) {
    let path = namespace_path("/tasks");
    let first = list_page(server, person, &path, &[("limit", "2")]).await;
    assert_eq!(first["items"], json!(&expected[..2]));
    let cursor = first["next_cursor"].as_str().unwrap();
    create(server, worker, SPACE, "New work between pages").await;
    let last = list_page(server, person, &path, &[("limit", "2"), ("cursor", cursor)]).await;
    assert_eq!(last["items"], json!(&expected[2..]));
    assert!(last["next_cursor"].is_null());
    assert_eq!(walk(server, person, &path, "2", 4).await.len(), 4);
    let per_space = list_page(
        server,
        person,
        &tasks_path(),
        &[("limit", "1"), ("group", "working")],
    )
    .await;
    for (tokens, invalid) in [
        (bob, cursor),
        (person, per_space["next_cursor"].as_str().unwrap()),
        (person, "invalid"),
    ] {
        let error = assert_problem(
            list_response(&path, server, tokens, &[("cursor", invalid)]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(error["errors"][0]["field"], "cursor");
        assert_eq!(error["errors"][0]["code"], "invalid");
    }
    assert_invalid_cursor_times(server, person, &path, cursor, |millis| {
        (i128::from(millis) * 1_000).to_string()
    })
    .await;
}

async fn assert_namespace_task_spaceless(server: &Server, person: &Value, reader: &Value) {
    let id = named_agent_id(server, reader).await;
    let removed = request(
        server,
        person,
        Method::DELETE,
        &format!("{}/agents/{id}", namespace_space_path(SPACE)),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    assert_problem(
        list_response(&namespace_path("/tasks"), server, reader, &[]).await,
        StatusCode::FORBIDDEN,
        "agent.disconnected",
    )
    .await;
    assert_problem(
        list_response(&namespace_path("/tasks"), server, reader, &[]).await,
        StatusCode::FORBIDDEN,
        "agent.no_space",
    )
    .await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn assert_keyed_task_writes(
    server: &Server,
    person: &Value,
    agent: &Value,
    space: &str,
    parent: &Value,
) {
    let collection = format!("{}/tasks", namespace_space_path(space));
    let (task, key) = idempotency::replay(
        server,
        agent,
        (Method::POST, &collection),
        (
            json!({"title":"Keyed planned", "parent":parent["task_id"]}),
            Some(json!({"title":"Keyed planned", "parent":"00000000000000000000000000"})),
        ),
        StatusCode::CREATED,
    )
    .await;
    let identity = json!({"task_id":parent["task_id"],"key":parent["key"]});
    assert_eq!(task["parent"], identity);
    let read = read(server, person, task["key"].as_str().unwrap()).await;
    assert_eq!(read["parent"], identity);
    assert_eq!(read["state"], "planned");
    assert!(read["holder"].is_null());
    assert_eq!(read["planner_agent_name"], "Research agent");
    let body = json!({"title":"Keyed planned", "parent":parent["task_id"]});
    assert_eq!(
        request(
            server,
            agent,
            Method::POST,
            &format!(
                "{collection}/{}/finish",
                parent["task_id"].as_str().unwrap()
            ),
            json!({"state":"done","result":{"headline":"Parent done"}}),
        )
        .await
        .status(),
        StatusCode::OK
    );
    let fresh = uuid::Uuid::now_v7().to_string();
    let refusal = idempotency::send(
        server,
        agent,
        (Method::POST, &collection, &fresh),
        body.clone(),
    )
    .await;
    assert_problem(refusal, StatusCode::CONFLICT, "task.state_invalid").await;
    assert_eq!(
        idempotency::send(server, agent, (Method::POST, &collection, &key), body)
            .await
            .json::<Value>()
            .await
            .unwrap(),
        task
    );
    let path = format!("{collection}/{}", task["task_id"].as_str().unwrap());
    idempotency::replay(
        server,
        agent,
        (Method::POST, &format!("{path}/claim")),
        (Value::Null, None),
        StatusCode::OK,
    )
    .await;
    idempotency::replay(
        server,
        agent,
        (Method::PATCH, &path),
        (
            json!({"title":"Edited keyed"}),
            Some(json!({"title":"Different"})),
        ),
        StatusCode::OK,
    )
    .await;
    idempotency::replay(
        server,
        agent,
        (Method::POST, &format!("{path}/checkpoints")),
        (
            json!({"headline":"password=secret12", "steps":{"of":3,"done":1}}),
            Some(json!({"headline":"Different"})),
        ),
        StatusCode::CREATED,
    )
    .await;
    let (finished, _) = idempotency::replay(
        server,
        agent,
        (Method::POST, &format!("{path}/finish")),
        (
            json!({"state":"done", "result":{"headline":"password=secret12","next":"Done step"}}),
            Some(json!({"state":"done", "result":{"headline":"Different"}})),
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        finished["removed"],
        json!([format!(
            "1 secret removed from {}'s result; rotate it.",
            task["key"].as_str().unwrap()
        )])
    );
    assert_eq!(
        finished["result"],
        json!({
            "headline":"password=[secret removed by Lorebay]",
            "deliverables":[],
            "decisions":[],
            "verified":[],
            "open":[],
            "next":"Done step",
            "confidence":null,
            "empty_sections":["deliverables","decisions","verified","open","confidence"]
        })
    );
    let with_results = list_page(server, agent, &path, &[("include_results", "true")]).await;
    assert_eq!(
        with_results["results"]["items"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        with_results["results"]["items"][0]["result"],
        finished["result"]
    );
    let (started, _) = idempotency::replay(
        server,
        agent,
        (Method::POST, &collection),
        (
            json!({"title":"Keyed working"}),
            Some(json!({"title":"Other"})),
        ),
        StatusCode::CREATED,
    )
    .await;
    let (canceled, _) = idempotency::replay(
        server,
        agent,
        (
            Method::POST,
            &format!(
                "{collection}/{}/cancel",
                started["task_id"].as_str().unwrap()
            ),
        ),
        (
            json!({
                "reason": {
                    "code": "duplicate",
                    "words": "Covered earlier",
                    "of": task["key"]
                },
                "side_effects": "Left branch open"
            }),
            Some(json!({
                "reason": {
                    "code": "duplicate",
                    "words": "Different",
                    "of": task["key"]
                },
                "side_effects": "Left branch open"
            })),
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(canceled["cancel_reason"]["words"], "Covered earlier");
    assert_eq!(
        canceled["cancel_reason"]["of"],
        json!({"task_id": task["task_id"], "key": task["key"]})
    );
    assert_eq!(canceled["side_effects"], "Left branch open");
    let read_canceled = list_page(
        server,
        person,
        &format!("{collection}/{}", started["key"].as_str().unwrap()),
        &[],
    )
    .await;
    assert_eq!(read_canceled["cancel_reason"], canceled["cancel_reason"]);
    assert_eq!(read_canceled["side_effects"], "Left branch open");
    let free = uuid::Uuid::now_v7().to_string();
    assert_problem(
        idempotency::send(
            server,
            agent,
            (Method::POST, &collection, &free),
            json!({"title":""}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        idempotency::send(
            server,
            agent,
            (Method::POST, &collection, &free),
            json!({"title":"After validation refusal"})
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    space_member(server, person, Method::POST, "contributor").await;
    let bob = login(server, "bob").await;
    let writer = authorize_for(server, &bob, "Viewer boundary worker").await;
    let task = create(server, &writer, space, "Boundary task").await;
    let path = format!(
        "{collection}/{}/checkpoints",
        task["task_id"].as_str().unwrap()
    );
    let (_, key) = idempotency::replay(
        server,
        &writer,
        (Method::POST, &path),
        (json!({"headline":"Before demotion"}), None),
        StatusCode::CREATED,
    )
    .await;
    space_member(server, person, Method::PATCH, "viewer").await;
    assert_problem(
        idempotency::send(
            server,
            &writer,
            (Method::POST, &path, &key),
            json!({"headline":"Before demotion"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
}
