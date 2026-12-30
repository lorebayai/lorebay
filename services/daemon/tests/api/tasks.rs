use crate::helpers as api_helpers;
use crate::idempotency;
use std::collections::BTreeMap;
use std::time::Duration;

use lorebay_core::{Position, head_position};
use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Order, Query};
use serde_json::{Value, json};
use tokio::task::yield_now;
use tokio::time::timeout;

use api_helpers::join_agent_in_space;
use api_helpers::named_agent_id;
use api_helpers::{
    Server, assert_problem, authorize_for, call as call_tool, create_space, list_page,
    list_response, login, millis, namespace_path, namespace_space_path, request, task_key,
    without_marks,
};

use helpers::*;

pub(crate) mod helpers;

mod ask_sponsor;
mod attribution;
mod change;
mod filing;
mod filters;
mod offers;
mod passages;
mod planned;
mod results;
mod text_lengths;
mod verdict_relays;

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
    let agent_task = read(&server, &agent, &task_key(1)).await;
    assert_eq!(task["offering"], "by_agent");
    assert!(agent_task.get("offering").is_none());
    assert_eq!(agent_task, without_reader_hints(task.clone()));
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
    let original =
        viewer_departure_readback(&server, &person, pending["id"].as_str().unwrap()).await;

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
    let mut bob_expected = original.clone();
    bob_expected["agent_name"] = json!("Bob agent");
    assert_eq!(
        without_reader_hints(read(&server, &bob, &task_key(1)).await),
        without_reader_hints(bob_expected)
    );
    assert_eq!(outline(&server, &bob, &task_key(1)).await, json!([]));
    server.stop().await;
}

async fn viewer_departure_readback(server: &Server, person: &Value, request_id: &str) -> Value {
    let original = read(server, person, &task_key(1)).await;
    assert_eq!(original["state"], "canceled");
    assert_eq!(original["state_reason"], "bob became a Viewer of Team");
    assert_eq!(original["state_reason_code"], "work_end.became_viewer");
    assert_eq!(
        original["state_reason_values"],
        json!({"name":"bob", "space":"Team"})
    );
    assert!(original["holder_id"].is_null());
    let withdrawn = request(
        server,
        person,
        Method::GET,
        &format!("{}/requests/{request_id}", namespace_space_path(SPACE)),
        Value::Null,
    )
    .await;
    assert_eq!(withdrawn.status(), StatusCode::OK);
    let withdrawn = withdrawn.json::<Value>().await.unwrap();
    assert_eq!(withdrawn["status"], "withdrawn");
    assert_eq!(withdrawn["cause"], "sponsor_role_changed");
    assert_eq!(withdrawn["reason"], "bob became a Viewer of Team");
    assert_eq!(withdrawn["reason_code"], "work_end.became_viewer");
    assert_eq!(
        withdrawn["reason_values"],
        json!({"name":"bob", "space":"Team"})
    );

    original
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
async fn read_task_returns_outline_page_when_requested() {
    let (server, person, agent) = setup().await;
    space_member(&server, &person, Method::POST, "viewer").await;
    let viewer = login(&server, "bob").await;
    let task = create(&server, &agent, SPACE, "Paged outline").await;
    let key = task["key"].as_str().unwrap();
    let outline = format!("{}/{key}/outline", tasks_path());
    let saved = read_settled_outline(&server, &viewer, &outline).await;
    let since = saved["revision"].as_str().unwrap();
    let mut checkpoints = Vec::new();
    for title in ["Check deployment", "Check service logs", "Check readback"] {
        let checkpoint = append(&server, &agent, &task, title).await;
        checkpoints.push(checkpoint["checkpoint"].clone());
    }
    assert_checkpoint_cursors(&server, (&person, &viewer, &agent), &checkpoints).await;
    let last = &checkpoints.last().unwrap()["id"];
    wait_for_outline_changes(
        &server,
        &viewer,
        (&outline, since),
        "the last checkpoint",
        |page| outline_has_object(page, last),
    )
    .await;
    let first = list_page(
        &server,
        &viewer,
        &outline,
        &[("since", since), ("limit", "2")],
    )
    .await;
    let cursor = first["next_cursor"].as_str().unwrap();
    let newer = append(&server, &agent, &task, "Check the next release").await;
    wait_for_outline_changes(
        &server,
        &viewer,
        (&outline, since),
        "the later checkpoint",
        |page| outline_has_object(page, &newer["checkpoint"]["id"]),
    )
    .await;
    let tail = list_page(
        &server,
        &viewer,
        &outline,
        &[("since", since), ("cursor", cursor)],
    )
    .await;
    assert_eq!(tail["revision"], first["revision"]);
    let records = outline_objects(&first)
        .iter()
        .chain(outline_objects(&tail))
        .map(|row| without_marks(row["record"].clone()))
        .collect::<Vec<_>>();
    let history = checkpoints.into_iter().map(|mut row| {
        row["agent"]["name"] = json!("alice's Research agent");
        without_marks(row)
    });
    assert_eq!(records, history.collect::<Vec<_>>());
    assert_outline_caller_binding(&server, &person, &viewer, &outline, since).await;
    server.stop().await;
}

async fn assert_outline_caller_binding(
    server: &Server,
    person: &Value,
    viewer: &Value,
    outline: &str,
    since: &str,
) {
    assert_outline_reset(server, person, outline, &[("since", since)]).await;
    let viewer_page = list_page(server, viewer, outline, &[("limit", "2")]).await;
    let viewer_cursor = viewer_page["next_cursor"].as_str().unwrap();
    let problem = assert_problem(
        list_response(outline, server, person, &[("cursor", viewer_cursor)]).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "cursor");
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
            "/outline?text=bad",
            "/outline?text=true&part=0",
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
    let agent = authorize_for(&server, &person, "Worker").await;
    create_space(&server, &person, "Other").await;
    join_agent_in_space(&server, &person, &agent, "other", "Worker").await;
    let team_task = create(&server, &agent, SPACE, "Team work").await;
    let other_task = create(&server, &agent, "other", "Other work").await;

    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let bob_agent = authorize_for(&server, &bob, "Bob worker").await;
    create(&server, &bob_agent, SPACE, "Bob work").await;

    let page = list_page(&server, &person, &namespace_path("/tasks"), &[]).await;
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for task in [&team_task, &other_task] {
        assert!(items.iter().any(|item| item["task_id"] == task["task_id"]));
    }
    let visible = list_page(&server, &reader, &namespace_path("/tasks"), &[]).await;
    let visible = visible["items"].as_array().unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0]["task_id"], team_task["task_id"]);
    server.stop().await;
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
    let identity =
        json!({"task_id":parent["task_id"],"key":parent["key"],"short_link":parent["short_link"]});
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
        json!({"task_id": task["task_id"], "key": task["key"], "short_link": task["short_link"]})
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

#[tokio::test]
async fn suggest_task_web_reaches_next_mcp_call_and_shows_pickup() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Choose rollout order").await;
    let before = read(&server, &person, "T-1").await;
    assert_eq!(before["suggestions"], json!([]));
    let path = format!("{}/T-1/suggestions", tasks_path());
    let sent = request(
        &server,
        &person,
        Method::POST,
        &path,
        json!({"words":"Start with one region", "on":[{"record":"T-1"}]}),
    )
    .await;
    assert_eq!(sent.status(), StatusCode::CREATED);
    let sent = sent.json::<Value>().await.unwrap();
    assert_eq!(sent["outcome"], "done");
    assert_eq!(sent["receipts"][0]["kind"], "sent");
    let token = sent["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let linked = request(
        &server,
        &person,
        Method::GET,
        &namespace_path(&format!("/links/{token}")),
        Value::Null,
    )
    .await;
    assert_eq!(linked.status(), StatusCode::OK);
    let linked = linked.json::<Value>().await.unwrap();
    assert_eq!(linked["id"], sent["id"]);
    assert_eq!(linked["target"]["key"], "T-1");
    let next = call_tool(
        &server,
        &agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    let arrived = next["arrived"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "suggestion")
        .unwrap();
    assert_eq!(arrived["key"], sent["key"]);
    assert!(
        arrived["words"]
            .as_str()
            .unwrap()
            .contains("Start with one region")
    );
    let picked = read(&server, &person, "T-1").await;
    assert_eq!(picked["suggestions"][0]["receipts"][1]["kind"], "picked_up");
    assert_checkpoint_and_address(&server, &person, &agent, &task, &sent).await;
    server.stop().await;
}

async fn assert_checkpoint_and_address(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    sent: &Value,
) {
    let checkpoint = call_tool(
        server,
        agent,
        "add_checkpoint",
        json!({"task_id":task["task_id"], "headline":"Started with one region"}),
    )
    .await;
    assert!(
        checkpoint["next"]
            .as_str()
            .unwrap()
            .contains(sent["key"].as_str().unwrap()),
        "{checkpoint}"
    );
    let addressed = call_tool(
        server,
        agent,
        "address_suggestion",
        json!({"suggestion_id":sent["id"], "by":checkpoint["checkpoint"]["id"]}),
    )
    .await;
    assert_eq!(addressed["outcome"], "done");
    assert_eq!(addressed["receipts"][2]["kind"], "addressed");
    assert_eq!(
        addressed["receipts"][2]["by"]["id"],
        checkpoint["checkpoint"]["id"]
    );
    let after = read(server, person, "T-1").await;
    assert_eq!(after["suggestions"][0]["receipts"][2]["kind"], "addressed");
}
