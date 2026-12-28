use chrono::{TimeDelta, Utc};
use lorebay_core::decode_task_id;
use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, Query};
use serde_json::{Value, json};

use crate::helpers::named_agent_id;
use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, api, authorize_for, create_password_session_ok, done_result,
    list_page, list_response, login, request, task_key,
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
