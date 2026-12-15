use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, agent_path, assert_problem, authorize_for, call as call_tool, create_space,
    done_result, list_page, list_response, login, millis, request, task_key,
};
use crate::helpers::{join_agent_in_space, named_agent_id};

use super::helpers::{SPACE, append, create, read, setup, space_member, tasks_path};

#[tokio::test]
async fn list_tasks_returns_only_matching_tasks_when_filtered_by_person_agent_and_status() {
    let (server, person, agent) = setup().await;
    let shared = authorize_for(&server, &person, "Shared").await;
    let shared_id = named_agent_id(&server, &shared).await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let bob_shared = authorize_for(&server, &bob, "Shared").await;
    let bob_other = authorize_for(&server, &bob, "Other").await;
    for (tokens, title) in [
        (&agent, "Alice research"),
        (&shared, "Alice shared"),
        (&bob_shared, "Bob shared"),
        (&bob_other, "Bob other"),
        (&shared, "Alice ended"),
    ] {
        create(&server, tokens, SPACE, title).await;
    }
    end_task(&server, &person, 5).await;
    create_space(&server, &person, "Other space").await;
    join_agent_in_space(&server, &person, &shared, "other-space", "Shared").await;
    create(&server, &shared, "other-space", "Outside list").await;
    for tokens in [&person, &agent] {
        for (query, expected) in [
            (vec![("person", "alice")], vec![2, 1, 5]),
            (vec![("agent", shared_id.as_str())], vec![2, 5]),
            (
                vec![("person", "alice"), ("agent", shared_id.as_str())],
                vec![2, 5],
            ),
            (
                vec![
                    ("person", "alice"),
                    ("agent", shared_id.as_str()),
                    ("state", "working"),
                ],
                vec![2],
            ),
            (vec![("state", "canceled")], vec![5]),
            (vec![("person", "missing")], vec![]),
            (vec![("agent", "missing")], vec![]),
        ] {
            assert_keys(&server, tokens, &query, &expected).await;
        }
    }
    let page = list_page(
        &server,
        &person,
        &tasks_path(),
        &[("person", "alice"), ("group", "working"), ("limit", "1")],
    )
    .await;
    assert_eq!(keys(&page), [task_key(2)]);
    let cursor = page["next_cursor"].as_str().unwrap();
    assert_keys(
        &server,
        &person,
        &[("person", "alice"), ("cursor", cursor)],
        &[1],
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn list_tasks_returns_persons_tasks_when_person_was_removed_from_space() {
    let (server, person, agent) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let other = authorize_for(&server, &bob, "Bob agent").await;
    create(&server, &other, SPACE, "Historical task").await;
    create(&server, &agent, SPACE, "Alice task").await;
    space_member(&server, &person, Method::DELETE, "").await;
    assert_keys(&server, &agent, &[("person", "bob")], &[1]).await;
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    let person = server.tokens().await;
    assert_keys(&server, &person, &[("person", "bob")], &[1]).await;
    let page = list_page(&server, &person, &tasks_path(), &[("person", "bob")]).await;
    assert_eq!(page["items"][0]["person"], "bob");
    assert_eq!(page["items"][0]["agent_name"], "Bob agent");
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario includes request-backed Waiting setup and the existing task workflow"
)]
async fn list_tasks_returns_callers_working_and_waiting_tasks() {
    let (server, person, agent) = setup().await;
    let second = authorize_for(&server, &person, "Second").await;
    let second_id = named_agent_id(&server, &second).await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let other = authorize_for(&server, &bob, "Bob agent").await;
    let first = create(&server, &agent, SPACE, "Alice current").await;
    let task = create(&server, &second, SPACE, "Alice second").await;
    create(&server, &agent, SPACE, "Alice ended").await;
    create(&server, &other, SPACE, "Bob current").await;
    end_task(&server, &person, 3).await;
    let spaces = call_tool(&server, &agent, "list_spaces", json!({})).await;
    let to = &spaces["items"][0]["caller_person_id"];
    call_tool(&server, &agent, "ask_question", json!({"space_id":server.space_id(),"task_id":first["task_id"],"to":to,"question":"Review?","wait":true})).await;
    let own = [("own", "true")];
    for (tokens, expected, sibling_match) in [
        (&person, &[1, 2][..], &[2][..]),
        (&agent, &[1], &[]),
        (&second, &[2], &[2]),
    ] {
        assert_keys(&server, tokens, &own, expected).await;
        assert_keys(
            &server,
            tokens,
            &[
                ("own", "true"),
                ("agent", second_id.as_str()),
                ("keyword", "SECOND"),
            ],
            sibling_match,
        )
        .await;
    }
    let sibling_filter = [own[0], ("agent", second_id.as_str())];
    assert_keys(&server, &agent, &sibling_filter, &[]).await;
    for filter in [("person", "bob"), ("state", "canceled")] {
        assert_keys(&server, &agent, &[own[0], filter], &[]).await;
    }
    for tokens in [&bob, &other] {
        assert_keys(&server, tokens, &own, &[4]).await;
    }
    append(&server, &second, &task, "Found and continued").await;
    append(&server, &second, &task, "Still working").await;
    assert_keys(&server, &agent, &own, &[1]).await;
    assert_keys(&server, &second, &own, &[2]).await;
    space_member(&server, &person, Method::PATCH, "viewer").await;
    assert_keys(&server, &other, &own, &[]).await;
    assert_eq!(
        read(&server, &person, &task_key(4)).await["state"],
        "canceled"
    );
    assert_unfiltered(&server, &agent).await;
    space_member(&server, &person, Method::PATCH, "contributor").await;
    let other_task = create(&server, &other, SPACE, "Another person waits first").await;
    let other_spaces = call_tool(&server, &other, "list_spaces", json!({})).await;
    call_tool(&server, &other, "ask_question", json!({"space_id":server.space_id(),"task_id":other_task["task_id"],"to":other_spaces["items"][0]["caller_person_id"],"question":"Review?","wait":true})).await;
    let latest = create(&server, &agent, SPACE, "Reader waits last").await;
    call_tool(&server, &agent, "ask_question", json!({"space_id":server.space_id(),"task_id":latest["task_id"],"to":to,"question":"Review?","wait":true})).await;
    let page = list_page(
        &server,
        &person,
        &tasks_path(),
        &[("group", "waiting_on_people")],
    )
    .await;
    let waiting = page["items"].as_array().unwrap();
    assert!(
        waiting
            .iter()
            .position(|row| row["task_id"] == latest["task_id"])
            .unwrap()
            < waiting
                .iter()
                .position(|row| row["task_id"] == other_task["task_id"])
                .unwrap()
    );
    assert_eq!(
        read(&server, &person, latest["key"].as_str().unwrap()).await["waiting_requests"][0]["waits_on"]
            ["id"],
        *to
    );

    server.stop().await;
}

async fn assert_unfiltered(server: &Server, agent: &Value) {
    let unfiltered = list_page(server, agent, &tasks_path(), &[]).await;
    assert_eq!(keys(&unfiltered), [1, 2, 4, 3].map(task_key));
    assert!(unfiltered["next_cursor"].is_null());
    assert_eq!(
        unfiltered["groups"],
        json!([
            {"group":"waiting_on_people","count":1,"next_cursor":null},
            {"group":"failed_or_quiet","count":0,"next_cursor":null},
            {"group":"working","count":1,"next_cursor":null},
            {"group":"planned","count":0,"next_cursor":null},
            {"group":"done","count":0,"next_cursor":null},
            {"group":"canceled","count":2,"next_cursor":null}
        ])
    );
    let filtered = list_page(server, agent, &tasks_path(), &[("own", "false")]).await;
    assert_eq!(filtered, unfiltered);
}

#[tokio::test]
async fn list_tasks_matches_keyword_in_title_literally() {
    let (server, person, agent) = setup().await;
    for title in [
        "Plan a_b 50% c\\d \u{4e2d}\u{6587} \u{00c9}",
        "Plan axb 500 cd",
        "Words in another order",
    ] {
        create(&server, &agent, SPACE, title).await;
    }
    for keyword in [
        "a_b",
        "50%",
        "c\\d",
        "\u{4e2d}\u{6587}",
        "PLAN A_B",
        "a_b 50%",
        "\u{00c9}",
    ] {
        assert_keys(&server, &agent, &[("keyword", keyword)], &[1]).await;
    }
    for keyword in ["Plan 50%", "another Words", "\u{00e9}", "' OR 1=1 --"] {
        assert_keys(&server, &person, &[("keyword", keyword)], &[]).await;
    }
    let maximum = "\u{4e2d}".repeat(200);
    create(&server, &agent, SPACE, &maximum).await;
    assert_keys(&server, &person, &[("keyword", &maximum)], &[4]).await;
    let space = create(&server, &agent, SPACE, "a b").await;
    let underscore = create(&server, &agent, SPACE, "a_b").await;
    assert_ne!(space["key"], underscore["key"]);
    assert_keys(&server, &person, &[("keyword", "a_b")], &[6, 1]).await;
    server.stop().await;
}

#[tokio::test]
async fn list_tasks_matches_keyword_in_result() {
    let (server, person, agent) = setup().await;
    let agent_id = named_agent_id(&server, &agent).await;
    create(&server, &agent, SPACE, "Searchable title").await;
    let result_task = create(&server, &agent, SPACE, "Findings").await;
    let decoy = create(&server, &agent, SPACE, "Other work").await;
    change(
        &server,
        &agent,
        &result_task,
        json!({"result":"# Searchable result\na_b 50% c\\d \u{4e2d}\u{6587} \u{00c9}"}),
    )
    .await;
    change(&server, &agent, &decoy, json!({"result":"axb 500 cd"})).await;
    for tokens in [&person, &agent] {
        assert_keys(&server, tokens, &[("keyword", "SEARCHABLE")], &[2, 1]).await;
        for keyword in [
            "a_b",
            "50%",
            "c\\d",
            "\u{4e2d}\u{6587}",
            "A_B",
            "a_b 50%",
            "\u{00c9}",
        ] {
            assert_keys(&server, tokens, &[("keyword", keyword)], &[2]).await;
        }
        for keyword in ["a_b c\\d", "\u{00e9}"] {
            assert_keys(&server, tokens, &[("keyword", keyword)], &[]).await;
        }
    }
    assert_keys(
        &server,
        &agent,
        &[
            ("person", "alice"),
            ("agent", agent_id.as_str()),
            ("state", "working"),
            ("keyword", "50%"),
        ],
        &[2],
    )
    .await;
    replace_search_result(&server, &person, &agent, &result_task).await;
    server.stop().await;
}

#[tokio::test]
async fn list_tasks_filters_disconnected_agent_tasks_by_stable_identity() {
    let (server, person, _) = setup().await;
    let first = authorize_for(&server, &person, "Shared").await;
    let shared_id = named_agent_id(&server, &first).await;
    create(&server, &first, SPACE, "Before revocation").await;
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{}/disconnect", agent_path(&shared_id)),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_keys(&server, &person, &[("agent", shared_id.as_str())], &[1]).await;
    let second = authorize_for(&server, &person, "Shared").await;
    create(&server, &second, SPACE, "After revocation").await;
    assert_keys(
        &server,
        &second,
        &[("person", "alice"), ("agent", shared_id.as_str())],
        &[2, 1],
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn list_tasks_fails_when_group_or_cursor_is_invalid() {
    let (server, person, agent) = setup().await;
    let agent_id = named_agent_id(&server, &agent).await;
    for _ in 0..3 {
        create(&server, &agent, SPACE, "Matching task").await;
    }
    let filters = [
        ("own", "true"),
        ("person", "alice"),
        ("agent", agent_id.as_str()),
        ("state", "working"),
        ("keyword", "Matching"),
    ];
    let mut query = filters.to_vec();
    query.push(("limit", "1"));
    let page = list_page(&server, &person, &tasks_path(), &query).await;
    let cursor = page["groups"][2]["next_cursor"].as_str().unwrap();
    assert_query_error(&server, &person, &[("group", "nope")], "group").await;
    for (field, value) in [
        ("own", "false"),
        ("person", "bob"),
        ("agent", "Other"),
        ("state", "canceled"),
        ("keyword", "task"),
    ] {
        for replacement in [None, Some(value)] {
            let mut changed: Vec<_> = filters
                .iter()
                .copied()
                .filter(|(name, _)| *name != field)
                .collect();
            if let Some(value) = replacement {
                changed.push((field, value));
            }
            changed.push(("cursor", cursor));
            assert_query_error(&server, &person, &changed, "cursor").await;
        }
    }
    query.pop();
    query.reverse();
    query.push(("cursor", cursor));
    assert_keys(&server, &person, &query, &[2, 1]).await;
    assert_own_cursors(&server, &person).await;
    server.stop().await;
}

async fn assert_own_cursors(server: &Server, person: &Value) {
    let page = list_page(
        server,
        person,
        &tasks_path(),
        &[("own", "true"), ("limit", "1")],
    )
    .await;
    let cursor = page["groups"][2]["next_cursor"].as_str().unwrap();
    assert_query_error(server, person, &[("cursor", cursor)], "cursor").await;
    assert_keys(
        server,
        person,
        &[("own", "true"), ("cursor", cursor)],
        &[2, 1],
    )
    .await;
    let page = list_page(server, person, &tasks_path(), &[("limit", "1")]).await;
    let cursor = page["groups"][2]["next_cursor"].as_str().unwrap();
    assert_query_error(
        server,
        person,
        &[("own", "true"), ("cursor", cursor)],
        "cursor",
    )
    .await;
    assert_query_error(
        server,
        person,
        &[("group", "done"), ("cursor", cursor)],
        "cursor",
    )
    .await;
}

#[tokio::test]
async fn list_tasks_fails_when_status_is_unknown() {
    let (server, person, agent) = setup().await;
    create(&server, &agent, SPACE, "Unchanged").await;
    for (query, field) in [
        (vec![("state", "unknown")], "state"),
        (vec![("keyword", "")], "keyword"),
        (vec![("keyword", "  ")], "keyword"),
        (vec![("own_open", "")], "own_open"),
        (vec![("own_open", ""), ("limit", "0")], "own_open"),
        (vec![("own_open", "true"), ("own", "true")], "own_open"),
        (vec![("own_open", "false"), ("own", "false")], "own_open"),
    ] {
        assert_query_error(&server, &person, &query, field).await;
    }
    for keyword in ["x".repeat(201), "\u{4e2d}".repeat(201)] {
        assert_query_error(&server, &agent, &[("keyword", &keyword)], "keyword").await;
    }
    for own in ["true", "false"] {
        for filter in [
            ("person", "alice"),
            ("agent", "unknown"),
            ("state", "working"),
        ] {
            let query = [("own", own), ("claimable", "true"), filter];
            assert_query_error(&server, &person, &query, "claimable").await;
        }
    }
    assert_keys(&server, &person, &[], &[1]).await;
    server.stop().await;
}

async fn assert_keys(server: &Server, tokens: &Value, query: &[(&str, &str)], expected: &[u32]) {
    let page = list_page(server, tokens, &tasks_path(), query).await;
    let expected: Vec<String> = expected.iter().map(task_key).collect();
    assert_eq!(keys(&page), expected);
    assert!(page["next_cursor"].is_null());
    if let Some(groups) = page.get("groups") {
        let groups = groups.as_array().unwrap();
        assert!(
            groups
                .iter()
                .all(|group| group.get("next_cursor") == Some(&Value::Null))
        );
    }
}

async fn assert_query_error(server: &Server, tokens: &Value, query: &[(&str, &str)], field: &str) {
    let error = assert_problem(
        list_response(&tasks_path(), server, tokens, query).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let detail = match field {
        "own_open" => "Use `own` instead of `own_open`.",
        "claimable" => "Claimable tasks cannot be combined with person, agent or state.",
        _ => {
            assert_eq!(error["errors"][0]["field"], field);
            return;
        }
    };
    assert_eq!(
        error["errors"][0],
        json!({"field":field,"code":"invalid","detail":detail})
    );
}

async fn change(server: &Server, tokens: &Value, task: &Value, changes: Value) -> Value {
    let response = request(
        server,
        tokens,
        Method::PATCH,
        &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
        changes,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let changed = done_result(response.json::<Value>().await.unwrap());
    assert_eq!(
        read(server, tokens, task["key"].as_str().unwrap()).await,
        changed
    );
    changed
}

async fn end_task(server: &Server, tokens: &Value, number: i64) {
    let task = read(server, tokens, &task_key(number)).await;
    let response = request(
        server,
        tokens,
        Method::POST,
        &format!(
            "{}/{}/cancel",
            tasks_path(),
            task["task_id"].as_str().unwrap()
        ),
        json!({"reason":"Fixture complete"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let ended = done_result(response.json::<Value>().await.unwrap());
    assert_eq!(read(server, tokens, &task_key(number)).await, ended);
    assert_eq!(ended["state"], "canceled");
    assert!(millis(&ended["ended_at"]).as_i64().unwrap() > 0);
}

fn keys(page: &Value) -> Vec<&str> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["key"].as_str().unwrap())
        .collect()
}

async fn replace_search_result(server: &Server, person: &Value, agent: &Value, task: &Value) {
    change(
        server,
        agent,
        task,
        json!({"result":"Replacement", "result_version":1}),
    )
    .await;
    assert_keys(server, person, &[("keyword", "a_b")], &[]).await;
    assert_keys(server, person, &[("keyword", "replacement")], &[2]).await;
    change(
        server,
        agent,
        task,
        json!({"result":"", "result_version":2}),
    )
    .await;
    assert_keys(server, person, &[("keyword", "replacement")], &[]).await;
    assert_keys(server, person, &[("keyword", "searchable")], &[1]).await;
}
