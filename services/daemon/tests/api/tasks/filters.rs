use chrono::{TimeDelta, Utc};
use lorebay_core::decode_task_id;
use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, Query};
use serde_json::{Value, json};

use crate::helpers::named_agent_id;
use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, agent_path, api, assert_problem, authorize_for,
    create_password_session_ok, done_result, list_page, list_response, login, request, task_key,
};

use super::helpers::{SPACE, create, read, setup, space_member, tasks_path};
use crate::space_members::person_id;

#[tokio::test]
async fn list_tasks_returns_persons_tasks_when_person_was_removed_from_space() {
    let (server, person, agent) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let other = authorize_for(&server, &bob, "Bob agent").await;
    create(&server, &other, SPACE, "Historical task").await;
    create(&server, &agent, SPACE, "Alice task").await;
    let bob_id = person_id(&server, &person, "bob").await;
    space_member(&server, &person, Method::DELETE, "").await;
    assert_keys(&server, &agent, &[("person", "bob")], &[1]).await;
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    let person = server.tokens().await;
    assert_keys(&server, &person, &[("person", "bob")], &[1]).await;
    let by_id = [("person", bob_id.as_str().unwrap())];
    assert_keys(&server, &person, &by_id, &[1]).await;
    let page = list_page(&server, &person, &tasks_path(), &[("person", "bob")]).await;
    assert_eq!(page["items"][0]["person"], "bob");
    assert_eq!(page["items"][0]["person_id"], bob_id);
    assert_eq!(page["items"][0]["agent_name"], "bob's Bob agent");
    let path = format!("{}/{}", tasks_path(), task_key(1));
    let task = list_response(&path, &server, &person, &[]).await;
    let text = task.text().await.unwrap();
    assert_eq!(text.matches("\"person_id\"").count(), 1);
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let path = api(&format!("/namespaces/{TEST_USERNAME}"));
    let personal = server
        .internal(Method::GET, &path, "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    let personal: Value = personal.json().await.unwrap();
    // The caller's own person in another tenant.
    let foreign = personal["person_id"].as_str().unwrap();
    assert_keys(&server, &person, &[("person", foreign)], &[]).await;
    server.stop().await;
}

#[tokio::test]
async fn list_tasks_matches_keyword_by_task_key_case_insensitively() {
    let (server, person, agent) = setup().await;
    create(&server, &agent, SPACE, "First task").await;
    let second = create(&server, &agent, SPACE, "Second task").await;
    change(
        &server,
        &agent,
        &second,
        json!({"result":{"headline":"Follow up on T-10"}}),
    )
    .await;
    let finished = create(&server, &agent, SPACE, "Finished task").await;
    let finish = request(
        &server,
        &agent,
        Method::POST,
        &format!(
            "{}/{}/finish",
            tasks_path(),
            finished["task_id"].as_str().unwrap()
        ),
        json!({"state":"done","result":{"headline":"Wrapped up"}}),
    )
    .await;
    assert_eq!(finish.status(), StatusCode::OK);
    // Backdate past the 7-day Done window so key search proves it bypasses that window.
    let db = server.open_database().await;
    let id = decode_task_id(finished["task_id"].as_str().unwrap()).unwrap();
    let old = (Utc::now() - TimeDelta::days(8)).fixed_offset();
    {
        use sea_orm::sea_query::ExprTrait;
        db.execute(
            &Query::update()
                .table(Alias::new("space_task"))
                .value(Alias::new("state_changed_at"), old)
                .and_where(Expr::col(Alias::new("random_id")).eq(id))
                .to_owned(),
        )
        .await
        .unwrap();
    }
    db.close().await.unwrap();

    assert_keys(&server, &person, &[("keyword", "T-1")], &[1, 2]).await;
    assert_keys(&server, &person, &[("keyword", "t-1")], &[1, 2]).await;
    assert_keys(&server, &person, &[("keyword", "t-3")], &[3]).await;
    assert_keys(&server, &person, &[("keyword", "t-99")], &[]).await;
    server.stop().await;
}

#[tokio::test]
async fn list_tasks_pages_past_exact_key_match() {
    let (server, person, agent) = setup().await;
    create(&server, &agent, SPACE, "First task").await;
    let second = create(&server, &agent, SPACE, "Second task").await;
    change(
        &server,
        &agent,
        &second,
        json!({"result":{"headline":"Follow up on T-10"}}),
    )
    .await;

    let first_page = list_page(
        &server,
        &person,
        &tasks_path(),
        &[("keyword", "T-1"), ("limit", "1")],
    )
    .await;
    assert_eq!(keys(&first_page), vec!["T-1"]);
    let cursor = first_page["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|group| group["next_cursor"].as_str())
        .unwrap();
    assert_keys(
        &server,
        &person,
        &[("keyword", "T-1"), ("cursor", cursor)],
        &[2],
    )
    .await;
    server.stop().await;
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
    ] {
        assert_keys(&server, &agent, &[("keyword", keyword)], &[1]).await;
    }
    // "é" folds to "e", which "Words in another order" also holds.
    for keyword in ["\u{00c9}", "\u{00e9}"] {
        assert_keys(&server, &agent, &[("keyword", keyword)], &[3, 1]).await;
    }
    for keyword in ["Plan 50%", "another Words", "' OR 1=1 --"] {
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
        json!({"result":{"headline":"Searchable result","decisions":[{"choice":"a_b 50% c\\d \u{4e2d}\u{6587} \u{00c9}"}]}}),
    )
    .await;
    change(
        &server,
        &agent,
        &decoy,
        json!({"result":{"next":"axb 500 cd"}}),
    )
    .await;
    for tokens in [&person, &agent] {
        assert_keys(&server, tokens, &[("keyword", "SEARCHABLE")], &[2, 1]).await;
        for keyword in ["a_b", "50%", "c\\d", "\u{4e2d}\u{6587}", "A_B", "a_b 50%"] {
            assert_keys(&server, tokens, &[("keyword", keyword)], &[2]).await;
        }
        assert_keys(&server, tokens, &[("keyword", "a_b c\\d")], &[]).await;
        // "é" folds to "e", which every task holds in a searched field.
        for keyword in ["\u{00c9}", "\u{00e9}"] {
            assert_keys(&server, tokens, &[("keyword", keyword)], &[3, 2, 1]).await;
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
    let cursor = page["groups"][4]["next_cursor"].as_str().unwrap();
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
    let cursor = page["groups"][4]["next_cursor"].as_str().unwrap();
    assert_query_error(server, person, &[("cursor", cursor)], "cursor").await;
    assert_keys(
        server,
        person,
        &[("own", "true"), ("cursor", cursor)],
        &[2, 1],
    )
    .await;
    let page = list_page(server, person, &tasks_path(), &[("limit", "1")]).await;
    let cursor = page["groups"][4]["next_cursor"].as_str().unwrap();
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
        json!({"result":{"headline":"Replacement"}}),
    )
    .await;
    assert_keys(server, person, &[("keyword", "a_b")], &[]).await;
    assert_keys(server, person, &[("keyword", "replacement")], &[2]).await;
    change(
        server,
        agent,
        task,
        json!({"result":{"next":"Cleared headline"}}),
    )
    .await;
    assert_keys(server, person, &[("keyword", "replacement")], &[]).await;
    assert_keys(server, person, &[("keyword", "searchable")], &[1]).await;
}
