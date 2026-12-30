use crate::comments::{add as add_comment, server_with_comments};
use crate::helpers as api_helpers;
use crate::helpers::done_result;
use crate::idempotency;
use crate::previews::ready_state;
use crate::requests::person_requests::helpers as request_helpers;

use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Query};
use serde_json::{Value, json};
use tokio::task::yield_now;
use tokio::time::{Duration, sleep, timeout};
use uuid::Uuid;

use crate::tasks::helpers::space_member;
use api_helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem, authorize_for,
    create_password_session_ok, create_space, grant_org_admin, knowledge_key, list, list_page,
    list_response, login, namespace_path, namespace_space_path, request, two_people, walk,
};

use helpers::*;

mod erase;
mod health;
pub(crate) mod helpers;
mod identification;

#[tokio::test]
async fn waiting_knowledge_file_preview_stays_out_of_shared_audit() {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["audit"] = json!(true),
    )
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    grant_org_admin(&server, &owner, TEST_USERNAME).await;
    let entry = seed(&server, &owner, "Guide").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let contributor = login(&server, "bob").await;
    let path = resource(&by_key(entry["key"].as_str().unwrap()), "attach");
    let response = request(
        &server,
        &contributor,
        Method::POST,
        &path,
        json!({
            "version":1,"name":"photo.png","encoding":"base64",
            "content":BASE64_STANDARD.encode(include_bytes!("../fixtures/photo.png")),
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let uploaded: Value = response.json().await.unwrap();
    let file = &uploaded["file"]["id"];
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let preview = ready_state(&server, &browser, file.as_str().unwrap()).await;
    assert_eq!(preview["state"], "ready");
    let later = seed(&server, &owner, "Later guide").await;
    let audit = audit_page_after(&server, &owner, &later["id"]).await;
    assert!(audit.iter().all(|event| event["target"]["id"] != *file));
    server.stop().await;
}

async fn audit_page_after(server: &Server, reader: &Value, target: &Value) -> Vec<Value> {
    timeout(TEST_TIMEOUT, async {
        loop {
            let page = list_page(
                server,
                reader,
                "/v1/namespaces/team/audit-events",
                &[("limit", "100")],
            )
            .await;
            let items = page["items"].as_array().unwrap();
            if items.iter().any(|event| event["target"]["id"] == *target) {
                return items.clone();
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn removing_an_entry_refuses_its_unfinished_upload_and_releases_the_reservation() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Guide").await;
    let path = by_key(entry["key"].as_str().unwrap());
    let response = request(
        &server,
        &owner,
        Method::POST,
        &resource(&path, "attach"),
        json!({"version":1,"name":"note.txt","size":4}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let store: Value = response.json().await.unwrap();
    api_helpers::upload_ok(&server, &owner, &store, "note").await;
    let removal = format!("{path}?version=1");
    let response = request(&server, &owner, Method::DELETE, &removal, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    let url = format!("{}&sent=4", store["upload"].as_str().unwrap());
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = server
            .client
            .post(&url)
            .bearer_auth(owner["access_token"].as_str().unwrap())
            .header("Idempotency-Key", &key)
            .send()
            .await
            .unwrap();
        assert_problem(response, StatusCode::CONFLICT, "knowledge.entry_removed").await;
    }
    // An ended store holds no reservation.
    let database = server.open_database().await;
    let store_row = database
        .query_one(
            &Query::select()
                .column(Alias::new("end_code"))
                .from(Alias::new("space_agent_file_version"))
                .to_owned(),
        )
        .await
        .unwrap()
        .unwrap();
    let code: Option<String> = store_row.try_get("", "end_code").unwrap();
    assert_eq!(code.as_deref(), Some("knowledge.entry_removed"));
    database.close().await.unwrap();
    server.stop().await;
}

#[tokio::test]
async fn repeating_an_attach_answers_with_the_version_it_made() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Guide").await;
    let path = by_key(entry["key"].as_str().unwrap());
    change(&server, &owner, &path, json!({"content":"Revised"})).await;
    erase_version(&server, &owner, &path, 2).await;
    let attach_path = resource(&path, "attach");
    let key = Uuid::now_v7().to_string();
    let body = json!({
        "version":1,"name":"note.txt","encoding":"base64",
        "content":BASE64_STANDARD.encode("note"),
    });
    let attach = async || {
        let call = (Method::POST, attach_path.as_str(), key.as_str());
        let response = idempotency::send(&server, &owner, call, body.clone()).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        response.json::<Value>().await.unwrap()
    };
    assert_eq!(attach().await["version"], 3);
    assert_eq!(attach().await["version"], 3);
    erase_version(&server, &owner, &path, 3).await;
    assert_eq!(attach().await["version"], 1);
    server.stop().await;
}

#[tokio::test]
async fn an_inline_attach_may_be_larger_than_an_entry_text_body() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Guide").await;
    let path = resource(&by_key(entry["key"].as_str().unwrap()), "attach");
    let file = "a".repeat(ENTRY_BODY_LIMIT);
    let body = json!({"version":1,"name":"note.txt","encoding":"utf-8","content":file});
    let response = request(&server, &owner, Method::POST, &path, body).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    server.stop().await;
}

#[tokio::test]
async fn an_approval_refused_for_a_taken_name_leaves_the_attached_file_waiting() {
    let users = [TEST_USERNAME, "bob", "carol"].map(|name| (name, TEST_PASSWORD));
    let server = Server::configured_with_users(&users, |_| {}).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let entry = seed(&server, &owner, "Guide").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let space = namespace_space_path("team");
    let member = json!({"person":"carol","role":"viewer"});
    let members = format!("{space}/members");
    let response = request(&server, &owner, Method::POST, &members, member).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let storage = format!("{space}/files/storage");
    let before = list_page(&server, &owner, &storage, &[]).await["total"].clone();
    let attachment = attach_and_rename(&server, &entry, "Renamed").await;
    seed(&server, &owner, "Renamed").await;
    let key = attachment["requests"][0]["key"].as_str().unwrap();

    let waiting = request_helpers::read(&server, &owner, key).await;
    let proposal = waiting["proposals"][0]["id"].as_str().unwrap();
    let decision = request_helpers::proposal_path(&server, proposal).await;
    let decision = format!("{decision}/approve");
    let call = Uuid::now_v7().to_string();
    let call = (Method::POST, decision.as_str(), call.as_str());
    let hash = json!({"hash":waiting["proposals"][0]["hash"]});
    let response = idempotency::send(&server, &owner, call, hash).await;
    assert_problem(response, StatusCode::CONFLICT, "knowledge.path_taken").await;

    let viewer = login(&server, "carol").await;
    let found = read(&server, &viewer, &by_key(entry["key"].as_str().unwrap())).await;
    assert_eq!(found["files"], json!([]));
    let file = format!(
        "{space}/files/{}",
        attachment["file"]["key"].as_str().unwrap()
    );
    let response = request(&server, &viewer, Method::GET, &file, Value::Null).await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    request_helpers::reject(&server, &owner, key).await;
    let after = list_page(&server, &owner, &storage, &[]).await;
    assert_eq!(after["total"], before);
    server.stop().await;
}

/// Bob proposes a file on the entry and renames the entry in the same change.
async fn attach_and_rename(server: &Server, entry: &Value, name: &str) -> Value {
    let contributor = login(server, "bob").await;
    let path = resource(&by_key(entry["key"].as_str().unwrap()), "attach");
    let body = json!({"version":1,"name":"note.txt","encoding":"utf-8","content":"Note"});
    let response = request(server, &contributor, Method::POST, &path, body).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let attachment: Value = response.json().await.unwrap();
    let revisions = format!(
        "{}/requests/{}/revisions",
        namespace_space_path("team"),
        attachment["requests"][0]["id"].as_str().unwrap()
    );
    let revision = json!({
        "proposal_id":attachment["requests"][0]["proposals"][0]["id"], "path":name,
    });
    let response = request(server, &contributor, Method::POST, &revisions, revision).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    attachment
}

async fn erase_version(server: &Server, owner: &Value, path: &str, version: i64) {
    let path = format!("{path}/versions/{version}");
    let confirmed = json!({"confirm":true,"name":"Guide"});
    let response = request(server, owner, Method::DELETE, &path, confirmed).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn rule_knowledge_keeps_marked_versions_and_releases_capacity() {
    let server = Server::configured(|config| {
        config["audit"] = json!(true);
        config["texts"]["rules"] = json!(10_099);
    })
    .await;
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
    let second = create(&server, &owner, "Second", "Second", &"x".repeat(3099)).await;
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
        json!([{"id":second["id"],"key":second["key"],"short_link":second["short_link"],"path":second["path"],"name":second["name"],"share":31}])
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
    let extra = create(server, owner, "Extra", "Extra", &"x".repeat(10_100)).await;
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
        let left = if needed == 101 { 0 } else { 69 };
        assert_eq!(
            problem["detail"],
            format!("This Rule needs {needed}% of the Rules limit; {left}% is left.")
        );
        assert_eq!(read(server, owner, path).await["version"], 3);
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
async fn roll_back_knowledge_entry_restores_deleted_entry_as_new_version() {
    let (server, owner) = setup().await;
    let first = seed(&server, &owner, "K-99.txt").await;
    let marked = mark(&server, &owner, &by_key(&knowledge_key(1)), true).await;
    let deleted = delete(&server, &owner, &by_key(&knowledge_key(1))).await;
    let rolled = roll_back(&server, &owner, &by_key(&knowledge_key(1)), 1).await;
    assert_eq!(rolled["version"], 4);
    assert_eq!(rolled["provenance"]["put_back"]["from_version"], 1);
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
async fn create_knowledge_entry_fails_when_content_exceeds_size_limit() {
    let server = Server::configured(|config| {
        config["files"]["advanced"]["inline_upload"] = json!("64KiB");
    })
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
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
async fn move_knowledge_reports_redirecting_entries_and_distinct_event() {
    let server = Server::configured(|config| config["audit"] = json!(true)).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    grant_org_admin(&server, &owner, "alice").await;
    let entry = seed(&server, &owner, "Guide").await;
    let path = by_key(entry["key"].as_str().unwrap());
    let moved = change(&server, &owner, &path, json!({"path":"docs/guide"})).await;
    assert!(moved.get("effect").is_none());
    create(&server, &owner, "index", "Index", "[Guide](entry:Guide)").await;
    let source = create(
        &server,
        &owner,
        "start",
        "Start",
        "[Guide](entry:docs/guide)",
    )
    .await;
    let moved = change(&server, &owner, &path, json!({"path":"docs/start"})).await;
    assert_eq!(
        moved["effect"],
        "2 entries link here; their links redirect to the new path."
    );
    delete(&server, &owner, &by_key(source["key"].as_str().unwrap())).await;
    let moved = change(&server, &owner, &path, json!({"path":"docs/current"})).await;
    assert_eq!(
        moved["effect"],
        "1 entry links here; its links redirect to the new path."
    );
    change(&server, &owner, &path, json!({"content":"Revised guide"})).await;
    let audit = timeout(TEST_TIMEOUT, async {
        loop {
            let page = list_page(&server, &owner, "/v1/namespaces/team/audit-events", &[]).await;
            let items = page["items"].as_array().unwrap();
            if items.iter().any(|item| item["kind"] == "knowledge.edited") {
                break page;
            }
            yield_now().await;
        }
    })
    .await
    .unwrap();
    let items = audit["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .filter(|item| item["kind"] == "knowledge.moved")
            .count(),
        3
    );
    assert_eq!(
        items
            .iter()
            .filter(|item| item["kind"] == "knowledge.edited")
            .count(),
        1
    );
    server.stop().await;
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
            StatusCode::CONFLICT,
            "knowledge.entry_removed",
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
    let attachment = json!({"version":1,"name":"note.txt","content":"Note","encoding":"utf-8"});
    let body = padded_body(attachment.to_string(), ENTRY_BODY_LIMIT + 1);
    let path = resource(&by_key(&knowledge_key(1)), "attach");
    assert_problem(
        raw(server, owner, Method::POST, &path, body).await,
        StatusCode::PAYLOAD_TOO_LARGE,
        "validation.payload_too_large",
    )
    .await;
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
