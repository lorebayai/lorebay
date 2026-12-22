use std::io::{Cursor, Read};
use std::iter::once;
use std::slice::from_ref;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::decode_task_id;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
};
use reqwest::{Method, RequestBuilder, StatusCode};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{
    ConnectionTrait, DbBackend, SqliteTransactionMode, TransactionOptions, TransactionSession,
    TransactionTrait, TryGetable,
};
use serde_json::{Value, json};
use tokio::time::{Duration, sleep, timeout};
use uuid::Uuid;
use zip::ZipArchive;

use super::agents::agent_files::helpers::{complete, registration};
use super::comments::add;
use super::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem, authorize_for,
    create_password_session_ok, create_space, done_result, list_page, login, namespace_path,
    namespace_space_path, password_session, request,
};
use super::idempotency::send as send_keyed;
use super::knowledge::helpers::{by_key, change};
use super::tasks::helpers::{SPACE, append, create, plan, space_member};

const KNOWLEDGE: &str = "# Release notes\n\nRecord the verified choices.\n";
const CONTEXT: &str = "Only in my context";
const PROPOSAL: &str = "Only in the proposal";
const REMOVED_COMMENT_TEXT: &str = "The previous estimate was obsolete.";
const PART: usize = 8 * 1024 * 1024;

#[tokio::test]
async fn create_export_saves_space_zip_for_owner() {
    let (server, owner, agent) = setup_exports().await;
    let data = (0..PART + 10)
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    let (knowledge, task, file) = seed_export(&server, &owner, &agent, &data).await;
    let requests = seed_requests(&server, &owner, (&agent, &task)).await;
    archive_export_space(&server, &owner).await;

    let exports = namespace_path("/exports");
    let body = json!({"space":SPACE});
    let key = Uuid::now_v7().to_string();
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let started = send_keyed(
        &server,
        &browser,
        (Method::POST, &exports, &key),
        body.clone(),
    )
    .await;
    assert_eq!(started.status(), StatusCode::CREATED);
    let started = done_result(started.json().await.unwrap());
    assert_eq!(started["state"], "running");
    let id = started["id"].as_str().unwrap();
    let path = format!("{exports}/{id}");
    let ready = ready_export(&server, &owner, &path).await;
    assert_eq!(ready["progress"], Value::Null);
    assert_eq!(
        list_page(&server, &owner, &exports, &[("space", SPACE)]).await,
        ready
    );
    let repeated = send_keyed(&server, &owner, (Method::POST, &exports, &key), body).await;
    assert_eq!(repeated.status(), StatusCode::CREATED);
    assert_eq!(done_result(repeated.json().await.unwrap())["id"], id);

    let content = format!("{path}/content");
    let response = browser_request(&server, &browser, Method::GET, &content)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/zip");
    assert!(
        response.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .contains("team-export-")
    );
    let bytes = response.bytes().await.unwrap();
    assert_eq!(ready["size"], bytes.len());
    assert_zip(&bytes, &data, (&knowledge, &task, &file), &requests);

    let ranged = browser_request(&server, &browser, Method::GET, &content)
        .header("range", format!("bytes={}-{}", PART - 2, PART + 2))
        .send()
        .await
        .unwrap();
    assert_eq!(ranged.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        ranged.bytes().await.unwrap().as_ref(),
        &bytes[PART - 2..PART + 3]
    );
    assert_namespace_request_in_zip(&server, &owner, &browser, &requests.0).await;
    server.stop().await;
}

async fn archive_export_space(server: &Server, owner: &Value) {
    let path = format!("{}/archive", namespace_space_path(SPACE));
    let space = record(
        server,
        owner,
        (Method::POST, &path),
        json!({"confirm":true}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(space["state"], "archived");
}

async fn assert_namespace_request_in_zip(
    server: &Server,
    owner: &Value,
    browser: &Value,
    approval: &Value,
) {
    let id = Uuid::parse_str(approval["id"].as_str().unwrap()).unwrap();
    let database = server.open_database().await;
    // Namespace-scoped requests are created through the host interface.
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_person_request"))
                .value(Alias::new("space_id"), None::<Uuid>)
                .value(Alias::new("number"), None::<i64>)
                .value(Alias::new("host_kind"), "test.approval")
                .and_where(Expr::col(Alias::new("id")).eq(id))
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();

    let path = start_keyed_export(server, browser, json!({"org":true})).await;
    ready_export(server, owner, &path).await;
    let bytes = browser_request(server, browser, Method::GET, &format!("{path}/content"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes.as_ref())).unwrap();
    let manifest: Value = serde_json::from_slice(&entry(&mut zip, "manifest.json")).unwrap();
    let json_path = format!("requests/{id}.json");
    let markdown_path = format!("requests/{id}.md");
    assert_eq!(
        manifest["requests"],
        json!([{
            "id": id, "key": id, "token": null, "title": "Ship the release",
            "path": json_path, "markdown_path": markdown_path
        }])
    );
    entry(&mut zip, &json_path);
    entry(&mut zip, &markdown_path);
}

#[tokio::test]
async fn export_drops_erased_duplicate_from_decline() {
    let (server, owner, agent) = setup_exports().await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let bob = login(&server, "bob").await;
    let space = namespace_space_path(SPACE);
    let t1 = create(&server, &agent, SPACE, "First task").await;
    let t1_id = t1["task_id"].as_str().unwrap();
    record(
        &server,
        &agent,
        (Method::POST, &format!("{space}/tasks/{t1_id}/finish")),
        json!({"state":"done","result":{"headline":"First done"}}),
        StatusCode::OK,
    )
    .await;
    let t2 = create(&server, &agent, SPACE, "Second task").await;
    let t2_id = t2["task_id"].as_str().unwrap();
    let t2_key = t2["key"].as_str().unwrap();
    record(
        &server,
        &agent,
        (Method::POST, &format!("{space}/tasks/{t2_id}/finish")),
        json!({"state":"done","review":true,"result":{"headline":"Second done"}}),
        StatusCode::OK,
    )
    .await;
    record(
        &server,
        &bob,
        (Method::POST, &format!("{space}/tasks/{t2_key}/decline")),
        json!({"version":1,"reason":"duplicate","of":t1["key"]}),
        StatusCode::OK,
    )
    .await;

    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let duplicate = t1["key"].as_str().unwrap();
    let sessions = (&owner, &browser);
    assert_exported_decline(&server, sessions, t2_key, Some(duplicate)).await;
    let db = server.open_database().await;
    erase_task_record(&db, t1_id).await;
    let markdown = assert_exported_decline(&server, sessions, t2_key, None).await;
    assert!(!markdown.contains(duplicate));
    db.close().await.unwrap();
    server.stop().await;
}

#[tokio::test]
async fn export_drops_erased_linked_tasks() {
    let (server, owner, agent) = setup_exports().await;
    let space = namespace_space_path(SPACE);
    let t1 = create(&server, &agent, SPACE, "First task").await;
    let t2 = plan(&server, &agent, &t1, "Child task").await;
    let t3 = create(&server, &agent, SPACE, "Duplicate task").await;
    let t1_key = t1["key"].as_str().unwrap();
    record(
        &server,
        &agent,
        (
            Method::POST,
            &format!("{space}/tasks/{}/cancel", t3["key"].as_str().unwrap()),
        ),
        json!({"reason":{"code":"duplicate","words":"Merged","of":t1_key},"confirm":true}),
        StatusCode::OK,
    )
    .await;

    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let sessions = (&owner, &browser);
    let keys = (t2["key"].as_str().unwrap(), t3["key"].as_str().unwrap());
    assert_exported_links(&server, sessions, keys, Some(t1_key)).await;
    let db = server.open_database().await;
    erase_task_record(&db, t1["task_id"].as_str().unwrap()).await;
    assert_exported_links(&server, sessions, keys, None).await;
    db.close().await.unwrap();
    server.stop().await;
}

async fn assert_exported_links(
    server: &Server,
    (owner, browser): (&Value, &Value),
    (child, duplicate_task): (&str, &str),
    target_key: Option<&str>,
) {
    let path = start_keyed_export(server, browser, json!({"space":SPACE})).await;
    ready_export(server, owner, &path).await;
    let (child_json, _) = exported_task(server, browser, &path, Some(child)).await;
    let (dup_json, _) = exported_task(server, browser, &path, Some(duplicate_task)).await;
    assert_eq!(
        child_json["task"]["parent"] == Value::Null,
        target_key.is_none()
    );
    assert_eq!(child_json["task"]["parent"]["key"].as_str(), target_key);
    let reason = target_key.map_or_else(
        || "duplicate".to_owned(),
        |key| format!("duplicate of {key}"),
    );
    assert_eq!(dup_json["task"]["state_reason"], reason.as_str());
    assert_eq!(
        dup_json["task"]["cancel_reason"]["of"] == Value::Null,
        target_key.is_none()
    );
    assert_eq!(
        dup_json["task"]["cancel_reason"]["of"]["key"].as_str(),
        target_key
    );
}

async fn assert_exported_decline(
    server: &Server,
    (owner, browser): (&Value, &Value),
    declined: &str,
    duplicate: Option<&str>,
) -> String {
    let path = start_keyed_export(server, browser, json!({"space":SPACE})).await;
    ready_export(server, owner, &path).await;
    let (result, markdown) = exported_task(server, browser, &path, Some(declined)).await;
    let words = duplicate.map_or_else(
        || "declined: duplicate".to_owned(),
        |key| format!("declined: duplicate of {key}"),
    );
    for verdict in [
        &result["task"]["verdicts"][0],
        &result["results"][0]["verdicts"][0],
    ] {
        assert_eq!(verdict["words"], words.as_str());
        assert_eq!(verdict["decline_of"] == Value::Null, duplicate.is_none());
        assert_eq!(verdict["decline_of"]["key"].as_str(), duplicate);
    }
    let name = result["task"]["verdicts"][0]["by"]["name"]
        .as_str()
        .unwrap();
    assert!(markdown.contains(&format!("- {name}: {words}\n")));
    markdown
}

async fn erase_task_record(db: &(impl ConnectionTrait + TransactionTrait), task_id: &str) {
    let random_id = decode_task_id(task_id).unwrap();
    let row = db
        .query_one(
            Query::select()
                .columns([
                    Alias::new("id"),
                    Alias::new("tenant_id"),
                    Alias::new("space_id"),
                ])
                .from(Alias::new("space_task"))
                .and_where(field("random_id").eq(random_id)),
        )
        .await
        .unwrap()
        .unwrap();
    let id: Uuid = row.try_get("", "id").unwrap();
    let tenant_id: Uuid = row.try_get("", "tenant_id").unwrap();
    let space_id: Uuid = row.try_get("", "space_id").unwrap();
    let tx = begin_export_fixture_write(db).await;
    let registry = ErasureRegistry::new(lorebay_storage::purge_functions(), Vec::new()).unwrap();
    erase(
        &tx,
        &registry,
        &[Erasure {
            scope: Scope {
                kind: ScopeKind::Record,
                id,
            },
            tenant_id: Some(tenant_id),
            space_id: Some(space_id),
            cause: ErasureCause::Erasure,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn setup_exports() -> (Server, Value, Value) {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["identity"]["fresh_sign_in_for"] = json!("15m"),
    )
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Research agent").await;
    (server, owner, agent)
}

fn browser_request(server: &Server, tokens: &Value, method: Method, path: &str) -> RequestBuilder {
    server
        .internal(method, path, "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
}

async fn seed_export(
    server: &Server,
    owner: &Value,
    agent: &Value,
    data: &[u8],
) -> (Value, Value, Value) {
    let space = namespace_space_path(SPACE);
    let knowledge = done_result(
        record(
            server,
            owner,
            (Method::POST, &format!("{space}/knowledge")),
            json!({"path":"handbook/.../release.md","summary":"Release notes","content":KNOWLEDGE}),
            StatusCode::CREATED,
        )
        .await,
    );
    let goal = record(
        server,
        owner,
        (Method::POST, &format!("{space}/goals")),
        json!({
            "title": "Ship release",
            "outcome": "Release is verified",
            "checks": [{"wording": "Output verified"}],
            "due": "2099-12-31",
        }),
        StatusCode::CREATED,
    )
    .await;
    let task = record(
        server,
        agent,
        (Method::POST, &format!("{space}/tasks")),
        json!({"title":"Verify release","goal":goal["key"]}),
        StatusCode::CREATED,
    )
    .await;
    append(server, agent, &task, "Check the output").await;
    let file = upload_file(server, agent, &task, data).await;
    let revised = upload_file(server, agent, &task, b"Revised release report").await;
    assert_eq!(revised["id"], file["id"]);
    assert_eq!(revised["version"], 2);
    let task_id = task["task_id"].as_str().unwrap();
    record(
        server,
        agent,
        (Method::POST, &format!("{space}/tasks/{task_id}/finish")),
        json!({"state":"done","result":{"headline":"Release verified"}}),
        StatusCode::OK,
    )
    .await;
    seed_private_text(server, owner, &space).await;
    (knowledge, task, file)
}

async fn seed_private_text(server: &Server, owner: &Value, space: &str) {
    let context = format!("{space}/personal-context");
    let initial = record(
        server,
        owner,
        (Method::GET, &context),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    record(
        server,
        owner,
        (Method::POST, &context),
        json!({"revision":initial["revision"],"text":CONTEXT}),
        StatusCode::OK,
    )
    .await;
    record(server, owner, (Method::POST, &format!("{space}/knowledge/propose")),
        json!({"proposals":[{"action":"create","path":"pending.md","summary":"Pending","content":PROPOSAL}]}),
        StatusCode::CREATED).await;
}

async fn seed_requests(
    server: &Server,
    owner: &Value,
    (agent, task): (&Value, &Value),
) -> (Value, Value, Value) {
    let people = list_page(server, owner, &namespace_path("/people"), &[]).await;
    let recipient = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == TEST_USERNAME)
        .unwrap();
    let space = namespace_space_path(SPACE);
    let approval = done_result(
        record(
            server,
            agent,
            (Method::POST, &format!("{space}/requests/ask-approval")),
            json!({
                "to": recipient["id"],
                "action": "Ship the release",
                "values": [{"name": "Version", "value": "1.2.3"}],
            }),
            StatusCode::CREATED,
        )
        .await,
    );
    let question = done_result(
        record(
            server,
            agent,
            (Method::POST, &format!("{space}/requests/ask")),
            json!({
                "to": recipient["id"],
                "question": "Where should the report go?",
                "task_id": task["task_id"],
                "wait": false,
            }),
            StatusCode::CREATED,
        )
        .await,
    );
    (
        approval,
        seed_result_request(server, owner, task).await,
        question,
    )
}

async fn seed_result_request(server: &Server, owner: &Value, task: &Value) -> Value {
    space_member(server, owner, Method::POST, "admin").await;
    let path = format!(
        "{}/tasks/{}/review",
        namespace_space_path(SPACE),
        task["key"].as_str().unwrap()
    );
    let asked = record(
        server,
        owner,
        (Method::POST, &path),
        json!({"reviewer":"bob"}),
        StatusCode::OK,
    )
    .await;
    asked["request"].clone()
}

async fn upload_file(server: &Server, agent: &Value, task: &Value, bytes: &[u8]) -> Value {
    let store: Value = registration(server, agent, SPACE, task["task_id"].as_str().unwrap(),
        json!({"name":"report.bin","size":bytes.len(),"description":"Release report","role":"requested"}))
        .await.error_for_status().unwrap().json().await.unwrap();
    let url = store["upload"].as_str().unwrap();
    for (number, chunk) in bytes.chunks(PART).enumerate() {
        let response = server
            .client
            .post(format!("{url}&offset={}", number * PART))
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("content-type", "application/octet-stream")
            .body(chunk.to_vec())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
    let file: Value = complete(server, agent, &store)
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(file["id"], store["file"]["id"]);
    assert_ne!(file["id"], store["id"]);
    file
}

fn assert_zip(
    bytes: &[u8],
    data: &[u8],
    (knowledge, task, file): (&Value, &Value, &Value),
    (approval, review, question): &(Value, Value, Value),
) {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let manifest: Value = serde_json::from_slice(&entry(&mut zip, "manifest.json")).unwrap();
    assert_eq!(manifest["format"], 1);
    assert_eq!(manifest["scope"], "space");
    let space = &manifest["spaces"][0];
    assert_eq!(space["slug"], SPACE);
    assert!(space.get("comments").is_none());
    assert!(
        ["state", "archived_by", "archived_at"]
            .iter()
            .all(|field| space.get(field).is_none())
    );
    let entries = space["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], knowledge["id"]);
    assert_eq!(entries[0]["path"], "knowledge/handbook/_/release.md");
    assert_eq!(
        entry(&mut zip, entries[0]["path"].as_str().unwrap()),
        KNOWLEDGE.as_bytes()
    );

    let task_item = &space["tasks"][0];
    assert_eq!(task_item["key"], task["key"]);
    assert_eq!(task_item["token"], Value::Null);
    let task_json: Value =
        serde_json::from_slice(&entry(&mut zip, task_item["path"].as_str().unwrap())).unwrap();
    assert_eq!(task_json["checkpoints"][0]["headline"], "Check the output");
    assert_eq!(task_json["task"]["goal"]["key"], "G-1");
    assert_eq!(task_json["task"]["result"]["headline"], "Release verified");
    let markdown = String::from_utf8(entry(
        &mut zip,
        task_item["markdown_path"].as_str().unwrap(),
    ))
    .unwrap();
    assert!(markdown.contains("Release verified"));
    assert_approval(&mut zip, space, approval);
    assert_result_request(&mut zip, space, review, task);
    assert_question(
        &mut zip,
        space,
        question,
        task_item["key"].as_str().unwrap(),
    );

    let files = space["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    for (number, expected) in [(1, data), (2, b"Revised release report".as_slice())] {
        let path = format!(
            "files/{}/v{number}/report.bin",
            task["key"].as_str().unwrap()
        );
        let item = files.iter().find(|item| item["path"] == path).unwrap();
        assert_eq!(item["id"], file["id"]);
        assert_eq!(item["key"], file["key"]);
        assert_eq!(entry(&mut zip, &path), expected);
    }
    assert_private_text_excluded(&mut zip);
}

fn assert_private_text_excluded(zip: &mut ZipArchive<Cursor<&[u8]>>) {
    let paths = zip
        .file_names()
        .map(|path| path.unwrap().into_owned())
        .collect::<Vec<_>>();
    for path in paths {
        let bytes = entry(zip, &path);
        for private in [CONTEXT, PROPOSAL] {
            assert!(
                !bytes
                    .windows(private.len())
                    .any(|window| window == private.as_bytes())
            );
        }
        assert!(!path.contains("pending.md"));
    }
}

fn assert_approval(zip: &mut ZipArchive<Cursor<&[u8]>>, space: &Value, approval: &Value) {
    let (data, markdown) = exported_request(zip, space, approval);
    assert_eq!(data["status"], "withdrawn");
    assert_eq!(
        data["values"],
        json!([{"name": "Version", "value": "1.2.3"}])
    );
    let by = data["decided_by"].as_str().unwrap();
    let at = DateTime::parse_from_rfc3339(data["decided_at"].as_str().unwrap()).unwrap();
    assert_eq!(
        markdown,
        format!(
            "# Ship the release\n\nStatus: withdrawn\n\n- Version: 1.2.3\n\nDecided by {by} at {at}.\n"
        )
    );
}

fn assert_result_request(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    space: &Value,
    review: &Value,
    task: &Value,
) {
    let (data, markdown) = exported_request(zip, space, review);
    let key = task["key"].as_str().unwrap();
    assert_eq!(
        (
            data["from_task_key"].clone(),
            data["target_version"].clone()
        ),
        (json!(key), json!(1))
    );
    assert!(markdown.contains(&format!("Reviews: {key}, result version 1")));
}

fn assert_question(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    space: &Value,
    question: &Value,
    task_key: &str,
) {
    let (data, markdown) = exported_request(zip, space, question);
    let task_line = format!("From task: {task_key}");
    assert_eq!(
        (
            &data["from_task_key"],
            data.get("target_version"),
            markdown
                .lines()
                .find(|line| line.starts_with("From task: ")),
        ),
        (&json!(task_key), None, Some(task_line.as_str()))
    );
}

fn exported_request(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    space: &Value,
    request: &Value,
) -> (Value, String) {
    let item = space["requests"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == request["id"])
        .unwrap();
    let data = serde_json::from_slice(&entry(zip, item["path"].as_str().unwrap())).unwrap();
    let markdown = String::from_utf8(entry(zip, item["markdown_path"].as_str().unwrap())).unwrap();
    (data, markdown)
}

fn entry(zip: &mut ZipArchive<Cursor<&[u8]>>, path: &str) -> Vec<u8> {
    let mut data = Vec::new();
    zip.by_name(path).unwrap().read_to_end(&mut data).unwrap();
    data
}

#[tokio::test]
async fn create_export_refuses_callers_who_may_not_export() {
    let (server, owner, agent) = setup_exports().await;
    let exports = namespace_path("/exports");
    let body = json!({"space":SPACE});
    let bob = login(&server, "bob").await;
    assert_problem(
        request(&server, &bob, Method::POST, &exports, body.clone()).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_problem(
        request(&server, &agent, Method::POST, &exports, body.clone()).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let refused = assert_problem(
        request(&server, &bob, Method::POST, &exports, body.clone()).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(refused["detail"], "Only an Owner of Team can export it.");
    assert_problem(
        request(&server, &bob, Method::POST, &exports, json!({"org":true})).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    space_member(&server, &owner, Method::PATCH, "owner").await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let key = Uuid::now_v7().to_string();
    let started = send_keyed(&server, &browser, (Method::POST, &exports, &key), body).await;
    assert_eq!(started.status(), StatusCode::CREATED);
    let started = done_result(started.json().await.unwrap());
    let path = format!("{exports}/{}", started["id"].as_str().unwrap());
    for target in [&path, &format!("{path}/content")] {
        assert_problem(
            request(&server, &bob, Method::GET, target, Value::Null).await,
            StatusCode::FORBIDDEN,
            "export.not_starter",
        )
        .await;
    }
    ready_export(&server, &owner, &path).await;
    let server = restart_with_broken_expiry(server, started["id"].as_str().unwrap()).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let next = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
    let ready = ready_export(&server, &owner, &next).await;
    assert_eq!(next, format!("{exports}/{}", ready["id"].as_str().unwrap()));
    server.stop().await;
}

async fn restart_with_broken_expiry(server: Server, id: &str) -> Server {
    let directory = server.stop_gracefully().await;
    let database = directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("export"))
                .value(
                    Alias::new("expires_at"),
                    (Utc::now() - TimeDelta::days(1)).fixed_offset(),
                )
                .value(Alias::new("storage_key"), "invalid-location")
                .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(id).unwrap()))
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
    Server::restart_with_users_configured(
        directory,
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["identity"]["fresh_sign_in_for"] = json!("15m"),
    )
    .await
}

async fn start_keyed_export(server: &Server, browser: &Value, body: Value) -> String {
    let exports = namespace_path("/exports");
    let key = Uuid::now_v7().to_string();
    let started = send_keyed(server, browser, (Method::POST, &exports, &key), body)
        .await
        .error_for_status()
        .unwrap();
    let started = done_result(started.json().await.unwrap());
    format!("{exports}/{}", started["id"].as_str().unwrap())
}

#[tokio::test]
async fn export_start_and_save_take_a_sign_in_given_for_them_when_window_is_zero() {
    let server =
        Server::configured(|config| config["identity"]["fresh_sign_in_for"] = json!("0s")).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let exports = namespace_path("/exports");
    let (started, start_browser) = start_export_at_zero(&server, &browser, &exports).await;
    let path = format!("{exports}/{}", started["id"].as_str().unwrap());
    let ready = ready_export(&server, &owner, &path).await;
    let content = format!("{path}/content");
    let refused = browser_request(&server, &start_browser, Method::GET, &content)
        .header("Range", "bytes=0-3")
        .send()
        .await
        .unwrap();
    let save = assert_problem(
        refused,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await;
    let save_browser = sign_in_for_export(&server, &save).await;

    let whole = browser_request(&server, &save_browser, Method::GET, &content)
        .send()
        .await
        .unwrap();
    assert_eq!(whole.status(), StatusCode::OK);
    let bytes = whole.bytes().await.unwrap();
    assert_eq!(ready["size"], bytes.len());
    assert!(bytes.starts_with(b"PK\x03\x04"));
    let ranged = browser_request(&server, &save_browser, Method::GET, &content)
        .header("Range", "bytes=0-3")
        .send()
        .await
        .unwrap();
    assert_eq!(ranged.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(ranged.bytes().await.unwrap().as_ref(), &bytes[..4]);
    server.stop().await;
}

async fn start_export_at_zero(server: &Server, browser: &Value, exports: &str) -> (Value, Value) {
    let body = json!({"space": SPACE});
    let key = Uuid::now_v7().to_string();

    let keyless = browser_request(server, browser, Method::POST, exports)
        .json(&body)
        .send()
        .await
        .unwrap();
    let invalid = assert_problem(
        keyless,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(invalid["errors"][0]["field"], "Idempotency-Key");
    let refused = send_keyed(server, browser, (Method::POST, exports, &key), body.clone()).await;
    let start = assert_problem(
        refused,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await;
    let by_scope = format!("{exports}?space={SPACE}");
    let absent = browser_request(server, browser, Method::GET, &by_scope)
        .send()
        .await
        .unwrap();
    assert_problem(absent, StatusCode::NOT_FOUND, "not_found.generic").await;

    let start_browser = sign_in_for_export(server, &start).await;
    let started = send_keyed(server, &start_browser, (Method::POST, exports, &key), body).await;
    assert_eq!(started.status(), StatusCode::CREATED);
    let started = done_result(started.json().await.unwrap());
    (started, start_browser)
}

async fn sign_in_for_export(server: &Server, problem: &Value) -> Value {
    let mut body = password_session(TEST_USERNAME, TEST_PASSWORD);
    body["fresh_challenge"] = json!(problem["challenge"].as_str().unwrap());
    let session = server
        .create_session("127.0.0.1", Some(DEVICE_A), None, body)
        .await;
    assert_eq!(session.status(), StatusCode::CREATED);
    session.json().await.unwrap()
}

async fn ready_export(server: &Server, owner: &Value, path: &str) -> Value {
    timeout(TEST_TIMEOUT, async {
        loop {
            let export = record(
                server,
                owner,
                (Method::GET, path),
                Value::Null,
                StatusCode::OK,
            )
            .await;
            if export["state"] == "ready" {
                return export;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap()
}

async fn record(
    server: &Server,
    caller: &Value,
    (method, path): (Method, &str),
    body: Value,
    status: StatusCode,
) -> Value {
    let response = request(server, caller, method, path, body).await;
    let received = response.status();
    let value = response.json::<Value>().await.unwrap();
    assert_eq!(received, status, "{value}");
    value
}

#[tokio::test]
async fn create_export_includes_record_comments() {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| {
            config["identity"]["fresh_sign_in_for"] = json!("15m");
            config["release"]["comments"] = json!(true);
        },
    )
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    create_space(&server, &owner, "Quiet").await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let agent = authorize_for(&server, &owner, "Research agent").await;
    let (knowledge, task, file) = seed_export(&server, &owner, &agent, b"Release report").await;
    let history = seed_comment_history(&server, &owner, &knowledge).await;
    let space = namespace_space_path(SPACE);
    let task_path = format!("{space}/tasks/{}/comments", task["key"].as_str().unwrap());
    let (result_comments, removed_mention) =
        seed_result_comments(&server, &owner, &task_path).await;
    let file_path = format!("{space}/files/{}/comments", file["key"].as_str().unwrap());
    let file_comment = add(
        &server,
        &owner,
        &file_path,
        json!({"body":"The original report."}),
    )
    .await;
    seed_excluded_comments(&server, &owner, &agent).await;

    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let expected = [
        ("entries", history.as_slice()),
        ("tasks", result_comments.as_slice()),
        ("files", from_ref(&file_comment)),
    ];
    let space_export = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
    let namespace_export = start_keyed_export(&server, &browser, json!({"org":true})).await;
    for (path, prefix) in [(&space_export, ""), (&namespace_export, "team/")] {
        ready_export(&server, &owner, path).await;
        let bytes = download_export(&server, &browser, path).await;
        assert_export_comments(&bytes, prefix, &expected, &removed_mention);
    }

    let removed = remove_comment_text(&server, &owner, &file_path, &file_comment).await;
    for path in [&space_export, &namespace_export] {
        assert_voided_export(&server, &browser, path, "Team").await;
    }

    let fresh = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
    ready_export(&server, &owner, &fresh).await;
    let bytes = download_export(&server, &browser, &fresh).await;
    let mut expected = expected;
    expected[2].1 = from_ref(&removed);
    assert_export_comments(&bytes, "", &expected, &removed_mention);
    server.stop().await;
}

async fn download_export(server: &Server, browser: &Value, path: &str) -> Vec<u8> {
    browser_request(server, browser, Method::GET, &format!("{path}/content"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap()
        .to_vec()
}

async fn seed_result_comments(server: &Server, owner: &Value, path: &str) -> ([Value; 3], String) {
    let starter = add(server, owner, path, json!({"body":"Review the result."})).await;
    let bob = login(server, "bob").await;
    let original = add(
        server,
        &bob,
        path,
        json!({"body":format!("@alice {REMOVED_COMMENT_TEXT}"),"reply_to":starter["number"]}),
    )
    .await;
    let reply = add(
        server,
        owner,
        path,
        json!({"body":"Verified.","reply_to":original["number"]}),
    )
    .await;
    let removed = remove_comment_text(server, owner, path, &original).await;
    let mention = original["mentions"][0]["id"].as_str().unwrap();
    ([starter, removed, reply], format!("@{{person:{mention}}}"))
}

async fn remove_comment_text(server: &Server, owner: &Value, path: &str, comment: &Value) -> Value {
    let mut removed = record(
        server,
        owner,
        (
            Method::DELETE,
            &format!("{path}/{}/text", comment["number"]),
        ),
        json!({"confirm":true}),
        StatusCode::OK,
    )
    .await;
    removed["comment"].take()
}

async fn seed_comment_history(server: &Server, owner: &Value, knowledge: &Value) -> [Value; 2] {
    let record_path = by_key(knowledge["key"].as_str().unwrap());
    let path = format!("{record_path}/comments");
    let starter = add(server, owner, &path, json!({"body":"Start the review."})).await;
    change(
        server,
        owner,
        &record_path,
        json!({"content":"Revised release notes."}),
    )
    .await;
    let latest = add(server, owner, &path, json!({"body":"Version two."})).await;
    let historical = add(
        server,
        owner,
        &path,
        json!({"body":"@bob Version one.","version":1,"reply_to":starter["number"]}),
    )
    .await;
    record(
        server,
        owner,
        (Method::DELETE, &format!("{path}/{}", starter["number"])),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(historical["thread"], starter["number"]);
    assert_eq!(historical["version"]["number"], 1);
    assert_eq!(latest["version"]["number"], 2);
    assert_eq!(
        historical["body"],
        format!(
            "@{{person:{}}} Version one.",
            historical["mentions"][0]["id"].as_str().unwrap()
        )
    );
    [historical, latest]
}

async fn seed_excluded_comments(server: &Server, owner: &Value, agent: &Value) {
    let space = namespace_space_path(SPACE);
    let task = create(server, agent, SPACE, "Review the source").await;
    let link = record(
        server,
        agent,
        (
            Method::POST,
            &format!("{space}/tasks/{}/link", task["key"].as_str().unwrap()),
        ),
        json!({"address":"https://example.com/report"}),
        StatusCode::CREATED,
    )
    .await;
    let path = format!("{space}/files/{}/comments", link["key"].as_str().unwrap());
    add(
        server,
        owner,
        &path,
        json!({"body":"Only on the linked file."}),
    )
    .await;

    let proposal = record(server, owner, (Method::POST, &format!("{space}/knowledge/propose")),
        json!({"proposals":[{"action":"create","path":"draft.md","summary":"Draft","content":"Draft notes."}]}),
        StatusCode::CREATED).await;
    let id = proposal["requests"][0]["proposals"][0]["id"]
        .as_str()
        .unwrap();
    let path = format!("{space}/knowledge/proposals/{id}/comments");
    add(
        server,
        owner,
        &path,
        json!({"body":"Only on the proposal."}),
    )
    .await;
}

fn assert_export_comments(
    bytes: &[u8],
    prefix: &str,
    expected: &[(&str, &[Value])],
    removed_mention: &str,
) {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_removed_comment_text_excluded(&mut zip, removed_mention);
    let manifest: Value = serde_json::from_slice(&entry(&mut zip, "manifest.json")).unwrap();
    let spaces = manifest["spaces"].as_array().unwrap();
    let space = spaces.iter().find(|space| space["slug"] == SPACE).unwrap();
    if !prefix.is_empty() {
        let quiet = spaces
            .iter()
            .find(|space| space["slug"] == "quiet")
            .unwrap();
        assert!(quiet.get("comments").is_none());
    }
    assert_eq!(
        zip.file_names()
            .map(Result::unwrap)
            .filter(|path| path.contains("comments/"))
            .count(),
        expected.len()
    );
    let index = space["comments"].as_array().unwrap();
    assert_eq!(index.len(), expected.len());
    for &(section, comments) in expected {
        let kind = &comments[0]["record"]["kind"];
        let item = index.iter().find(|item| item["kind"] == *kind).unwrap();
        let key = item["key"].as_str().unwrap();
        let path = format!("{prefix}comments/{key}.json");
        let exported = space[section]
            .as_array()
            .unwrap()
            .iter()
            .find(|record| record["key"] == key)
            .unwrap();
        assert_eq!(
            *item,
            json!({"id":exported["id"],"kind":kind,"key":key,"path":path,"count":comments.len()})
        );
        let mut record = comments[0]["record"].clone();
        record["key"] = json!(key);
        let comments: Vec<_> = comments
            .iter()
            .cloned()
            .map(|mut comment| {
                comment.as_object_mut().unwrap().remove("mentions");
                for field in ["removed_by", "removed_at"] {
                    if comment[field] == Value::Null {
                        comment.as_object_mut().unwrap().remove(field);
                    }
                }
                comment["version"]
                    .as_object_mut()
                    .unwrap()
                    .remove("is_latest");
                comment["record"] = record.clone();
                comment
            })
            .collect();
        let document: Value = serde_json::from_slice(&entry(&mut zip, &path)).unwrap();
        assert_eq!(document, json!({"record":record,"comments":comments}));
    }
}

fn assert_removed_comment_text_excluded(zip: &mut ZipArchive<Cursor<&[u8]>>, mention: &str) {
    for index in 0..zip.len() {
        let mut file = zip.by_index(index).unwrap();
        let mut data = Vec::new();
        file.read_to_end(&mut data).unwrap();
        let name = file.name().unwrap();
        for removed in [REMOVED_COMMENT_TEXT, mention] {
            assert!(
                !name.contains(removed)
                    && !data
                        .windows(removed.len())
                        .any(|window| window == removed.as_bytes()),
                "Removed text must stay out of the archive"
            );
        }
    }
}

#[tokio::test]
async fn exports_refuse_erased_knowledge_before_revocation_and_allow_fresh_downloads() {
    let (server, owner, agent) = setup_exports().await;
    create_space(&server, &owner, "Other").await;
    let (knowledge, _, _) = seed_export(&server, &owner, &agent, b"example").await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let original = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
    let other = start_keyed_export(&server, &browser, json!({"space":"other"})).await;
    ready_export(&server, &owner, &original).await;
    ready_export(&server, &owner, &other).await;

    let db = server.open_database().await;
    let id = export_id(&original);
    pause_export_revocation(&db, id).await;
    let scopes = export_scopes(&db, id).await;
    erase_export_knowledge(&db, &knowledge, scopes).await;
    assert_voided_export(&server, &browser, &original, "Team").await;
    let by_scope = browser_request(
        &server,
        &browser,
        Method::GET,
        &namespace_path(&format!("/exports?space={SPACE}")),
    )
    .send()
    .await
    .unwrap();
    assert_problem(by_scope, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_eq!(
        export_count(&db, "export", field("revoked_at").is_not_null()).await,
        0
    );

    let fresh = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
    ready_export(&server, &owner, &fresh).await;
    for path in [other, fresh] {
        assert_export_has_no_knowledge(&server, &browser, &path).await;
    }
    db.close().await.unwrap();
    server.stop().await;
}

#[tokio::test]
async fn exports_refuse_deleted_link_in_task_result() {
    let (server, owner, agent) = setup_exports().await;
    let address = "https://example.com/report";
    let file = finish_task_with_link(&server, &agent, address).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let path = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
    ready_export(&server, &owner, &path).await;
    assert_exported_link(&server, &browser, &path, address).await;

    let db = server.open_database().await;
    let scopes = export_scopes(&db, export_id(&path)).await;
    let tx = begin_export_fixture_write(&db).await;
    stage_export_erasure(&tx, file, scopes).await;
    store_deleted_link_deliverable(&tx, file.id, address).await;
    let overlapping = if db.get_database_backend() == DbBackend::Postgres {
        let concurrent = server.open_database().await;
        erase_export_source(
            &concurrent,
            Scope {
                kind: ScopeKind::Record,
                id: Uuid::now_v7(),
            },
            scopes,
        )
        .await;
        concurrent.close().await.unwrap();
        // The deleting transaction stays open past the job's cutoff and the next export's start.
        sleep(Duration::from_secs(3)).await;
        let overlapping = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
        ready_export(&server, &owner, &overlapping).await;
        assert_exported_link(&server, &browser, &overlapping, address).await;
        Some(overlapping)
    } else {
        None
    };
    tx.commit().await.unwrap();
    for path in once(&path).chain(overlapping.as_ref()) {
        assert_voided_export(&server, &browser, path, "Team").await;
    }
    let fresh = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
    ready_export(&server, &owner, &fresh).await;
    assert_exported_deleted_link(&server, &browser, &fresh, address).await;
    db.close().await.unwrap();
    server.stop().await;
}

async fn finish_task_with_link(server: &Server, agent: &Value, address: &str) -> Scope {
    let task = create(server, agent, SPACE, "Write report").await;
    let task_id = task["task_id"].as_str().unwrap();
    let task_path = format!("{}/tasks/{task_id}", namespace_space_path(SPACE));
    let link = record(
        server,
        agent,
        (Method::POST, &format!("{task_path}/link")),
        json!({"address":address, "role":"produced"}),
        StatusCode::CREATED,
    )
    .await;
    record(
        server,
        agent,
        (Method::POST, &format!("{task_path}/finish")),
        json!({"state":"done","result":{"headline":"Report ready"}}),
        StatusCode::OK,
    )
    .await;
    Scope {
        kind: ScopeKind::File,
        id: Uuid::parse_str(link["id"].as_str().unwrap()).unwrap(),
    }
}

async fn store_deleted_link_deliverable(db: &impl ConnectionTrait, file: Uuid, address: &str) {
    db.execute(
        Query::update()
            .table(Alias::new("space_task_result_deliverable"))
            .value(Alias::new("file_id"), None::<Uuid>)
            .value(Alias::new("tombstone_line"), "Deleted by a member")
            .value(Alias::new("deleted_name"), address)
            .and_where(field("file_id").eq(file)),
    )
    .await
    .unwrap();
}

async fn assert_exported_deleted_link(server: &Server, browser: &Value, path: &str, address: &str) {
    let (result, markdown) = exported_task(server, browser, path, None).await;
    for deliverable in [
        &result["task"]["result"]["deliverables"][0],
        &result["results"][0]["result"]["deliverables"][0],
    ] {
        assert_eq!(deliverable["name"], "Deleted link");
    }
    assert!(!result.to_string().contains(address));
    assert!(markdown.contains("Deliverable: Deleted link"));
    assert!(!markdown.contains(address));
}

async fn assert_exported_link(server: &Server, browser: &Value, path: &str, address: &str) {
    let (result, _) = exported_task(server, browser, path, None).await;
    assert_eq!(
        result["results"][0]["result"]["deliverables"][0]["link"]["address"],
        address
    );
}

async fn exported_task(
    server: &Server,
    browser: &Value,
    path: &str,
    key: Option<&str>,
) -> (Value, String) {
    let zip = browser_request(server, browser, Method::GET, &format!("{path}/content"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(zip.as_ref())).unwrap();
    let manifest: Value = serde_json::from_slice(&entry(&mut zip, "manifest.json")).unwrap();
    let tasks = manifest["spaces"][0]["tasks"].as_array().unwrap();
    let task = tasks
        .iter()
        .find(|task| key.is_none_or(|key| task["key"] == key))
        .unwrap();
    let data = entry(&mut zip, task["path"].as_str().unwrap());
    let markdown = entry(&mut zip, task["markdown_path"].as_str().unwrap());
    (
        serde_json::from_slice(&data).unwrap(),
        String::from_utf8(markdown).unwrap(),
    )
}

async fn erase_export_knowledge(
    db: &(impl ConnectionTrait + TransactionTrait),
    knowledge: &Value,
    scopes: (Uuid, Option<Uuid>),
) {
    let knowledge_id = Uuid::parse_str(knowledge["id"].as_str().unwrap()).unwrap();
    let version = db
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("space_knowledge_version"))
                .and_where(field("knowledge_id").eq(knowledge_id)),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get("", "id")
        .unwrap();
    erase_export_source(
        db,
        Scope {
            kind: ScopeKind::Version,
            id: version,
        },
        scopes,
    )
    .await;
}

async fn assert_export_has_no_knowledge(server: &Server, browser: &Value, path: &str) {
    let zip = browser_request(server, browser, Method::GET, &format!("{path}/content"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(zip.as_ref())).unwrap();
    let manifest: Value = serde_json::from_slice(&entry(&mut zip, "manifest.json")).unwrap();
    assert_eq!(manifest["spaces"][0]["entries"], json!([]));
}

#[tokio::test]
async fn exports_resume_revocation_after_a_committed_batch_and_purge_by_scope() {
    let (server, owner, _) = setup_exports().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let space = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
    let namespace = start_keyed_export(&server, &browser, json!({"org":true})).await;
    ready_export(&server, &owner, &space).await;
    ready_export(&server, &owner, &namespace).await;
    let id = export_id(&space);
    let db = server.open_database().await;
    let scopes = export_scopes(&db, id).await;
    pause_export_revocation(&db, id).await;
    let comment = Scope {
        kind: ScopeKind::Record,
        id: Uuid::now_v7(),
    };
    let tx = begin_export_fixture_write(&db).await;
    seed_revocation_batch(&tx, id, scopes, comment).await;
    index_test_export(&tx, scopes.0, id, comment).await;
    let tombstone = stage_export_erasure(&tx, comment, scopes).await;
    tx.commit().await.unwrap();

    wait_export_count(
        &db,
        "export",
        field("revoked_by_tombstone_id").eq(tombstone),
        100,
    )
    .await;
    assert_ne!(passed_tombstone(&db).await, Some(tombstone));
    assert_voided_export(&server, &browser, &space, "Team").await;
    let fresh = start_keyed_export(&server, &browser, json!({"space":SPACE})).await;
    ready_export(&server, &owner, &fresh).await;

    db.close().await.unwrap();
    let directory = server.stop_gracefully().await;
    let db = directory.open_database().await;
    resume_export_revocation(&db).await;
    let expired = seed_expired_exports(&db, id, scopes).await;
    require_retired_export_before_delete(&db).await;
    let server = Server::restart_configured(directory, |config| {
        config["identity"]["fresh_sign_in_for"] = json!("15m")
    })
    .await;

    wait_export_count(
        &db,
        "export_revocation_position",
        field("tombstone_id").eq(tombstone),
        1,
    )
    .await;
    assert_voided_export(&server, &browser, &space, "Team").await;
    check_expired_exports(&db, expired).await;
    check_export_catch_up(&db, &server, (&owner, &browser), scopes, comment).await;
    seed_large_contents_index(&db, scopes.0, id).await;
    check_export_deletion_purge(&db, scopes, export_id(&namespace)).await;
    db.close().await.unwrap();
    server.stop().await;
}

async fn check_expired_exports(db: &impl ConnectionTrait, expired: [Uuid; 2]) {
    for id in expired {
        wait_export_count(db, "export", field("id").eq(id), 0).await;
        assert_eq!(
            export_count(db, "export_contents", field("export_id").eq(id)).await,
            0
        );
    }
}

#[expect(clippy::disallowed_methods, reason = "SeaQuery has no trigger builder")]
async fn require_retired_export_before_delete(db: &impl ConnectionTrait) {
    let trigger = if db.get_database_backend() == DbBackend::Postgres {
        db.execute_unprepared(
            "CREATE FUNCTION require_retired_export() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN RAISE EXCEPTION 'export can still publish'; END; $$",
        )
        .await
        .unwrap();
        "CREATE TRIGGER require_retired_export BEFORE DELETE ON export FOR EACH ROW
         WHEN (OLD.progress_total = -1 AND OLD.running_scope IS NOT NULL)
         EXECUTE FUNCTION require_retired_export()"
    } else {
        "CREATE TRIGGER require_retired_export BEFORE DELETE ON export
         WHEN OLD.progress_total = -1 AND OLD.running_scope IS NOT NULL
         BEGIN SELECT RAISE(ABORT, 'export can still publish'); END"
    };
    db.execute_unprepared(trigger).await.unwrap();
}

async fn check_export_catch_up(
    db: &(impl ConnectionTrait + TransactionTrait),
    server: &Server,
    (owner, browser): (&Value, &Value),
    scopes: (Uuid, Option<Uuid>),
    version: Scope,
) {
    let late = start_keyed_export(server, browser, json!({"space":SPACE})).await;
    ready_export(server, owner, &late).await;
    let id = export_id(&late);
    let tx = begin_export_fixture_write(db).await;
    index_test_export(&tx, scopes.0, id, version).await;
    update_export(&tx, id, "caught_up_at", Expr::val(None::<DateTime<Utc>>)).await;
    tx.commit().await.unwrap();
    wait_export_count(
        db,
        "export",
        field("id").eq(id).and(field("revoked_at").is_not_null()),
        1,
    )
    .await;
    assert_voided_export(server, browser, &late, "Team").await;
}

async fn check_export_deletion_purge(
    db: &(impl ConnectionTrait + TransactionTrait),
    scopes: (Uuid, Option<Uuid>),
    namespace: Uuid,
) {
    assert_account_purge_keeps_export(db, scopes.0, namespace).await;
    let space = Scope {
        kind: ScopeKind::Space,
        id: scopes.1.unwrap(),
    };
    erase_export_source(db, space, scopes).await;
    wait_export_count(db, "export", field("space_id").eq(space.id), 0).await;
    wait_export_count(
        db,
        "export",
        field("space_id")
            .is_null()
            .and(field("revoked_at").is_not_null()),
        1,
    )
    .await;
    assert_eq!(
        export_count(db, "export_contents", field("scope_id").eq(space.id)).await,
        1
    );
    erase_export_source(
        db,
        Scope {
            kind: ScopeKind::Tenant,
            id: scopes.0,
        },
        (scopes.0, None),
    )
    .await;
    wait_export_count(db, "export", Expr::val(true), 0).await;
    assert_eq!(
        export_count(db, "export_contents", Expr::val(true)).await,
        0
    );
}

async fn assert_account_purge_keeps_export(
    db: &(impl ConnectionTrait + TransactionTrait),
    tenant: Uuid,
    namespace: Uuid,
) {
    let account = db
        .query_one(
            Query::select()
                .column(Alias::new("account_id"))
                .from(Alias::new("account_person"))
                .and_where(
                    field("person_id").in_subquery(
                        Query::select()
                            .column(Alias::new("started_by"))
                            .from(Alias::new("export"))
                            .and_where(field("id").eq(namespace))
                            .to_owned(),
                    ),
                ),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get("", "account_id")
        .unwrap();
    let account_tombstone = erase_export_source(
        db,
        Scope {
            kind: ScopeKind::Account,
            id: account,
        },
        (tenant, None),
    )
    .await;
    wait_export_count(
        db,
        "purge_rows",
        field("tombstone_id")
            .eq(account_tombstone)
            .and(field("done_at").is_not_null()),
        1,
    )
    .await;
    assert_eq!(
        export_count(db, "export", field("id").eq(namespace)).await,
        1
    );
}

fn field(name: &str) -> Expr {
    Expr::col(Alias::new(name))
}

fn export_id(path: &str) -> Uuid {
    Uuid::parse_str(path.rsplit('/').next().unwrap()).unwrap()
}

async fn export_scopes(db: &impl ConnectionTrait, export: Uuid) -> (Uuid, Option<Uuid>) {
    let row = db
        .query_one(
            Query::select()
                .columns([Alias::new("tenant_id"), Alias::new("space_id")])
                .from(Alias::new("export"))
                .and_where(field("id").eq(export)),
        )
        .await
        .unwrap()
        .unwrap();
    (
        row.try_get("", "tenant_id").unwrap(),
        row.try_get("", "space_id").unwrap(),
    )
}

async fn erase_export_source(
    db: &(impl ConnectionTrait + TransactionTrait),
    scope: Scope,
    (tenant, space): (Uuid, Option<Uuid>),
) -> Uuid {
    let tx = begin_export_fixture_write(db).await;
    let tombstone = stage_export_erasure(&tx, scope, (tenant, space)).await;
    tx.commit().await.unwrap();
    tombstone
}

async fn begin_export_fixture_write<D: TransactionTrait>(db: &D) -> D::Transaction {
    // SQLite cannot upgrade a read snapshot after a worker commits.
    db.begin_with_options(TransactionOptions {
        sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
        ..Default::default()
    })
    .await
    .unwrap()
}

async fn stage_export_erasure(
    tx: &impl ConnectionTrait,
    scope: Scope,
    (tenant, space): (Uuid, Option<Uuid>),
) -> Uuid {
    let registry = ErasureRegistry::new(lorebay_storage::purge_functions(), Vec::new()).unwrap();
    let erased = erase(
        tx,
        &registry,
        &[Erasure {
            scope,
            tenant_id: (scope.kind != ScopeKind::Account).then_some(tenant),
            space_id: space,
            cause: match scope.kind {
                ScopeKind::Record => ErasureCause::Removal,
                ScopeKind::File | ScopeKind::Tenant | ScopeKind::Space | ScopeKind::Account => {
                    ErasureCause::Deletion
                }
                _ => ErasureCause::Erasure,
            },
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    erased.tombstone_ids[0]
}

async fn assert_voided_export(server: &Server, browser: &Value, path: &str, name: &str) {
    for range in [None, Some("bytes=0-9")] {
        let mut request = browser_request(server, browser, Method::GET, &format!("{path}/content"));
        if let Some(range) = range {
            request = request.header("range", range);
        }
        let problem = assert_problem(
            request.send().await.unwrap(),
            StatusCode::CONFLICT,
            "export.voided",
        )
        .await;
        assert_eq!(
            problem["detail"],
            format!(
                "Content was removed from {name} since this export was made. Run lorebay export again for a fresh one."
            )
        );
    }
    let status: Value = browser_request(server, browser, Method::GET, path)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["state"], "voided");
    assert_eq!(status["progress"], Value::Null);
}

async fn update_export(db: &impl ConnectionTrait, id: Uuid, column: &str, value: Expr) {
    db.execute(
        Query::update()
            .table(Alias::new("export"))
            .value(Alias::new(column), value)
            .and_where(field("id").eq(id)),
    )
    .await
    .unwrap();
}

#[expect(clippy::disallowed_methods, reason = "SeaQuery has no trigger builder")]
async fn pause_export_revocation(db: &impl ConnectionTrait, id: Uuid) {
    update_export(db, id, "progress_done", Expr::val(-1_i64)).await;
    let trigger = if db.get_database_backend() == DbBackend::Postgres {
        db.execute_unprepared(
            "CREATE FUNCTION pause_export() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'paused export revocation'; END; $$",
        )
        .await
        .unwrap();
        "CREATE TRIGGER pause_export BEFORE UPDATE OF revoked_at ON export FOR EACH ROW
         WHEN (OLD.progress_done = -1) EXECUTE FUNCTION pause_export()"
    } else {
        "CREATE TRIGGER pause_export BEFORE UPDATE OF revoked_at ON export WHEN OLD.progress_done = -1
         BEGIN SELECT RAISE(ABORT, 'paused export revocation'); END"
    };
    db.execute_unprepared(trigger).await.unwrap();
}

#[expect(clippy::disallowed_methods, reason = "SeaQuery has no trigger builder")]
async fn resume_export_revocation(db: &impl ConnectionTrait) {
    let drop = if db.get_database_backend() == DbBackend::Postgres {
        "DROP TRIGGER pause_export ON export"
    } else {
        "DROP TRIGGER pause_export"
    };
    db.execute_unprepared(drop).await.unwrap();
}

async fn seed_revocation_batch(
    db: &impl ConnectionTrait,
    template: Uuid,
    (tenant, space): (Uuid, Option<Uuid>),
    version: Scope,
) {
    let table = Alias::new("export");
    let copied = [
        "tenant_id",
        "space_id",
        "started_by",
        "started_at",
        "ready_at",
        "expires_at",
        "retain_until",
        "revocation_since",
    ];
    let mut rows = Query::insert();
    rows.into_table(table.clone())
        .columns(once("id").chain(copied).map(Alias::new));
    let template_row = db
        .query_one(
            Query::select()
                .columns(copied.map(Alias::new))
                .from(table)
                .and_where(field("id").eq(template)),
        )
        .await
        .unwrap()
        .unwrap();
    let starter: Uuid = template_row.try_get("", "started_by").unwrap();
    let times = [
        "started_at",
        "ready_at",
        "expires_at",
        "retain_until",
        "revocation_since",
    ]
    .map(|c| template_row.try_get::<DateTime<Utc>>("", c).unwrap());
    let running = Uuid::from_u128(u128::MAX);
    for id in (1..=103).map(Uuid::from_u128).chain(once(running)) {
        rows.values_panic([
            Expr::val(id),
            Expr::val(tenant),
            Expr::val(space),
            Expr::val(starter),
            Expr::val(times[0]),
            Expr::val((id != running).then_some(times[1])),
            Expr::val((id != running).then_some(times[2])),
            Expr::val(times[3]),
            Expr::val(times[4]),
        ]);
    }
    db.execute(&rows).await.unwrap();
    update_export(
        db,
        running,
        "running_scope",
        Expr::val(space.unwrap().to_string()),
    )
    .await;
    update_export(db, running, "progress_done", Expr::val(-1_i64)).await;
    index_revocation_batch(db, template, running, tenant, version).await;
}

async fn index_revocation_batch(
    db: &impl ConnectionTrait,
    template: Uuid,
    running: Uuid,
    tenant: Uuid,
    version: Scope,
) {
    let mut index = Query::insert();
    index
        .into_table(Alias::new("export_contents"))
        .columns(["tenant_id", "export_id", "scope_kind", "scope_id"].map(Alias::new))
        .select_from(
            Query::select()
                .expr(Expr::val(tenant))
                .column(Alias::new("id"))
                .expr(Expr::val(version.kind.as_str()))
                .expr(Expr::val(version.id))
                .from(Alias::new("export"))
                .and_where(field("id").lt(template).or(field("id").eq(running)))
                .to_owned(),
        )
        .unwrap();
    db.execute(&index).await.unwrap();
}

async fn seed_large_contents_index(db: &impl ConnectionTrait, tenant: Uuid, export: Uuid) {
    for _ in 0..51 {
        let mut rows = Query::insert();
        rows.into_table(Alias::new("export_contents"))
            .columns(["tenant_id", "export_id", "scope_kind", "scope_id"].map(Alias::new));
        for _ in 0..200 {
            rows.values_panic([
                Expr::val(tenant),
                Expr::val(export),
                Expr::val("file"),
                Expr::val(Uuid::now_v7()),
            ]);
        }
        db.execute(&rows).await.unwrap();
    }
}

async fn seed_expired_exports(
    db: &impl ConnectionTrait,
    template: Uuid,
    (tenant, space): (Uuid, Option<Uuid>),
) -> [Uuid; 2] {
    let starter: Uuid = export_field(db, template, "started_by").await;
    let ids = [Uuid::now_v7(), Uuid::now_v7()];
    let now = Utc::now();
    for (id, ready) in [(ids[0], true), (ids[1], false)] {
        let age = TimeDelta::days(if ready { 8 } else { 2 });
        let started = now - age - TimeDelta::hours(1);
        db.execute(
            Query::insert()
                .into_table(Alias::new("export"))
                .columns(
                    [
                        "id",
                        "tenant_id",
                        "space_id",
                        "started_by",
                        "started_at",
                        "revocation_since",
                        "ready_at",
                        "expires_at",
                        "retain_until",
                    ]
                    .map(Alias::new),
                )
                .values_panic([
                    Expr::val(id),
                    Expr::val(tenant),
                    Expr::val(space),
                    Expr::val(starter),
                    Expr::val(started),
                    Expr::val(started),
                    Expr::val(ready.then_some(started)),
                    Expr::val(ready.then_some(started + TimeDelta::days(7))),
                    Expr::val(started + age),
                ]),
        )
        .await
        .unwrap();
        if !ready {
            update_export(db, id, "running_scope", Expr::val("expired")).await;
            update_export(db, id, "progress_total", Expr::val(-1_i64)).await;
        }
        index_test_export(
            db,
            tenant,
            id,
            Scope {
                kind: ScopeKind::Space,
                id: space.unwrap(),
            },
        )
        .await;
    }
    ids
}

async fn index_test_export(db: &impl ConnectionTrait, tenant: Uuid, export: Uuid, scope: Scope) {
    db.execute(
        Query::insert()
            .into_table(Alias::new("export_contents"))
            .columns(["tenant_id", "export_id", "scope_kind", "scope_id"].map(Alias::new))
            .values_panic([
                Expr::val(tenant),
                Expr::val(export),
                Expr::val(scope.kind.as_str()),
                Expr::val(scope.id),
            ]),
    )
    .await
    .unwrap();
}

async fn passed_tombstone(db: &impl ConnectionTrait) -> Option<Uuid> {
    db.query_one(
        Query::select()
            .column(Alias::new("tombstone_id"))
            .from(Alias::new("export_revocation_position")),
    )
    .await
    .unwrap()
    .unwrap()
    .try_get("", "tombstone_id")
    .unwrap()
}

async fn export_count(db: &impl ConnectionTrait, table: &str, filter: Expr) -> i64 {
    db.query_one(
        Query::select()
            .expr_as(Func::count(Expr::val(1)), Alias::new("count"))
            .from(Alias::new(table))
            .and_where(filter),
    )
    .await
    .unwrap()
    .unwrap()
    .try_get("", "count")
    .unwrap()
}

async fn wait_export_count(db: &impl ConnectionTrait, table: &str, filter: Expr, expected: i64) {
    timeout(TEST_TIMEOUT, async {
        while export_count(db, table, filter.clone()).await != expected {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
}

async fn export_field<T: TryGetable>(db: &impl ConnectionTrait, id: Uuid, column: &str) -> T {
    db.query_one(
        Query::select()
            .column(Alias::new(column))
            .from(Alias::new("export"))
            .and_where(field("id").eq(id)),
    )
    .await
    .unwrap()
    .unwrap()
    .try_get("", column)
    .unwrap()
}
