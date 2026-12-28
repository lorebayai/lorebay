use crate::comments::{add as add_comment, server_with_comments};
use crate::helpers as api_helpers;
use crate::helpers::done_result;
use crate::idempotency;
use crate::requests::person_requests::helpers as request_helpers;
use crate::tasks::helpers as task_helpers;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{Duration, sleep, timeout};
use uuid::Uuid;

use crate::exports::browser_request;
use api_helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem, authorize_for,
    call_error, create_password_session_for, create_space, grant_org_admin, knowledge_key, list,
    list_page, list_response, login, namespace_path, namespace_space_path, request, two_people,
    walk,
};
use task_helpers::space_member;

use helpers::*;

mod health;
pub(crate) mod helpers;
mod identification;

#[tokio::test]
async fn rule_knowledge_keeps_marked_versions_and_releases_capacity() {
    let server = Server::configured(|config| config["audit"] = json!(true)).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let first = create(&server, &owner, "guides/rule", "First", &"界".repeat(8000)).await;
    let path = resource(&knowledge_path(), "guides/rule");
    change(&server, &owner, &path, json!({"content":"界".repeat(7000)})).await;
    let marked = mark(&server, &owner, &path, true).await;
    assert_eq!(marked["version"], 3);
    assert_eq!(marked["rules_before"]["share"], 0);
    assert_eq!(
        marked["rules_after"],
        json!({"count":1,"share":70,"line":"1 Rule · 70% of the Rules limit · set by Lorebay"})
    );
    assert_eq!(
        marked["rule_notice"],
        "Agents read this in full at the start of every session in Team."
    );
    assert_eq!(
        marked["effect"],
        "every agent reads this at session start · Rules limit 0% → 70%"
    );
    assert_eq!(read(&server, &owner, &format!("{path}?r=1")).await, first);
    let second = create(&server, &owner, "Second", "Second", &"x".repeat(3000)).await;
    let second_path = by_key(second["key"].as_str().unwrap());
    assert_eq!(
        mark(&server, &owner, &second_path, true).await["rules_after"]["share"],
        100
    );
    assert_eq!(
        mark(&server, &owner, &second_path, true).await["version"],
        2
    );
    assert_rules_limit(&server, &owner, &path).await;
    assert_rule_pages(&server, &owner, &marked, &second).await;
    let unmarked = mark(&server, &owner, &second_path, false).await;
    assert_eq!(unmarked["rules_after"]["share"], 70);
    assert_eq!(unmarked["content"], second["content"]);
    let historical = read(&server, &owner, &format!("{second_path}?r=2")).await;
    assert_eq!(historical["rule"], true);
    assert!(historical.get("rule_notice").is_none());
    assert_eq!(read(&server, &owner, &second_path).await["rule"], false);
    let remaining = list_page(&server, &owner, &resource(&knowledge_path(), "rules"), &[]).await;
    assert_eq!(remaining["usage"]["count"], 1);
    assert_eq!(remaining["usage"]["share"], 70);
    assert_eq!(remaining["items"].as_array().unwrap().len(), 1);
    assert_rule_audit(&server, &owner).await;
    server.stop().await;
}

async fn assert_rule_pages(server: &Server, owner: &Value, first: &Value, second: &Value) {
    let path = resource(&knowledge_path(), "rules");
    let page = list_page(server, owner, &path, &[("limit", "1")]).await;
    assert_eq!(
        page["usage"],
        json!({"count":2,"share":100,"line":"2 Rules · 100% of the Rules limit · set by Lorebay"})
    );
    assert_eq!(
        page["notice"],
        "Agents read these first. Lorebay can't force an agent to follow them."
    );
    assert_eq!(
        page["items"],
        json!([{"id":first["id"],"key":first["key"],"short_link":first["short_link"],"path":first["path"],"name":first["name"],"share":70}])
    );
    let cursor = page["next_cursor"].as_str().unwrap();
    let next = list_page(server, owner, &path, &[("limit", "1"), ("cursor", cursor)]).await;
    assert_eq!(
        next["items"],
        json!([{"id":second["id"],"key":second["key"],"short_link":second["short_link"],"path":second["path"],"name":second["name"],"share":30}])
    );
    assert_eq!(next["usage"], page["usage"]);
    assert_eq!(next["notice"], page["notice"]);
    assert!(next["next_cursor"].is_null());
    for (target, query) in [
        (path.as_str(), vec![("limit", "0")]),
        (path.as_str(), vec![("limit", "101")]),
        (path.as_str(), vec![("cursor", "invalid")]),
        (knowledge_path().as_str(), vec![("cursor", cursor)]),
    ] {
        assert_problem(
            list_response(target, server, owner, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}

async fn assert_rule_audit(server: &Server, owner: &Value) {
    grant_org_admin(server, owner, "alice").await;
    let audit = timeout(TEST_TIMEOUT, async {
        loop {
            let page = list_page(
                server,
                owner,
                "/v1/namespaces/team/audit-events",
                &[("kind", "knowledge.rule_changed")],
            )
            .await;
            if page["items"].as_array().unwrap().len() >= 3 {
                break page;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(audit["items"].as_array().unwrap().len(), 3);
    let mut keys = audit["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["kind"].as_str().unwrap())
        .collect::<Vec<_>>();
    keys.dedup();
    assert_eq!(keys, ["knowledge.rule_changed"]);
}

async fn assert_rules_limit(server: &Server, owner: &Value, path: &str) {
    let extra = create(server, owner, "Extra", "Extra", &"x".repeat(10_001)).await;
    let extra_path = by_key(extra["key"].as_str().unwrap());
    for (target, method, input, needed) in [
        (
            resource(&extra_path, "rule"),
            Method::POST,
            json!({"version":1,"rule":true}),
            101,
        ),
        (
            path.to_owned(),
            Method::PATCH,
            json!({"version":3,"content":"界".repeat(8000)}),
            80,
        ),
        (
            resource(path, "restore"),
            Method::POST,
            json!({"version":3,"from":1}),
            80,
        ),
    ] {
        let problem = assert_problem(
            request(server, owner, method, &target, input).await,
            StatusCode::CONFLICT,
            "knowledge.rules_limit_reached",
        )
        .await;
        assert_eq!(problem["exit_code"], 1);
        assert_eq!(problem["title"], "Rules limit reached");
        let left = if needed == 101 { 0 } else { 70 };
        assert_eq!(
            problem["detail"],
            format!("This Rule needs {needed}% of the Rules limit; {left}% is left.")
        );
        assert_eq!(read(server, owner, path).await["version"], 3);
    }
}

#[tokio::test]
async fn list_knowledge_versions_returns_every_version_with_who_applied_it() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    space_member(&server, &owner, Method::PATCH, "admin").await;
    let bob = login(&server, "bob").await;
    let first = seed(&server, &owner, "Guide").await;
    assert_eq!(first["path"], "Guide");
    let second = change(
        &server,
        &bob,
        &by_key(&knowledge_key(1)),
        json!({"summary":"Updated"}),
    )
    .await;
    let third = delete(&server, &owner, &by_key(&knowledge_key(1))).await;
    seed(&server, &owner, "Other").await;
    let path = resource(&by_key(&knowledge_key(1)), "history");
    let expected = vec![
        version_metadata(&third),
        version_metadata(&second),
        version_metadata(&first),
    ];
    for size in ["1", "2", "100"] {
        assert_eq!(walk(&server, &owner, &path, size, 3).await, expected);
    }
    let page = list_page(&server, &owner, &path, &[("limit", "1")]).await;
    let cursor = page["next_cursor"].as_str().unwrap();
    for (caller, other) in [
        (&owner, resource(&by_key(&knowledge_key(2)), "history")),
        (&bob, path.clone()),
    ] {
        assert_problem(
            list_response(&other, &server, caller, &[("cursor", cursor)]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    for query in [
        vec![("cursor", "invalid")],
        vec![("limit", "0")],
        vec![("limit", "101")],
    ] {
        assert_problem(
            list_response(&path, &server, &owner, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}

#[tokio::test]
async fn list_knowledge_versions_succeeds_when_caller_is_viewer() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "viewer").await;
    let bob = login(&server, "bob").await;
    let first = seed(&server, &owner, "Guide").await;
    let agent = authorize_for(&server, &bob, "Reader").await;
    assert_eq!(
        list(
            &server,
            &agent,
            &resource(&by_key(&knowledge_key(1)), "history")
        )
        .await,
        json!([version_metadata(&first)])
    );
    let deleted = delete(&server, &owner, &by_key(&knowledge_key(1))).await;
    assert_eq!(first["state"], "in_force");
    assert_eq!(deleted["state"], "removed");
    assert_eq!(deleted["kind"], "deletion");
    assert_eq!(
        list(
            &server,
            &bob,
            &resource(&by_key(&knowledge_key(1)), "history")
        )
        .await,
        json!([version_metadata(&deleted), version_metadata(&first)])
    );
    let mut expected_first = first;
    expected_first["state"] = json!("removed");
    expected_first["short_link"] = Value::Null;
    expected_first["removed"] = deleted["removed"].clone();
    assert_eq!(
        read(&server, &bob, &format!("{}?r=1", by_key(&knowledge_key(1)))).await,
        expected_first
    );
    create_space(&server, &owner, "Private").await;
    for caller in [&bob, &agent] {
        assert_history_target_error(
            &server,
            caller,
            &format!(
                "{}/knowledge/{}",
                namespace_space_path("private"),
                knowledge_key(1)
            ),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
}

#[tokio::test]
async fn list_knowledge_versions_allows_agent_but_keeps_past_versions_person_only() {
    let (server, owner) = setup().await;
    let first = seed(&server, &owner, "Guide").await;
    let agent = authorize_for(&server, &owner, "Reader").await;
    let sibling = authorize_for(&server, &owner, "Sibling").await;
    let target = by_key(&knowledge_key(1));
    let second = change(&server, &owner, &target, json!({"summary":"Updated"})).await;
    let history = resource(&target, "history");
    let expected = vec![version_metadata(&second), version_metadata(&first)];
    assert_eq!(walk(&server, &agent, &history, "1", 2).await, expected);
    let page = list_page(&server, &agent, &history, &[("limit", "1")]).await;
    for caller in [&owner, &sibling] {
        assert_problem(
            list_response(
                &history,
                &server,
                caller,
                &[("cursor", page["next_cursor"].as_str().unwrap())],
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    assert_eq!(read(&server, &agent, &target).await, second);
    assert_eq!(walk(&server, &agent, &history, "1", 2).await, expected);
    assert_request_history_audiences(&server, &owner, &agent).await;
    assert_agent_history_refusals(&server, &owner, &agent, &target).await;
    server.stop().await;
}

async fn assert_request_history_audiences(server: &Server, person: &Value, agent: &Value) {
    let proposals = ["From request", "Still waiting"].map(|name| {
        let mut proposal = request_helpers::creation(name);
        proposal["rationale"] = json!("Improve the guide");
        proposal
    });
    let response = request(
        server,
        agent,
        Method::POST,
        &format!("{}/propose", knowledge_path()),
        json!({"proposals": proposals}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let submitted = response.json::<Value>().await.unwrap();
    let parent = &submitted["requests"][0];
    let key = parent["key"].as_str().unwrap();
    request_helpers::approve(server, person, key).await;
    assert_eq!(
        request_helpers::read(server, person, key).await["status"],
        "pending"
    );
    let path = resource(
        &by_key(parent["proposals"][0]["target"]["key"].as_str().unwrap()),
        "history",
    );
    let client = server.register_client("Shared reader").await;
    let bot = api_helpers::authorize_for_client_with(
        server,
        &client,
        person,
        api_helpers::REDIRECT_URI,
        Some(true),
    )
    .await;
    for (caller, expected) in [
        (person, json!(key)),
        (agent, json!(key)),
        (&bot.tokens, Value::Null),
    ] {
        let history = list(server, caller, &path).await;
        assert_eq!(history.as_array().unwrap().len(), 1);
        assert_eq!(history[0]["request_key"], expected);
    }
}

async fn assert_agent_history_refusals(
    server: &Server,
    owner: &Value,
    agent: &Value,
    target: &str,
) {
    for path in [
        format!("{target}?r=1"),
        format!("{}?r=1", by_key("K-999")),
        resource(&knowledge_path(), "rules"),
    ] {
        assert_problem(
            request(server, agent, Method::GET, &path, Value::Null).await,
            StatusCode::FORBIDDEN,
            "caller.person_only",
        )
        .await;
    }
    assert_problem(
        request(
            server,
            agent,
            Method::POST,
            &resource(target, "restore"),
            json!({"from":1,"version":2}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    delete(server, owner, target).await;
    for (path, status, code) in [
        (
            resource(target, "history"),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            format!("{target}?r=1"),
            StatusCode::FORBIDDEN,
            "caller.person_only",
        ),
    ] {
        assert_problem(
            request(server, agent, Method::GET, &path, Value::Null).await,
            status,
            code,
        )
        .await;
    }
}

#[tokio::test]
async fn read_knowledge_version_keeps_prior_content_after_change() {
    let (server, owner) = setup().await;
    let first = seed(&server, &owner, "docs/K-2 #?&+.md").await;
    let target = by_key(&knowledge_key(1));
    let second = change(
        &server,
        &owner,
        &target,
        json!({"summary":"Changed","content":"New"}),
    )
    .await;
    assert_eq!(read(&server, &owner, &format!("{target}?r=1")).await, first);
    for invalid in ["0", "-1"] {
        assert_problem(
            request(
                &server,
                &owner,
                Method::GET,
                &format!("{target}?r={invalid}"),
                Value::Null,
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    assert_history_target_error(
        &server,
        &owner,
        &by_key(&knowledge_key(99)),
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
        second
    );
}

#[tokio::test]
async fn read_knowledge_version_returns_deletion_version() {
    let (server, owner) = setup().await;
    let first = seed(&server, &owner, "Guide").await;
    let target = by_key(&knowledge_key(1));
    let deleted = delete(&server, &owner, &target).await;
    let prior = read(&server, &owner, &format!("{target}?r=2")).await;
    assert_eq!(first["state"], "in_force");
    assert_eq!(deleted["state"], "removed");
    assert_eq!(prior, deleted);
    assert_eq!(prior["kind"], "deletion");
    assert_eq!(prior["provenance"]["written_by"]["person"]["name"], "alice");
    assert!(prior["provenance"]["at"].is_string());
    assert!(prior["summary"].is_null());
    assert!(prior["content"].is_null());
    let v1 = read(&server, &owner, &format!("{target}?r=1")).await;
    let mut expected_first = first;
    expected_first["state"] = json!("removed");
    expected_first["short_link"] = Value::Null;
    expected_first["removed"] = deleted["removed"].clone();
    assert_eq!(v1, expected_first);
    assert_eq!(v1["removed"]["by"]["name"], "alice");
    assert_eq!(v1["removed"]["at"], deleted["provenance"]["at"]);
}

#[tokio::test]
async fn roll_back_knowledge_entry_adds_version_copying_prior_content() {
    let key = knowledge_key(1);
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    space_member(&server, &owner, Method::PATCH, "admin").await;
    let bob = login(&server, "bob").await;
    let first = seed(&server, &owner, "Guide").await;
    let second = change(
        &server,
        &owner,
        &by_key(&key),
        json!({"summary":"Changed summary"}),
    )
    .await;
    let third = change(
        &server,
        &owner,
        &by_key(&key),
        json!({"content":"Changed content"}),
    )
    .await;
    let rolled = roll_back(&server, &bob, &by_key(&key), 1).await;
    assert_eq!(rolled["key"], first["key"]);
    assert_eq!(rolled["version"], 4);
    assert_eq!(rolled["content"], first["content"]);
    assert_eq!(rolled["summary"], first["summary"]);
    assert_eq!(
        rolled["provenance"]["written_by"]["person"]["name"],
        "alice"
    );
    let at = |entry: &Value| entry["provenance"]["at"].as_str().unwrap().to_owned();
    assert_eq!(at(&rolled), at(&first));
    let put_back = &rolled["provenance"]["put_back"];
    assert_eq!(put_back["change"], "restored");
    assert_eq!(put_back["version"], 1);
    assert_eq!(put_back["by"]["name"], "bob");
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&key)).await),
        rolled
    );
    assert_rollback_history(
        &server,
        &owner,
        &key,
        (first.clone(), second, third),
        put_back,
    )
    .await;
    assert_eq!(
        roll_back(&server, &owner, &by_key(&key), 4).await["version"],
        5
    );
    mark(&server, &owner, &by_key(&key), true).await;
    let restored = roll_back(&server, &owner, &by_key(&key), 1).await;
    assert_eq!(restored["rule"], true);
    assert_eq!(restored["content"], first["content"]);
}

async fn assert_rollback_history(
    server: &Server,
    owner: &Value,
    key: &str,
    (first, second, third): (Value, Value, Value),
    put_back: &Value,
) {
    for (version, expected) in [(1, first), (2, second), (3, third)] {
        assert_eq!(
            read(server, owner, &format!("{}?r={version}", by_key(key))).await,
            expected
        );
    }
    let history = list(server, owner, &resource(&by_key(key), "history")).await;
    assert_eq!(
        history
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["version"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        vec![4, 3, 2, 1]
    );
    assert!(history[0]["request_key"].is_null());
    assert_eq!(history[0]["provenance"]["put_back"]["at"], put_back["at"]);
}

#[tokio::test]
async fn roll_back_knowledge_entry_restores_deleted_entry_as_new_version() {
    let (server, owner) = setup().await;
    let first = seed(&server, &owner, "K-99.txt").await;
    let marked = mark(&server, &owner, &by_key(&knowledge_key(1)), true).await;
    let deleted = delete(&server, &owner, &by_key(&knowledge_key(1))).await;
    let rolled = roll_back(&server, &owner, &by_key(&knowledge_key(1)), 1).await;
    assert_eq!(rolled["version"], 4);
    assert_eq!(rolled["rule"], true);
    assert_eq!(rolled["kind"], "content");
    assert_eq!(rolled["path"], "K-99.txt");
    assert_eq!(rolled["content"], first["content"]);
    assert_eq!(rolled["summary"], first["summary"]);
    let agent = authorize_for(&server, &owner, "Reader").await;
    assert_eq!(
        read(&server, &agent, &by_key(&knowledge_key(1))).await,
        rolled
    );
    assert_eq!(
        list(&server, &agent, &knowledge_path()).await[0]["key"],
        knowledge_key(1)
    );
    assert_eq!(
        list(
            &server,
            &owner,
            &resource(&by_key(&knowledge_key(1)), "history")
        )
        .await,
        json!([
            version_metadata(&rolled),
            version_metadata(&deleted),
            version_metadata(&marked),
            version_metadata(&first)
        ])
    );
}

#[tokio::test]
async fn roll_back_knowledge_entry_keeps_current_name() {
    let (server, owner) = setup().await;
    let first = seed(&server, &owner, "Old").await;
    change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"summary":"Changed"}),
    )
    .await;
    let page = list_page(
        &server,
        &owner,
        &resource(&by_key(&knowledge_key(1)), "history"),
        &[("limit", "1")],
    )
    .await;
    let cursor = page["next_cursor"].as_str().unwrap();
    change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"path":"docs/New"}),
    )
    .await;
    let next = list_page(
        &server,
        &owner,
        &resource(&by_key(&knowledge_key(1)), "history"),
        &[("cursor", cursor)],
    )
    .await;
    assert_eq!(next["items"], json!([version_metadata(&first)]));
    let rolled = roll_back(&server, &owner, &by_key(&knowledge_key(1)), 1).await;
    assert_eq!(rolled["path"], "docs/New");
    assert_eq!(rolled["key"], first["key"]);
    assert_eq!(rolled["version"], 4);
    assert_eq!(rolled["summary"], first["summary"]);
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
        rolled
    );
    assert_eq!(
        read(
            &server,
            &owner,
            &format!("{}?r=1", by_key(&knowledge_key(1)))
        )
        .await["path"],
        "docs/New"
    );
}

#[tokio::test]
async fn roll_back_knowledge_entry_fails_when_version_is_deletion() {
    let (server, owner) = setup().await;
    let first = seed(&server, &owner, "Guide").await;
    let deleted = delete(&server, &owner, &by_key(&knowledge_key(1))).await;
    let path = resource(&by_key(&knowledge_key(1)), "restore");
    for (input, status, code) in [
        (
            json!({"from":2,"version":2}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            json!({"from":999,"version":2}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            json!({"from":0,"version":2}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            json!({"from":-1,"version":2}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (json!({}), StatusCode::BAD_REQUEST, "validation.malformed"),
        (
            json!({"from":"1","version":2}),
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        ),
    ] {
        assert_problem(
            request(&server, &owner, Method::POST, &path, input).await,
            status,
            code,
        )
        .await;
    }
    assert_eq!(
        read(&server, &owner, &by_key(&knowledge_key(1))).await,
        deleted
    );
    assert_eq!(
        list(
            &server,
            &owner,
            &resource(&by_key(&knowledge_key(1)), "history")
        )
        .await,
        json!([version_metadata(&deleted), version_metadata(&first)])
    );
}

#[tokio::test]
async fn roll_back_knowledge_entry_fails_when_caller_is_viewer() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "viewer").await;
    let bob = login(&server, "bob").await;
    let first = seed(&server, &owner, "Guide").await;
    assert_eq!(
        read(&server, &bob, &format!("{}?r=1", by_key(&knowledge_key(1)))).await,
        first
    );
    assert_problem(
        request(
            &server,
            &bob,
            Method::POST,
            &resource(&by_key(&knowledge_key(1)), "restore"),
            json!({"from":1,"version":1}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
        first
    );
    assert_eq!(
        list(
            &server,
            &owner,
            &resource(&by_key(&knowledge_key(1)), "history")
        )
        .await,
        json!([version_metadata(&first)])
    );
}

#[tokio::test]
async fn create_knowledge_entry_returns_key_and_first_version() {
    let (server, owner) = setup().await;
    let created = seed(&server, &owner, "deploy/Guide.md").await;
    assert_eq!(created["key"], knowledge_key(1));
    assert_eq!(created["version"], 1);
    assert_eq!(created["kind"], "content");
    assert_eq!(created["path"], "deploy/Guide.md");
    assert_eq!(created["summary"], "Summary");
    assert_eq!(created["content"], "Content");
    assert_eq!(
        created["provenance"]["written_by"]["person"]["name"],
        "alice"
    );
    assert!(created["provenance"]["at"].is_string());
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
        created
    );
    let response = request(&server, &owner, Method::POST, &knowledge_path(),
        json!({"path":"Next", "name":format!("sk-{}", "1234567890abcdefghijkl"), "summary":"password=secret12", "content":format!("Bearer {}", "abcdefghijklmnop")})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut created = done_result(response.json::<Value>().await.unwrap());
    assert_eq!(created["name"], "[secret removed by Lorebay]");
    assert_eq!(created["summary"], "password=[secret removed by Lorebay]");
    assert_eq!(created["content"], "Bearer [secret removed by Lorebay]");
    assert_eq!(
        created["removed_text"],
        json!(["3 secrets removed from Next; rotate them."])
    );
    created.as_object_mut().unwrap().remove("removed_text");
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(2))).await),
        created
    );
    assert_keyed_knowledge_writes(&server, &owner).await;
}

#[tokio::test]
async fn contributor_knowledge_writes_open_proposals_and_owner_writes_stay_direct() {
    let (server, owner) = server_with_comments().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &owner, Method::POST, "contributor").await;

    assert_contributor_create_and_keyed_replay(&server, &owner, &bob).await;
    assert_contributor_entry_proposals(&server, &owner, &bob).await;
    assert_contributor_refusals(&server, &owner, &bob).await;
    assert_declined_proposal_comments(&server, &owner, &bob).await;
    assert_viewer_knowledge_refusals(&server, &owner, &bob).await;

    space_member(&server, &owner, Method::PATCH, "admin").await;
    let admin_direct = seed(&server, &bob, "AdminDirect").await;
    assert_eq!(
        admin_direct["provenance"]["written_by"]["person"]["name"],
        "bob"
    );
    assert_rule_permissions(
        &server,
        &owner,
        &bob,
        &by_key(admin_direct["key"].as_str().unwrap()),
    )
    .await;
}

async fn assert_declined_proposal_comments(server: &Server, owner: &Value, bob: &Value) {
    let submitted = assert_contributor_proposal(server, owner, request(
        server, bob, Method::POST, &knowledge_path(),
        json!({"path":"Review guide","summary":"A review guide","content":"Check each handoff."}),
    ).await, "create").await;
    let proposal = &submitted["proposals"][0];
    let path = proposal_comments_path(proposal);
    let comment = add_comment(
        server,
        bob,
        &path,
        json!({"body":"Check the handoff first."}),
    )
    .await;
    assert_eq!(
        comment["version"],
        json!({"id":null,"number":proposal["revision"],"is_latest":true})
    );
    let key = submitted["key"].as_str().unwrap();
    assert_request_and_stub_refuse_comments(server, owner, bob, proposal, key).await;
    space_member(server, owner, Method::PATCH, "viewer").await;
    assert_proposal_comments_hidden(server, bob, &path).await;
    request_helpers::reject(server, owner, key).await;
    assert_eq!(
        list_page(server, bob, &path, &[]).await["items"],
        json!([comment])
    );
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &path,
            json!({"body":"Revisit the handoff."}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
}

async fn assert_request_and_stub_refuse_comments(
    server: &Server,
    owner: &Value,
    bob: &Value,
    proposal: &Value,
    key: &str,
) {
    let stub = by_key(proposal["target"]["key"].as_str().unwrap());
    assert_problem(
        request(
            server,
            owner,
            Method::GET,
            &resource(&stub, "comments"),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let request_comments = format!("{}/requests/{key}/comments", namespace_space_path("team"));
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &request_comments,
            json!({"body":"Can I review this?"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "comment.not_offered",
    )
    .await;
}

fn proposal_comments_path(proposal: &Value) -> String {
    format!(
        "{}/proposals/{}/comments",
        knowledge_path(),
        proposal["id"].as_str().unwrap()
    )
}

async fn assert_proposal_comments_hidden(server: &Server, caller: &Value, path: &str) {
    for (method, body) in [
        (Method::GET, Value::Null),
        (Method::POST, json!({"body":"Review this change."})),
    ] {
        assert_problem(
            request(server, caller, method, path, body).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
}

async fn assert_contributor_proposal(
    server: &Server,
    owner: &Value,
    response: Response,
    expected_action: &str,
) -> Value {
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let body = done_result(body);
    let requests = body["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 1);
    let submitted = &requests[0];
    assert_eq!(submitted["status"], "pending");
    let proposal = &submitted["proposals"][0];
    assert_eq!(proposal["action"], expected_action);
    assert!(proposal["rationale"].is_null());
    let request_key = submitted["key"].as_str().unwrap();
    assert_eq!(
        request_helpers::read(server, owner, request_key).await["status"],
        "pending"
    );
    submitted.clone()
}

async fn assert_contributor_create_and_keyed_replay(server: &Server, owner: &Value, bob: &Value) {
    let created = assert_contributor_proposal(
        server,
        owner,
        request(
            server,
            bob,
            Method::POST,
            &knowledge_path(),
            json!({"path":"Guide", "summary":"Summary", "content":"Content"}),
        )
        .await,
        "create",
    )
    .await;
    assert_eq!(list(server, owner, &knowledge_path()).await, json!([]));
    request_helpers::approve(server, owner, created["key"].as_str().unwrap()).await;
    let live = read(server, owner, &by_key(&knowledge_key(1))).await;
    assert_eq!(live["path"], "Guide");
    assert_eq!(live["version"], 1);

    let (keyed, _) = idempotency::replay(
        server,
        bob,
        (Method::POST, &knowledge_path()),
        (
            json!({"path":"KeyedProposal", "summary":"Keyed", "content":"Body"}),
            None,
        ),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(keyed["requests"][0]["proposals"][0]["action"], "create");
    request_helpers::approve(server, owner, keyed["requests"][0]["key"].as_str().unwrap()).await;
}

async fn assert_contributor_entry_proposals(server: &Server, owner: &Value, bob: &Value) {
    let entry_path = by_key(&knowledge_key(1));
    let (edit_body, _) = idempotency::replay(
        server,
        bob,
        (Method::PATCH, &entry_path),
        (json!({"version":1, "content":"password=secret12"}), None),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(
        edit_body["requests"][0]["removed"],
        json!(["1 secret removed from R-3's proposal; rotate it."])
    );
    assert_eq!(edit_body["requests"][0]["proposals"][0]["base_version"], 1);
    assert_eq!(read(server, owner, &entry_path).await["version"], 1);
    request_helpers::approve(
        server,
        owner,
        edit_body["requests"][0]["key"].as_str().unwrap(),
    )
    .await;
    let v2 = read(server, owner, &entry_path).await;
    assert_eq!(v2["version"], 2);
    assert_eq!(v2["content"], "password=[secret removed by Lorebay]");

    let moved = assert_contributor_proposal(
        server,
        owner,
        request(
            server,
            bob,
            Method::POST,
            &resource(&entry_path, "move"),
            json!({"version":2, "to":"Moved/Guide"}),
        )
        .await,
        "change",
    )
    .await;
    assert_eq!(moved["proposals"][0]["new_path"], "Moved/Guide");
    assert_eq!(read(server, owner, &entry_path).await["path"], "Guide");
    request_helpers::approve(server, owner, moved["key"].as_str().unwrap()).await;
    assert_eq!(
        read(server, owner, &entry_path).await["path"],
        "Moved/Guide"
    );
    assert_contributor_restore_and_delete(server, owner, bob, &entry_path).await;
}

async fn assert_contributor_restore_and_delete(
    server: &Server,
    owner: &Value,
    bob: &Value,
    entry_path: &str,
) {
    let live_restore = assert_contributor_proposal(
        server,
        owner,
        request(
            server,
            bob,
            Method::POST,
            &resource(entry_path, "restore"),
            json!({"from":1, "version":3}),
        )
        .await,
        "change",
    )
    .await;
    assert_eq!(live_restore["proposals"][0]["new_content"], "Content");
    assert_eq!(read(server, owner, entry_path).await["version"], 3);
    request_helpers::approve(server, owner, live_restore["key"].as_str().unwrap()).await;
    let v4 = read(server, owner, entry_path).await;
    assert_eq!(v4["version"], 4);
    assert_eq!(v4["content"], "Content");

    let deleted = assert_contributor_proposal(
        server,
        owner,
        request(
            server,
            bob,
            Method::DELETE,
            &format!("{entry_path}?version=4"),
            Value::Null,
        )
        .await,
        "delete",
    )
    .await;
    assert_eq!(read(server, owner, entry_path).await["kind"], "content");
    request_helpers::approve(server, owner, deleted["key"].as_str().unwrap()).await;
    let v5 = read(server, owner, entry_path).await;
    assert_eq!(v5["version"], 5);
    assert_eq!(v5["kind"], "deletion");
    assert_eq!(v5["state"], "removed");
    assert_eq!(v5["removed"]["by"]["name"], "alice");
    assert_eq!(v5["removed"]["at"], v5["provenance"]["at"]);

    assert_contributor_deleted_restore(server, owner, bob, entry_path).await;
}

async fn assert_contributor_deleted_restore(
    server: &Server,
    owner: &Value,
    bob: &Value,
    entry_path: &str,
) {
    let deleted_restore = assert_contributor_proposal(
        server,
        owner,
        request(
            server,
            bob,
            Method::POST,
            &resource(entry_path, "restore"),
            json!({"from":2, "version":5}),
        )
        .await,
        "change",
    )
    .await;
    assert_eq!(deleted_restore["proposals"][0]["base_version"], 5);
    let waiting = read(server, owner, entry_path).await;
    assert_eq!(waiting["state"], "removed");
    assert_eq!(waiting["removed"]["by"]["name"], "alice");
    request_helpers::approve(server, owner, deleted_restore["key"].as_str().unwrap()).await;
    let v6 = read(server, owner, entry_path).await;
    assert_eq!(v6["version"], 6);
    assert_eq!(v6["kind"], "content");
    assert_eq!(v6["state"], "in_force");
    assert_eq!(v6.get("removed"), Some(&Value::Null));
    assert_eq!(v6["content"], "password=[secret removed by Lorebay]");
}

async fn assert_contributor_refusals(server: &Server, owner: &Value, bob: &Value) {
    let entry_path = by_key(&knowledge_key(1));
    assert_contributor_version_refusals(server, owner, bob, &entry_path).await;
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &resource(&entry_path, "restore"),
            json!({"from":5, "version":6}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_contributor_move_path_taken(server, owner, bob, &entry_path).await;
}

async fn assert_contributor_version_refusals(
    server: &Server,
    owner: &Value,
    bob: &Value,
    path: &str,
) {
    let requests = request_helpers::requests_path();
    let before = list_page(server, owner, &requests, &[]).await;
    let restore = resource(path, "restore");
    let older = json!({"version":1, "summary":"Outdated edit"});
    let newer = json!({"version":99, "summary":"Future edit"});
    for (method, target, payload) in [
        (Method::PATCH, path.to_owned(), older),
        (Method::PATCH, path.to_owned(), newer),
        (
            Method::POST,
            resource(path, "move"),
            json!({"version":1, "to":"Outdated/Guide"}),
        ),
        (Method::DELETE, format!("{path}?version=1"), Value::Null),
        (
            Method::POST,
            restore.clone(),
            json!({"from":1, "version":1}),
        ),
        (Method::POST, restore, json!({"from":5, "version":1})),
        (
            Method::POST,
            resource(path, "rule"),
            json!({"version":1, "rule":true}),
        ),
    ] {
        let problem = assert_problem(
            request(server, bob, method, &target, payload).await,
            StatusCode::CONFLICT,
            "knowledge.version_changed",
        )
        .await;
        assert!(problem["detail"].as_str().unwrap().contains("version 6"));
    }
    assert_eq!(list_page(server, owner, &requests, &[]).await, before);
}

async fn assert_contributor_move_path_taken(
    server: &Server,
    owner: &Value,
    bob: &Value,
    entry_path: &str,
) {
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &resource(entry_path, "move"),
            json!({"version":6, "to":"KeyedProposal"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.path_taken",
    )
    .await;
    let doomed = seed(server, owner, "DeletedTarget").await;
    delete(server, owner, &by_key(doomed["key"].as_str().unwrap())).await;
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &resource(entry_path, "move"),
            json!({"version":6, "to":"DeletedTarget"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.path_taken",
    )
    .await;
}

async fn assert_viewer_knowledge_refusals(server: &Server, owner: &Value, bob: &Value) {
    space_member(server, owner, Method::PATCH, "viewer").await;
    let (_, key) = idempotency::replay(
        server,
        bob,
        (Method::POST, "/v1/namespaces/team/spaces"),
        (json!({"name":"Viewer key"}), None),
        StatusCode::CREATED,
    )
    .await;
    assert_problem(
        idempotency::send(
            server,
            bob,
            (Method::POST, &knowledge_path(), &key),
            json!({"path":"Blocked", "summary":"Summary", "content":"Content"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let entry_path = by_key(&knowledge_key(1));
    for (method, path, payload) in [
        (
            Method::POST,
            knowledge_path(),
            json!({"path":"Blocked", "summary":"Summary", "content":"Content"}),
        ),
        (
            Method::PATCH,
            entry_path.clone(),
            json!({"version":6, "summary":"Blocked"}),
        ),
        (
            Method::DELETE,
            format!("{entry_path}?version=6"),
            Value::Null,
        ),
        (
            Method::POST,
            resource(&entry_path, "restore"),
            json!({"from":1, "version":6}),
        ),
        (
            Method::POST,
            resource(&entry_path, "move"),
            json!({"version":6, "to":"BlockedMove"}),
        ),
    ] {
        assert_problem(
            request(server, bob, method, &path, payload).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
    }
}

async fn assert_rule_permissions(server: &Server, owner: &Value, bob: &Value, path: &str) {
    assert_eq!(mark(server, bob, path, true).await["rule"], true);
    space_member(server, owner, Method::PATCH, "contributor").await;
    assert_eq!(
        list_page(server, bob, &resource(&knowledge_path(), "rules"), &[]).await["usage"]["count"],
        1
    );
    let (proposed, _) = idempotency::replay(
        server,
        bob,
        (Method::POST, &resource(path, "rule")),
        (json!({"version":2,"rule":false}), None),
        StatusCode::CREATED,
    )
    .await;
    let first = &proposed["requests"][0];
    assert_eq!(first["status"], "pending");
    assert_eq!(first["waits_on"]["name"], "alice");
    assert!(first.get("say").is_none(), "{first}");
    let proposal = &first["proposals"][0];
    assert_eq!(proposal["action"], "change");
    assert_eq!(proposal["rule_change"], true);
    assert_eq!(proposal["new_rule"], false);
    assert!(proposal["rationale"].is_null());
    let comments = proposal_comments_path(proposal);
    add_comment(
        server,
        owner,
        &comments,
        json!({"body":"Check the rule against the handbook."}),
    )
    .await;
    assert_proposal_comments_hidden(server, bob, &comments).await;
    assert_contributor_rule_edge_cases(server, owner, bob, path).await;
    assert_eq!(read(server, owner, path).await["rule"], true);
}

async fn assert_contributor_rule_edge_cases(
    server: &Server,
    owner: &Value,
    bob: &Value,
    path: &str,
) {
    // OQ 5: Contributor marking with the current rule value still opens a proposal.
    let same = assert_contributor_proposal(
        server,
        owner,
        request(
            server,
            bob,
            Method::POST,
            &resource(path, "rule"),
            json!({"version":2,"rule":true}),
        )
        .await,
        "change",
    )
    .await;
    assert_eq!(same["proposals"][0]["rule_change"], true);
    assert_eq!(same["proposals"][0]["new_rule"], true);

    let heavy = create(server, owner, "Heavy", "Heavy", &"x".repeat(9_995)).await;
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &resource(&by_key(heavy["key"].as_str().unwrap()), "rule"),
            json!({"version":1,"rule":true}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.rules_limit_reached",
    )
    .await;

    space_member(server, owner, Method::PATCH, "viewer").await;
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &resource(path, "rule"),
            json!({"version":2,"rule":false}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
}

#[tokio::test]
async fn create_knowledge_entry_fails_when_caller_is_agent() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Writer").await;
    assert_agent_cannot_probe_spaces(&server, &owner, &agent).await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &knowledge_path(),
            json!({"path":"Guide", "summary":"Summary", "content":"Content"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    seed(&server, &owner, "Guide").await;
    assert_agent_entry_refusals(&server, &agent).await;
    assert_eq!(
        read(&server, &agent, &by_key(&knowledge_key(1))).await["version"],
        1
    );
}

async fn assert_agent_entry_refusals(server: &Server, agent: &Value) {
    let entry_path = by_key(&knowledge_key(1));
    for (method, target, body) in [
        (
            Method::POST,
            resource(&entry_path, "rule"),
            json!({"version":1,"rule":true}),
        ),
        (
            Method::PATCH,
            entry_path.clone(),
            json!({"version":1,"summary":"Other"}),
        ),
        (
            Method::DELETE,
            format!("{entry_path}?version=1"),
            Value::Null,
        ),
        (
            Method::POST,
            resource(&entry_path, "move"),
            json!({"version":1,"to":"Moved"}),
        ),
        (
            Method::POST,
            resource(&entry_path, "restore"),
            json!({"from":1,"version":1}),
        ),
    ] {
        assert_problem(
            request(server, agent, method, &target, body).await,
            StatusCode::FORBIDDEN,
            "caller.person_only",
        )
        .await;
    }
}

async fn assert_agent_cannot_probe_spaces(server: &Server, owner: &Value, agent: &Value) {
    let private = create_space(server, owner, "Private").await;
    for space in [
        private["slug"].as_str().unwrap(),
        private["id"].as_str().unwrap(),
        "missing",
    ] {
        assert_problem(
            request(
                server,
                agent,
                Method::POST,
                &format!("{}/knowledge", namespace_space_path(space)),
                json!({"path":"Guide","summary":"Summary","content":"Body"}),
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
}

#[tokio::test]
async fn create_knowledge_entry_fails_when_name_differs_only_in_case() {
    let (server, owner) = setup().await;
    let first = seed(&server, &owner, "Deploy/Guide.md").await;
    assert_problem(
        request(
            &server,
            &owner,
            Method::POST,
            &knowledge_path(),
            json!({"path":"deploy/guide.MD", "summary":"Other", "content":"Other"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.path_taken",
    )
    .await;
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
        first
    );
}

#[tokio::test]
async fn create_knowledge_entry_fails_when_name_belongs_to_deleted_entry() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let deleted = delete(&server, &owner, &by_key(&knowledge_key(1))).await;
    let error = assert_problem(
        request(
            &server,
            &owner,
            Method::POST,
            &knowledge_path(),
            json!({"path":"guide", "summary":"Other", "content":"Other"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.path_taken",
    )
    .await;
    assert!(error["detail"].as_str().unwrap().contains("roll it back"));
    assert_eq!(
        read(&server, &owner, &by_key(&knowledge_key(1))).await,
        deleted
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API scenario keeps keyed refusal ordering beside its existing unkeyed flow"
)]
async fn create_knowledge_entry_fails_when_name_breaks_naming_rules() {
    let (server, owner) = setup().await;
    assert_problem(
        idempotency::send(
            &server,
            &owner,
            (
                Method::POST,
                &format!("{}/knowledge", namespace_space_path("missing")),
                &uuid::Uuid::now_v7().to_string(),
            ),
            json!({"path":"", "summary":"Summary", "content":"Content"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    for name in [
        "a//b",
        "/a",
        "a/",
        ".",
        "..",
        "a/./b",
        "a/../b",
        "a\u{0007}b",
        " a",
        "a ",
        "a/ b",
        "a/b ",
        "",
        "0190a7c4-7e1a-7c3a-9b1e-3f2a5d6c8e90",
        "0190A7C47E1A7C3A9B1E3F2A5D6C8E90/Guide",
    ] {
        assert_problem(
            request(
                &server,
                &owner,
                Method::POST,
                &knowledge_path(),
                json!({"path":name, "summary":"Summary", "content":"Content"}),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    for body in [
        json!({"path":"a".repeat(201),"summary":"Summary","content":"Content"}),
        json!({"path":"Guide","summary":"s".repeat(121),"content":"Content"}),
        json!({"path":"Guide","summary":"","content":"Content"}),
        json!({"path":"Guide","summary":"Summary","content":""}),
    ] {
        assert_problem(
            request(&server, &owner, Method::POST, &knowledge_path(), body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    assert_create_nul_validation_errors(&server, &owner).await;
    assert_eq!(list(&server, &owner, &knowledge_path()).await, json!([]));
}

async fn assert_create_nul_validation_errors(server: &Server, owner: &Value) {
    assert_nul_validation_errors(
        server,
        owner,
        Method::POST,
        &knowledge_path(),
        [
            (
                json!({"path":"Guide","summary":"Summary\0","content":"Content"}),
                "summary",
            ),
            (
                json!({"path":"Guide","summary":"Summary","content":"Content\0"}),
                "content",
            ),
        ],
    )
    .await;
}

async fn assert_nul_validation_errors(
    server: &Server,
    owner: &Value,
    method: Method,
    path: &str,
    cases: [(Value, &str); 2],
) {
    for (body, field) in cases {
        let problem = assert_problem(
            request(server, owner, method.clone(), path, body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
        assert_eq!(
            problem["errors"][0]["detail"],
            "Must not contain NUL bytes."
        );
    }
}

#[tokio::test]
async fn create_knowledge_entry_accepts_content_at_size_limit() {
    let (server, owner) = setup().await;
    let body = format!(
        "{{\"path\":\"{}\",\"summary\":\"{}\",\"content\":\"{}\"}}",
        "\\ud83d\\ude80".repeat(200),
        "\\ud83d\\ude80".repeat(120),
        "\\u0061".repeat(CONTENT_LIMIT)
    );
    let body = padded_body(body, ENTRY_BODY_LIMIT);
    let response = raw(&server, &owner, Method::POST, &knowledge_path(), body).await;
    let created = helpers::body(response, StatusCode::CREATED).await;
    let path = by_key(&knowledge_key(1));
    assert_eq!(created["path"], "\u{1f680}".repeat(200));
    assert_eq!(created["summary"], "\u{1f680}".repeat(120));
    assert_eq!(created["content"], "a".repeat(CONTENT_LIMIT));
    assert_eq!(
        without_health_fields(read(&server, &owner, &path).await),
        created
    );
    let body = format!(
        "{{\"version\":1,\"content\":\"{}\"}}",
        "\\u0062".repeat(CONTENT_LIMIT)
    );
    let response = raw(&server, &owner, Method::PATCH, &path, body).await;
    let changed = helpers::body(response, StatusCode::OK).await;
    assert_eq!(changed["content"], "b".repeat(CONTENT_LIMIT));
    assert_eq!(
        without_health_fields(read(&server, &owner, &path).await),
        changed
    );
    let clean = format!("{}—", "b".repeat(1024));
    let block = format!("{clean}<!-<!--x-->- y -->");
    let non_ascii = format!("{}a", "\u{754C}".repeat(CONTENT_LIMIT - 1));
    let copies = CONTENT_LIMIT / block.chars().count();
    let padding = "b".repeat(CONTENT_LIMIT % block.chars().count());
    for (input, expected, comments) in [
        (non_ascii.clone(), non_ascii, 0),
        (
            format!("{}{padding}", block.repeat(copies)),
            format!("{}{padding}", clean.repeat(copies)),
            copies * 2,
        ),
    ] {
        assert_eq!(input.chars().count(), CONTENT_LIMIT);
        let mut changed = change(&server, &owner, &path, json!({"content":input})).await;
        assert_eq!(changed["content"], expected);
        assert_eq!(
            changed.as_object_mut().unwrap().remove("removed_text"),
            (comments > 0).then(|| json!([format!(
                "Hidden text removed from {}: {comments} HTML comments.",
                "🚀".repeat(200)
            )]))
        );
        assert_eq!(
            without_health_fields(read(&server, &owner, &path).await),
            changed
        );
    }
    assert_knowledge_text_limits(&server, &owner).await;
}

#[tokio::test]
async fn create_knowledge_entry_fails_when_content_exceeds_size_limit() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let original = read(&server, &owner, &by_key(&knowledge_key(1))).await;
    for (extra, field, detail) in text_refusals() {
        for (method, path) in [
            (Method::POST, knowledge_path()),
            (Method::PATCH, by_key(&knowledge_key(1))),
        ] {
            let mut input = json!({"summary":"Summary","content":"Body"});
            if method == Method::POST {
                input["path"] = json!("Unused");
            } else {
                input["version"] = json!(1);
            }
            input
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let problem = assert_problem(
                request(&server, &owner, method, &path, input).await,
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation.failed",
            )
            .await;
            assert_eq!(
                problem["errors"][0],
                json!({"field":field,"code":"invalid","detail":detail})
            );
        }
    }
    assert_eq!(
        read(&server, &owner, &by_key(&knowledge_key(1))).await,
        original
    );
    let entries = list(&server, &owner, &knowledge_path()).await;
    assert_eq!(entries.as_array().unwrap().len(), 1);
    assert_knowledge_body_cap(&server, &owner).await;
}

#[tokio::test]
async fn change_knowledge_entry_adds_version_that_readers_see() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let agent = authorize_for(&server, &owner, "Reader").await;
    let mut changed = change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"content":format!("sk-{}<!-- hidden -->", "proj-1234567890abcdefghijkl"), "summary":"New\u{200B}\u{2060} summary", "name":"Pricing<!-- note -->"}),
    )
    .await;
    assert_eq!(changed["version"], 2);
    assert_eq!(changed["content"], "[secret removed by Lorebay]");
    assert_eq!(changed["name"], "Pricing");
    assert_eq!(
        changed.as_object_mut().unwrap().remove("removed_text"),
        Some(json!([
            "1 secret removed from Guide; rotate it.",
            "Hidden text removed from Guide: 2 zero-width characters, 2 HTML comments."
        ]))
    );
    assert_eq!(changed["summary"], "New summary");
    assert_eq!(
        changed["provenance"]["written_by"]["person"]["name"],
        "alice"
    );
    assert_eq!(
        read(&server, &agent, &by_key(&knowledge_key(1))).await,
        changed
    );
    mark(&server, &owner, &by_key(&knowledge_key(1)), true).await;
    let changed = change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"summary":"Rule summary","content":"Rule body","name":"Rule title"}),
    )
    .await;
    assert_eq!(changed["rule"], true);
    assert_eq!(changed["content"], "Rule body");
    assert_eq!(changed["name"], "Rule title");
    let prior = read(
        &server,
        &owner,
        &format!(
            "{}?r={}",
            by_key(&knowledge_key(1)),
            changed["version"].as_i64().unwrap() - 1
        ),
    )
    .await;
    assert_eq!(prior["rule"], true);
    assert!(prior.get("rule_notice").is_none());
}

#[tokio::test]
async fn change_knowledge_entry_keeps_field_left_out() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let first = change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"summary":"New summary"}),
    )
    .await;
    assert_eq!(first["content"], "Content");
    let second = change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"content":"New content"}),
    )
    .await;
    assert_eq!(second["summary"], "New summary");
    assert_eq!(second["version"], 3);
    assert_invalid_change_requests(&server, &owner).await;
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
        second
    );
}

async fn assert_invalid_change_requests(server: &Server, owner: &Value) {
    for (input, status, code) in [
        (json!({}), StatusCode::BAD_REQUEST, "validation.malformed"),
        (
            json!({"version":3,"summary":null}),
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        ),
        (
            json!({"version":3,"content":""}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            json!({"version":3,"name":" "}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
    ] {
        assert_problem(
            request(
                server,
                owner,
                Method::PATCH,
                &by_key(&knowledge_key(1)),
                input,
            )
            .await,
            status,
            code,
        )
        .await;
    }
    assert_nul_validation_errors(
        server,
        owner,
        Method::PATCH,
        &by_key(&knowledge_key(1)),
        [
            (json!({"version":3,"summary":"Summary\0"}), "summary"),
            (json!({"version":3,"content":"Content\0"}), "content"),
        ],
    )
    .await;
}

#[tokio::test]
async fn move_knowledge_entry_keeps_key_and_adds_content_version() {
    let (server, owner) = setup().await;
    let first = seed(&server, &owner, "Guide").await;
    let changed = change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"path":"docs/Guide.md"}),
    )
    .await;
    assert_eq!(changed["key"], first["key"]);
    assert_eq!(changed["version"], 2);
    assert_eq!(changed["content"], first["content"]);
    assert!(changed["provenance"]["at"].as_str() >= first["provenance"]["at"].as_str());
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
        changed
    );
    mark(&server, &owner, &by_key(&knowledge_key(1)), true).await;
    let moved = change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"path":"docs/rule"}),
    )
    .await;
    assert_eq!(moved["rule"], true);
    assert_eq!(moved["key"], first["key"]);
    assert_eq!(
        read(&server, &owner, &format!("{}/docs/rule", knowledge_path())).await["rule"],
        true
    );
    let history = list(
        &server,
        &owner,
        &resource(&by_key(&knowledge_key(1)), "history"),
    )
    .await;
    assert_eq!(history[0]["previous_path"], "docs/Guide.md");
    assert!(history[0].get("previous_name").is_none());
    assert_eq!(history[2]["previous_path"], "Guide");
    assert!(history[2].get("previous_name").is_none());
}

#[tokio::test]
async fn rename_knowledge_entry_succeeds_when_only_case_changes() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let changed = change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"path":"GUIDE"}),
    )
    .await;
    assert_eq!(changed["path"], "GUIDE");
    assert_eq!(changed["key"], knowledge_key(1));
    assert_eq!(changed["version"], 2);
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
        changed
    );
}

#[tokio::test]
async fn rename_knowledge_entry_fails_when_name_belongs_to_another_entry() {
    let (server, owner) = setup().await;
    let original = seed(&server, &owner, "Guide").await;
    seed(&server, &owner, "Other").await;
    for deleted in [false, true] {
        if deleted {
            delete(&server, &owner, &by_key(&knowledge_key(2))).await;
        }
        let error = assert_problem(
            request(
                &server,
                &owner,
                Method::POST,
                &resource(&by_key(&knowledge_key(1)), "move"),
                json!({"version":1,"to":"OTHER"}),
            )
            .await,
            StatusCode::CONFLICT,
            "knowledge.path_taken",
        )
        .await;
        if deleted {
            assert!(error["detail"].as_str().unwrap().contains("roll it back"));
        }
        assert_eq!(
            without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
            original
        );
    }
}

#[tokio::test]
async fn delete_knowledge_entry_hides_entry_from_agents() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let agent = authorize_for(&server, &owner, "Reader").await;
    assert_eq!(
        read(&server, &agent, &by_key(&knowledge_key(1))).await["content"],
        "Content"
    );
    mark(&server, &owner, &by_key(&knowledge_key(1)), true).await;
    let deleted = delete(&server, &owner, &by_key(&knowledge_key(1))).await;
    assert_eq!(deleted["kind"], "deletion");
    assert_eq!(deleted["version"], 3);
    assert_deleted_rule_notice(&server, &owner, &deleted).await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::GET,
            &by_key(&knowledge_key(1)),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for method in [Method::PATCH, Method::DELETE] {
        let target = if method == Method::DELETE {
            format!("{}?version=1", by_key(&knowledge_key(1)))
        } else {
            by_key(&knowledge_key(1))
        };
        assert_problem(
            request(
                &server,
                &owner,
                method,
                &target,
                json!({"version":1,"content":"No"}),
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    assert_eq!(list(&server, &agent, &knowledge_path()).await, json!([]));
    assert_eq!(list(&server, &owner, &knowledge_path()).await, json!([]));
    let replacement = create(&server, &owner, "Replacement", "Rule", &"x".repeat(10_000)).await;
    let marked = mark(
        &server,
        &owner,
        &by_key(replacement["key"].as_str().unwrap()),
        true,
    )
    .await;
    assert_eq!(marked["rules_before"]["share"], 0);
    assert_eq!(marked["rules_after"]["share"], 100);
}

async fn assert_deleted_rule_notice(server: &Server, owner: &Value, deleted: &Value) {
    let rules = list_page(server, owner, &resource(&knowledge_path(), "rules"), &[]).await;
    assert_eq!(rules["usage"]["share"], 0);
    assert_eq!(rules["items"], json!([]));
    assert_eq!(deleted["rule"], true);
    assert!(deleted.get("rule_notice").is_none());
    let path = by_key(deleted["key"].as_str().unwrap());
    for suffix in ["", "?r=2"] {
        let entry = read(server, owner, &format!("{path}{suffix}")).await;
        assert_eq!(entry["rule"], true);
        assert!(entry.get("rule_notice").is_none());
    }
}

#[tokio::test]
async fn read_knowledge_entry_returns_deletion_when_person_reads_deleted_entry() {
    let (server, owner) = setup().await;
    let live = seed(&server, &owner, "Guide").await;
    assert_eq!(live.get("removed"), Some(&Value::Null));
    let deleted = delete(&server, &owner, &by_key(&knowledge_key(1))).await;
    assert_eq!(deleted["state"], "removed");
    assert_eq!(deleted["removed"]["by"]["name"], "alice");
    assert!(deleted["removed"]["by"]["id"].is_string());
    assert_eq!(deleted["removed"]["at"], deleted["provenance"]["at"]);
    assert_eq!(
        deleted["provenance"]["written_by"]["person"]["name"],
        "alice"
    );
    assert!(deleted["provenance"]["at"].is_string());
    assert_eq!(deleted["summary"], Value::Null);
    assert_eq!(deleted["content"], Value::Null);
    assert_eq!(
        read(&server, &owner, &by_key(&knowledge_key(1))).await,
        deleted
    );
}

#[tokio::test]
async fn read_knowledge_entry_finds_entry_by_key() {
    let (server, owner) = server_with_comments().await;
    let first = seed(&server, &owner, "Guide").await;
    let key_named = seed(&server, &owner, "K-1.txt").await;
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(1))).await),
        first
    );
    assert_eq!(
        without_health_fields(read(&server, &owner, &by_key(&knowledge_key(2))).await),
        key_named
    );
    let target = by_key(&knowledge_key(1));
    for (path, status, code) in [
        (
            format!("{}/entry", knowledge_path()),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            format!("{target}?name=Guide"),
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        ),
        (
            format!("{target}?name=Guide&key={}", knowledge_key(1)),
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        ),
    ] {
        assert_problem(
            request(&server, &owner, Method::GET, &path, Value::Null).await,
            status,
            code,
        )
        .await;
    }
    assert_problem(
        request(
            &server,
            &owner,
            Method::GET,
            &by_key(&knowledge_key(99)),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_entry_comments(&server, &owner).await;
}

async fn assert_entry_comments(server: &Server, owner: &Value) {
    let ordinary_path = "K-03/comments/3";
    let ordinary = seed(server, owner, ordinary_path).await;
    assert_eq!(
        without_health_fields(
            read(server, owner, &resource(&knowledge_path(), ordinary_path)).await
        ),
        ordinary
    );
    let path = resource(&by_key("k-1"), "comments");
    let first = add_comment(server, owner, &path, json!({"body":"Review the handoff."})).await;
    let key = Uuid::now_v7().to_string();
    let posted = idempotency::send(
        server,
        owner,
        (Method::POST, &path, &key),
        json!({"body":"Check password=secret12","reply_to":first["number"]}),
    )
    .await;
    assert_eq!(posted.status(), StatusCode::CREATED);
    let posted: Value = posted.json().await.unwrap();
    assert_eq!(posted["removed"].as_array().unwrap().len(), 1);
    assert_eq!(
        posted["comment"]["body"],
        "Check password=[secret removed by Lorebay]"
    );
    let canonical = resource(&by_key("K-1"), "comments");
    assert_eq!(
        list_page(server, owner, &canonical, &[]).await["items"][1],
        posted["comment"]
    );
    let item = format!("{canonical}/2");
    let edited = request(
        server,
        owner,
        Method::PATCH,
        &item,
        json!({"body":"The handoff is ready."}),
    )
    .await;
    assert_eq!(edited.status(), StatusCode::OK);
    let edited: Value = edited.json().await.unwrap();
    for field in ["number", "thread", "version"] {
        assert_eq!(edited["comment"][field], posted["comment"][field]);
    }
    let deleted = request(server, owner, Method::DELETE, &item, Value::Null).await;
    assert_eq!(deleted.status(), StatusCode::OK);
    assert_eq!(
        list_page(server, owner, &canonical, &[]).await["items"],
        json!([first])
    );
}

#[tokio::test]
async fn read_knowledge_entry_fails_when_caller_is_not_in_space() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    seed(&server, &owner, "Guide").await;
    let bob = login(&server, "bob").await;
    assert_problem(
        list_response(&resource(&knowledge_path(), "rules"), &server, &bob, &[]).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for method in [Method::GET, Method::PATCH, Method::DELETE] {
        let target = if method == Method::DELETE {
            format!("{}?version=1", by_key(&knowledge_key(1)))
        } else {
            by_key(&knowledge_key(1))
        };
        assert_problem(
            request(
                &server,
                &bob,
                method,
                &target,
                json!({"version":1,"content":"Denied"}),
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    assert_problem(
        list_response(&knowledge_path(), &server, &bob, &[]).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    space_member(&server, &owner, Method::POST, "viewer").await;
    let viewer = authorize_for(&server, &bob, "Viewer").await;
    let empty = list_page(&server, &bob, &resource(&knowledge_path(), "rules"), &[]).await;
    assert_eq!(
        empty["usage"],
        json!({"count":0,"share":0,"line":"0 Rules · 0% of the Rules limit · set by Lorebay"})
    );
    assert_eq!(empty["items"], json!([]));
    assert_eq!(
        read(&server, &viewer, &by_key(&knowledge_key(1))).await["content"],
        "Content"
    );
    assert_eq!(
        list(&server, &bob, &knowledge_path()).await[0]["key"],
        knowledge_key(1)
    );
}

#[tokio::test]
async fn list_knowledge_returns_entries_and_next_level_prefixes() {
    let (server, owner) = setup().await;
    let space = active_team_identity(&server);
    let mut ids = Vec::new();
    let mut links = Vec::new();
    for name in [
        "a.md",
        "deploy/one.md",
        "deploy/deep/two.md",
        "deploy-old/other.md",
        "z.md",
    ] {
        let seeded = seed(&server, &owner, name).await;
        ids.push(seeded["id"].clone());
        links.push(seeded["short_link"].clone());
    }
    let root = list(&server, &owner, &knowledge_path()).await;
    assert_eq!(
        root,
        json!([
            {"id":ids[0],"path":"a.md","name":"A.md","key":knowledge_key(1),"short_link":links[0],"summary":"Summary","space":space},
            {"path":"deploy-old/","name":"Deploy old","short_link":null,"space":space},
            {"path":"deploy/","name":"Deploy","short_link":null,"space":space},
            {"id":ids[4],"path":"z.md","name":"Z.md","key":knowledge_key(5),"short_link":links[4],"summary":"Summary","space":space}
        ])
    );
    let prefix = root[2]["path"].as_str().unwrap();
    let level = list_page(&server, &owner, &knowledge_path(), &[("prefix", prefix)]).await;
    assert_eq!(
        level["items"],
        json!([
            {"path":"deploy/deep/","name":"Deep","short_link":null,"space":space},
            {"id":ids[1],"path":"deploy/one.md","name":"One.md","key":knowledge_key(2),"short_link":links[1],"summary":"Summary","space":space}
        ])
    );
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[("prefix", "DEPLOY")]).await,
        level
    );
    let deeper = list_page(
        &server,
        &owner,
        &knowledge_path(),
        &[("prefix", level["items"][0]["path"].as_str().unwrap())],
    )
    .await;
    assert_eq!(deeper["items"][0]["key"], knowledge_key(3));
    delete(&server, &owner, &by_key(&knowledge_key(3))).await;
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[("prefix", prefix)]).await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for prefix in ["\u{77e5}\u{8bc6}", "\u{0130}"] {
        unicode_level(&server, &owner, prefix).await;
    }
}

#[tokio::test]
async fn list_knowledge_merges_levels_that_differ_only_in_case() {
    let (server, owner) = setup().await;
    let space = active_team_identity(&server);
    for name in ["Deploy/Sub/one", "deploy/sub/two", "DEPLOY/Other/three"] {
        seed(&server, &owner, name).await;
    }
    assert_eq!(
        list(&server, &owner, &knowledge_path()).await,
        json!([{"path":"Deploy/","name":"Deploy","short_link":null,"space":space}])
    );
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[("prefix", "deploy/")]).await["items"],
        json!([{"path":"DEPLOY/Other/","name":"Other","short_link":null,"space":space},{"path":"Deploy/Sub/","name":"Sub","short_link":null,"space":space}])
    );
    delete(&server, &owner, &by_key(&knowledge_key(1))).await;
    assert_eq!(
        list(&server, &owner, &knowledge_path()).await,
        json!([{"path":"deploy/","name":"Deploy","short_link":null,"space":space}])
    );
}

#[tokio::test]
async fn list_knowledge_follows_cursor_through_level() {
    let path = knowledge_path();
    let (server, owner) = setup().await;
    for name in ["D", "b/first", "b/second", "C", "a"] {
        seed(&server, &owner, name).await;
    }
    let rows = walk(&server, &owner, &path, "1", 4).await;
    assert_eq!(
        rows.iter()
            .map(|row| row["path"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["a", "b/", "C", "D"]
    );
    let page = list_page(&server, &owner, &path, &[("limit", "1")]).await;
    let cursor = page["next_cursor"].as_str().unwrap();
    for extra in [("prefix", "b/"), ("keyword", "first")] {
        assert_problem(
            list_response(&path, &server, &owner, &[("cursor", cursor), extra]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    let page = list_page(&server, &owner, &path, &[("prefix", "B/"), ("limit", "1")]).await;
    let cursor = page["next_cursor"].as_str().unwrap();
    let next = list_page(
        &server,
        &owner,
        &path,
        &[("prefix", "b"), ("cursor", cursor)],
    )
    .await;
    assert_eq!(next["items"][0]["key"], knowledge_key(3));
    let page = list_page(&server, &owner, &path, &[("keyword", "s"), ("limit", "1")]).await;
    let cursor = page["next_cursor"].as_str().unwrap();
    assert_problem(
        list_response(
            &path,
            &server,
            &owner,
            &[("keyword", "first"), ("cursor", cursor)],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
}

#[tokio::test]
async fn list_knowledge_matches_keyword_in_name_summary_and_content() {
    let (server, owner) = setup().await;
    create(&server, &owner, "deploy/needle", "Other", "Other").await;
    create(&server, &owner, "Summary", "needle", "Other").await;
    create(
        &server,
        &owner,
        "Content",
        "Other",
        "needle \u{77e5}\u{8bc6}",
    )
    .await;
    seed(&server, &owner, "Unrelated").await;
    keyword_pages(&server, &owner, "NEEDLE", 3).await;
    let chinese = list_page(
        &server,
        &owner,
        &knowledge_path(),
        &[("keyword", "\u{77e5}\u{8bc6}")],
    )
    .await;
    assert_eq!(chinese["items"][0]["key"], knowledge_key(3));
    assert_eq!(chinese["items"].as_array().unwrap().len(), 1);
    for keyword in [
        "Bad\0keyword".to_owned(),
        "".to_owned(),
        " ".to_owned(),
        "a".repeat(201),
    ] {
        assert_problem(
            list_response(&knowledge_path(), &server, &owner, &[("keyword", &keyword)]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}

#[tokio::test]
async fn list_knowledge_matches_keyword_literally_when_it_holds_wildcards() {
    let (server, owner) = setup().await;
    create(&server, &owner, "literal", "A%_B\\", "Exact phrase").await;
    create(&server, &owner, "wildcards", "AxxB/", "Exact other phrase").await;
    for keyword in ["%", "_", "\\", "a%_b\\"] {
        let page = list_page(&server, &owner, &knowledge_path(), &[("keyword", keyword)]).await;
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["key"], knowledge_key(1));
    }
}

#[tokio::test]
async fn list_knowledge_searches_a_folder_when_q_is_given() {
    let (server, owner) = setup().await;
    create(&server, &owner, "deploy/Guide", "Other", "needle").await;
    create(&server, &owner, "Guide", "Other", "needle").await;
    let folder = [("q", "needle"), ("folder", "Deploy")];
    let page = list_page(&server, &owner, &knowledge_path(), &folder).await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["snippet"], "needle");
    let both = [("q", "needle"), ("keyword", "needle")];
    assert_problem(
        list_response(&knowledge_path(), &server, &owner, &both).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
}

#[tokio::test]
async fn list_knowledge_refuses_q_when_knowledge_search_is_off() {
    let server =
        Server::configured(|config| config["release"]["knowledge_search"] = json!(false)).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    assert_problem(
        list_response(&knowledge_path(), &server, &owner, &[("q", "needle")]).await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
}

#[tokio::test]
async fn list_knowledge_ignores_prior_versions_and_deleted_entries_when_searching() {
    let (server, owner) = setup().await;
    create(&server, &owner, "first", "needle", "needle").await;
    create(&server, &owner, "second", "needle", "needle").await;
    change(
        &server,
        &owner,
        &by_key(&knowledge_key(1)),
        json!({"content":"New", "summary":"New"}),
    )
    .await;
    delete(&server, &owner, &by_key(&knowledge_key(2))).await;
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[("keyword", "needle")]).await["items"],
        json!([])
    );
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[("keyword", "new")]).await["items"][0]["key"],
        knowledge_key(1)
    );
    assert_eq!(
        list_page(&server, &owner, &namespace_space_path("team"), &[]).await["counts"]["knowledge"],
        1
    );
}

#[tokio::test]
async fn list_knowledge_fails_when_prefix_and_keyword_are_both_given() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "deploy/Guide").await;
    assert_problem(
        list_response(
            &knowledge_path(),
            &server,
            &owner,
            &[("prefix", "deploy"), ("keyword", "Guide")],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    for prefix in ["deploy//", "/", "../deploy"] {
        assert_problem(
            list_response(&knowledge_path(), &server, &owner, &[("prefix", prefix)]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    assert_eq!(
        list(&server, &owner, &knowledge_path()).await,
        json!([{"path":"deploy/","name":"Deploy","short_link":null,"space":active_team_identity(&server)}])
    );
}

#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn assert_keyed_knowledge_writes(server: &Server, owner: &Value) {
    let collection = format!("{}/knowledge", namespace_space_path("team"));
    let (created, _) = idempotency::replay(
        server,
        owner,
        (Method::POST, &collection),
        (
            json!({"path":"Keyed guide", "summary":"Summary", "content":"password=secret12"}),
            Some(json!({"path":"Other guide", "summary":"Summary", "content":"Content"})),
        ),
        StatusCode::CREATED,
    )
    .await;
    let path = format!("{collection}/{}", created["key"].as_str().unwrap());
    idempotency::replay(
        server,
        owner,
        (Method::PATCH, &path),
        (
            json!({"version":1,"summary":"Changed"}),
            Some(json!({"version":1,"summary":"Changed","name":null})),
        ),
        StatusCode::OK,
    )
    .await;
    let (_, move_key) = idempotency::replay(
        server,
        owner,
        (Method::POST, &format!("{path}/move")),
        (
            json!({"version":2,"to":"Moved keyed"}),
            Some(json!({"version":2,"to":"Other"})),
        ),
        StatusCode::OK,
    )
    .await;
    assert_problem(
        idempotency::send(
            server,
            owner,
            (
                Method::POST,
                &format!("{collection}/Missing%20guide/move"),
                &move_key,
            ),
            json!({"version":2,"to":"Moved keyed"}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(
        idempotency::send(
            server,
            owner,
            (
                Method::POST,
                &format!("{collection}/Keyed%20guide/move"),
                &move_key,
            ),
            json!({"version":2,"to":"Moved keyed"}),
        )
        .await
        .status(),
        StatusCode::OK
    );
    idempotency::replay(
        server,
        owner,
        (Method::DELETE, &format!("{path}?version=3")),
        (Value::Null, None),
        StatusCode::OK,
    )
    .await;
    idempotency::replay(
        server,
        owner,
        (Method::POST, &format!("{path}/restore")),
        (
            json!({"version":4,"from":1}),
            Some(json!({"version":4,"from":2})),
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        list_page(server, owner, &format!("{path}/history"), &[]).await["items"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let free = uuid::Uuid::now_v7().to_string();
    assert_problem(
        idempotency::send(
            server,
            owner,
            (Method::PATCH, &path, &free),
            json!({"version":99,"summary":"After refusal"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.version_changed",
    )
    .await;
    assert_eq!(
        idempotency::send(
            server,
            owner,
            (Method::PATCH, &path, &free),
            json!({"version":5,"summary":"After refusal"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    space_member(server, owner, Method::POST, "contributor").await;
    space_member(server, owner, Method::PATCH, "admin").await;
    let bob = login(server, "bob").await;
    let body = json!({"version":6,"content":"password=secret12"});
    let (mut first_patch, key) = idempotency::replay(
        server,
        &bob,
        (Method::PATCH, &path),
        (body.clone(), None),
        StatusCode::OK,
    )
    .await;
    first_patch.as_object_mut().unwrap().remove("removed_text");
    space_member(server, owner, Method::PATCH, "contributor").await;
    let replayed =
        idempotency::send(server, &bob, (Method::PATCH, &path, &key), body.clone()).await;
    assert_eq!(replayed.status(), StatusCode::OK);
    assert_eq!(replayed.json::<Value>().await.unwrap(), first_patch);
    space_member(server, owner, Method::PATCH, "viewer").await;
    assert_problem(
        idempotency::send(server, &bob, (Method::PATCH, &path, &key), body).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    space_member(server, owner, Method::PATCH, "admin").await;
    let (body, key) = assert_keyed_rule(server, &bob, &path).await;
    space_member(server, owner, Method::PATCH, "contributor").await;
    let replayed = idempotency::send(
        server,
        &bob,
        (Method::POST, &resource(&path, "rule"), &key),
        body.clone(),
    )
    .await;
    assert_eq!(replayed.status(), StatusCode::OK);
    space_member(server, owner, Method::PATCH, "viewer").await;
    assert_problem(
        idempotency::send(
            server,
            &bob,
            (Method::POST, &resource(&path, "rule"), &key),
            body,
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
}

async fn assert_keyed_rule(server: &Server, caller: &Value, path: &str) -> (Value, String) {
    let version = read(server, caller, path).await["version"].clone();
    let body = json!({"version":version,"rule":true});
    let route = resource(path, "rule");
    let key = uuid::Uuid::now_v7().to_string();
    let first = helpers::body(
        idempotency::send(server, caller, (Method::POST, &route, &key), body.clone()).await,
        StatusCode::OK,
    )
    .await;
    let repeated = helpers::body(
        idempotency::send(server, caller, (Method::POST, &route, &key), body.clone()).await,
        StatusCode::OK,
    )
    .await;
    let mut expected = first.clone();
    expected["rules_before"] = first["rules_after"].clone();
    let share = first["rules_after"]["share"].as_u64().unwrap();
    expected["effect"] = json!(format!(
        "every agent reads this at session start · Rules limit {share}% → {share}%"
    ));
    assert_eq!(repeated, expected);
    assert_eq!(
        read(server, caller, path).await["version"],
        first["version"]
    );
    assert_problem(
        idempotency::send(
            server,
            caller,
            (Method::POST, &route, &key),
            json!({"version":version,"rule":false}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    assert_rule_replay_reads_current(server, caller, path, (&body, &key)).await;
    (body, key)
}

async fn assert_rule_replay_reads_current(
    server: &Server,
    caller: &Value,
    path: &str,
    (body, key): (&Value, &str),
) {
    change(server, caller, path, json!({"content":"Revised Rule"})).await;
    let unmarked = mark(server, caller, path, false).await;
    let repeated = helpers::body(
        idempotency::send(
            server,
            caller,
            (Method::POST, &resource(path, "rule"), key),
            body.clone(),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(repeated["id"], unmarked["id"]);
    assert_eq!(repeated["version"], unmarked["version"]);
    assert_eq!(repeated["content"], "Revised Rule");
    assert_eq!(repeated["rule"], false);
    assert!(repeated.get("rule_notice").is_none());
    assert_eq!(repeated["rules_before"], repeated["rules_after"]);
    assert_eq!(
        read(server, caller, path).await["version"],
        unmarked["version"]
    );
}

async fn assert_knowledge_text_limits(server: &Server, owner: &Value) {
    for (ch, replacement) in [("a", "b"), ("🚀", "é")] {
        let name = format!("Guide-{ch}");
        let content = ch.repeat(CONTENT_LIMIT);
        let created = create(server, owner, &name, ch, &content).await;
        assert_eq!(created["summary"], ch);
        assert_eq!(created["content"], content);
        let path = by_key(created["key"].as_str().unwrap());
        assert_eq!(
            without_health_fields(read(server, owner, &path).await),
            created
        );
        let summary = ch.repeat(120);
        let content = format!("{replacement}{}", ch.repeat(CONTENT_LIMIT - 1));
        let changed = change(
            server,
            owner,
            &path,
            json!({"summary":summary,"content":content}),
        )
        .await;
        assert_eq!(changed["summary"], summary);
        assert_eq!(changed["content"], content);
        assert_eq!(
            without_health_fields(read(server, owner, &path).await),
            changed
        );
    }
}

async fn assert_knowledge_body_cap(server: &Server, owner: &Value) {
    for (method, path) in [
        (Method::POST, knowledge_path()),
        (Method::PATCH, by_key(&knowledge_key(1))),
    ] {
        let body = padded_body(
            json!({"path":"Guide","summary":"Summary","content":"a".repeat(CONTENT_LIMIT)})
                .to_string(),
            ENTRY_BODY_LIMIT + 1,
        );
        assert_problem(
            raw(server, owner, method, &path, body).await,
            StatusCode::PAYLOAD_TOO_LARGE,
            "validation.payload_too_large",
        )
        .await;
    }
    let body = padded_body(
        json!({"name":"Space"}).to_string(),
        lorebay_http::HttpLimits::default().body_limit + 1,
    );
    assert_problem(
        raw(
            server,
            owner,
            Method::POST,
            &namespace_path("/spaces"),
            body,
        )
        .await,
        StatusCode::PAYLOAD_TOO_LARGE,
        "validation.payload_too_large",
    )
    .await;
    assert_eq!(
        read(server, owner, &by_key(&knowledge_key(1))).await["version"],
        1
    );
}

#[tokio::test]
async fn short_link_of_removed_entry_says_who_removed_it() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Guide").await;
    let short_link = entry["short_link"].as_str().unwrap().to_owned();
    let token = short_link.rsplit_once('/').unwrap().1;
    delete(&server, &owner, &by_key(entry["key"].as_str().unwrap())).await;
    let alice = create_password_session_for(&server, "alice", DEVICE_A).await;
    for suffix in ["", "?r=1"] {
        let response = browser_request(
            &server,
            &alice,
            Method::GET,
            &format!("/v1/namespaces/team/links/{token}{suffix}"),
        )
        .send()
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{suffix}");
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["id"], entry["id"]);
        if suffix == "?r=1" {
            assert_eq!(body["version"], 1);
            assert_eq!(body["latest_version"], 2);
        }
        let notice = body["notice"].as_str().unwrap();
        let rest = notice
            .strip_prefix("Removed by alice · ")
            .expect("notice should name the remover");
        assert!(!rest.is_empty() && !rest.contains(','), "{notice}");
    }
    let agent = authorize_for(&server, &owner, "Link agent").await;
    let unknown = call_error(
        &server,
        &agent,
        "get_link",
        json!({"link": short_link.replace(token, "zzzzzzzz")}),
    )
    .await;
    let removed = call_error(&server, &agent, "get_link", json!({"link": short_link})).await;
    assert_eq!(removed, unknown);
    server.stop().await;
}

#[tokio::test]
async fn title_only_edit_records_version_and_refuses_stale_change() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let bob = login(&server, "bob").await;
    seed(&server, &owner, "Guide").await;
    let titled = change(
        &server,
        &owner,
        &format!("{}/Guide", knowledge_path()),
        json!({"name":"Partner pricing"}),
    )
    .await;
    assert_eq!(titled["version"], 2);
    assert_eq!(titled["name"], "Partner pricing");
    let history = list(
        &server,
        &owner,
        &resource(&by_key(&knowledge_key(1)), "history"),
    )
    .await;
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert_eq!(history[0]["previous_name"], "Guide");
    assert!(history[0].get("previous_path").is_none());
    assert!(history[1].get("previous_name").is_none());
    let conflict = assert_problem(
        request(
            &server,
            &bob,
            Method::PATCH,
            &format!("{}/Guide", knowledge_path()),
            json!({"version":1,"summary":"Stale"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.version_changed",
    )
    .await;
    assert!(conflict["detail"].as_str().unwrap().contains("version 2"));
    server.stop().await;
}

#[tokio::test]
async fn lowering_knowledge_entry_applies_waiting_proposal_and_allows_rollbacks() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let long = "a".repeat(20_000);
    create(&server, &owner, "Guide", "Guide", &long).await;
    let guide = resource(&knowledge_path(), "Guide");
    change(&server, &owner, &guide, json!({"content": "v2 short"})).await;
    let waiting = request_helpers::submit(
        &server,
        &bob,
        json!({"action": "create", "path": "Large", "summary": "Long", "content": "L".repeat(20_000)}),
    )
    .await;
    let waiting_key = waiting["key"].as_str().unwrap().to_owned();
    let directory = server.stop().await;
    let server = Server::restart_with_users_configured(
        directory,
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| {
            config["texts"]["knowledge_entry"] = json!(1_000);
        },
    )
    .await;
    request_helpers::approve(&server, &owner, &waiting_key).await;
    assert_eq!(
        read(&server, &owner, &resource(&knowledge_path(), "Large")).await["content"],
        "L".repeat(20_000)
    );
    assert_eq!(roll_back(&server, &owner, &guide, 1).await["content"], long);
    change(&server, &owner, &guide, json!({"content": "v4 short"})).await;
    let restore = request(
        &server,
        &bob,
        Method::POST,
        &resource(&guide, "restore"),
        json!({"from": 1, "version": 4}),
    )
    .await;
    let restore_key = assert_contributor_proposal(&server, &owner, restore, "change").await["key"]
        .as_str()
        .unwrap()
        .to_owned();
    request_helpers::approve(&server, &owner, &restore_key).await;
    assert_eq!(read(&server, &owner, &guide).await["content"], long);
    server.stop().await;
}

#[tokio::test]
async fn lowering_knowledge_entry_keeps_merged_proposal_over_limit() {
    let (server, owner) = setup().await;
    let mid = "middle\n".repeat(12);
    let initial = format!("{}\n{mid}{}", "a".repeat(400), "z".repeat(400));
    create(&server, &owner, "Doc", "Doc", &initial).await;
    let doc = resource(&knowledge_path(), "Doc");
    let proposed = format!("{}\n{mid}{}", "a".repeat(400), "Z".repeat(650));
    let waiting = request_helpers::submit(
        &server,
        &owner,
        json!({"action": "change", "version": 1, "target_path": "Doc", "content": proposed}),
    )
    .await;
    let key = waiting["key"].as_str().unwrap().to_owned();
    let edited = format!("{}\n{mid}{}", "A".repeat(500), "z".repeat(400));
    let directory = server.stop().await;
    let server = Server::restart_with_users_configured(
        directory,
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| {
            config["texts"]["knowledge_entry"] = json!(1_000);
        },
    )
    .await;
    change(&server, &owner, &doc, json!({"content": edited})).await;
    let merged = format!("{}\n{mid}{}", "A".repeat(500), "Z".repeat(650));
    let review = request_helpers::read(&server, &owner, &key).await;
    assert_eq!(review["proposals"][0]["outdated"], false);
    assert_eq!(review["proposals"][0]["new_content"], merged);
    request_helpers::approve(&server, &owner, &key).await;
    assert_eq!(read(&server, &owner, &doc).await["content"], merged);
    server.stop().await;
}
