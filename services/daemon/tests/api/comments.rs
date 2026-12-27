use crate::accounts::personal_tokens;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::accounts::users::rename_person;
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, assert_problem, authorize_for, create_password_session_ok,
    create_space, grant_org_admin, list_page, login, namespace_space_path,
    observe_postgres_event_log, password_session, request,
};
use crate::idempotency::send;
use crate::knowledge::helpers::{by_key, mark, seed};
use crate::live::events;
use crate::requests::inbox::{get_inbox, mark_read_ok, wait_for_inbox_update};
use crate::space_members::helpers::USERS;
use crate::tasks::helpers::{SPACE, create, space_member};

pub(crate) async fn server_with_comments() -> (Server, Value) {
    let server = Server::configured_with_users(USERS, |config| {
        config["release"]["comments"] = json!(true);
    })
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    (server, owner)
}

#[tokio::test]
async fn comment_threads_page_and_serialize_concurrent_adds() {
    let (server, owner) = server_with_comments().await;
    let agent = authorize_for(&server, &owner, "Report agent").await;
    let (path, file_path) = records(&server, &agent).await;
    let (first, second) = tokio::join!(
        add(&server, &owner, &path, json!({"body":"Review the totals."})),
        add(
            &server,
            &owner,
            &path,
            json!({"body":"Check the source data."})
        ),
    );
    let mut numbers = [
        first["number"].as_i64().unwrap(),
        second["number"].as_i64().unwrap(),
    ];
    numbers.sort_unstable();
    assert_eq!(numbers, [1, 2]);
    for reply_to in [1, 3] {
        let reply = add(
            &server,
            &owner,
            &path,
            json!({"body":"The figures match.", "reply_to":reply_to}),
        )
        .await;
        assert_eq!(reply["thread"], 1);
    }
    let file = add(
        &server,
        &owner,
        &file_path,
        json!({"body":"The source is current."}),
    )
    .await;
    assert_eq!(file["number"], 1);
    assert_eq!(file["version"], Value::Null);
    assert_thread_pages(&server, &owner, &path).await;
    assert_deleted_rows(&server, &owner, &path).await;
    server.stop().await;
}

#[tokio::test]
async fn comment_write_replays_require_current_access_and_keep_live_fields() {
    let (server, owner) = server_with_comments().await;
    let agent = authorize_for(&server, &owner, "Report agent").await;
    let (path, _) = records(&server, &agent).await;
    let bob = login(&server, "bob").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let first = add(
        &server,
        &owner,
        &path,
        json!({"body":format!("@bob {}", "x".repeat(4995))}),
    )
    .await;
    assert_eq!(first["mentions"][0]["username"], "bob");
    let input = json!({"body":"Check password=secret12", "reply_to":first["number"]});
    let key = Uuid::now_v7().to_string();
    let posted = send(&server, &bob, (Method::POST, &path, &key), input.clone()).await;
    assert_eq!(posted.status(), StatusCode::CREATED);
    let posted: Value = posted.json().await.unwrap();
    let reply = &posted["comment"];
    assert_eq!(reply["body"], "Check password=[secret removed by Lorebay]");
    assert_eq!(posted["removed"].as_array().unwrap().len(), 1);
    assert_eq!(
        list_page(&server, &bob, &path, &[]).await["items"][1]["body"],
        reply["body"]
    );
    let item = format!("{path}/{}", reply["number"]);
    let changed = assert_edit_and_replay(&server, &bob, &item, reply).await;
    let repeated = send(&server, &bob, (Method::POST, &path, &key), input.clone()).await;
    assert_eq!(repeated.status(), StatusCode::CREATED);
    let repeated: Value = repeated.json().await.unwrap();
    assert_eq!(repeated["comment"], changed);
    assert_eq!(repeated["removed"], json!([]));
    let author_id = changed["author"]["id"].as_str().unwrap();
    rename_person(&server, &owner, author_id, "Robert").await;
    let listed = list_page(&server, &bob, &path, &[]).await;
    assert_eq!(listed["items"][1]["author"]["name"], "Robert");
    assert_eq!(listed["items"][0]["mentions"][0]["name"], "Robert");
    space_member(&server, &owner, Method::PATCH, "viewer").await;
    assert_viewer_write_refusal(&server, &bob, &path, &key, input).await;
    assert_problem(
        request(&server, &owner, Method::DELETE, &item, Value::Null).await,
        StatusCode::FORBIDDEN,
        "comment.not_author",
    )
    .await;
    space_member(&server, &owner, Method::PATCH, "contributor").await;
    assert_delete_and_replay(&server, &bob, &item).await;
    space_member(&server, &owner, Method::DELETE, "").await;
    assert_former_mention_length(&server, &owner, &path, &first).await;
    server.stop().await;
}

async fn assert_viewer_write_refusal(
    server: &Server,
    bob: &Value,
    path: &str,
    key: &str,
    input: Value,
) {
    assert_problem(
        send(server, bob, (Method::POST, path, key), input).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            path,
            json!({"body":"Still reviewing."}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(list_page(server, bob, path, &[]).await["count"], 2);
}

#[tokio::test]
async fn comment_refusals_and_browser_and_cli_callers() {
    let (server, owner) = server_with_comments().await;
    let agent = authorize_for(&server, &owner, "Report agent").await;
    let (path, file_path) = records(&server, &agent).await;
    assert_browser_and_cli_access(&server, &owner, &path).await;
    assert_problem(
        request(&server, &agent, Method::GET, &path, Value::Null).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    let foreign = path.replacen("/namespaces/team/", "/namespaces/alice/", 1);
    assert_problem(
        request(&server, &owner, Method::GET, &foreign, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for (record, input) in [
        (&path, json!({"body":"Review the result.","version":99})),
        (&path, json!({"body":"Review the result.","reply_to":99})),
        (&file_path, json!({"body":"Review the source.","version":1})),
    ] {
        assert_problem(
            request(&server, &owner, Method::POST, record, input).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    assert_problem(
        request(
            &server,
            &owner,
            Method::POST,
            &path,
            json!({"body":"é".repeat(5001)}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "comment.too_long",
    )
    .await;
    assert_problem(
        request(
            &server,
            &owner,
            Method::DELETE,
            &format!("{path}/-1"),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

async fn assert_browser_and_cli_access(server: &Server, owner: &Value, path: &str) {
    let session = create_password_session_ok(server, DEVICE_A).await;
    let browser = server
        .internal(Method::POST, path, "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap())
        .json(&json!({"body":"The report is ready."}))
        .send()
        .await
        .unwrap();
    assert_eq!(browser.status(), StatusCode::CREATED);
    assert_eq!(list_page(server, owner, path, &[]).await["count"], 1);
}

pub(crate) async fn add(server: &Server, caller: &Value, path: &str, body: Value) -> Value {
    let response = request(server, caller, Method::POST, path, body).await;
    let status = response.status();
    let response: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{response}");
    assert_eq!(response["outcome"], "done");
    response["comment"].clone()
}

async fn records(server: &Server, agent: &Value) -> (String, String) {
    let task = create(server, agent, SPACE, "Reconcile the reports").await;
    let base = namespace_space_path(SPACE);
    let task_path = format!("{base}/tasks/{}", task["key"].as_str().unwrap());
    let link = request(
        server,
        agent,
        Method::POST,
        &format!("{task_path}/link"),
        json!({"address":"https://example.com/report","title":"Source report"}),
    )
    .await;
    assert_eq!(link.status(), StatusCode::CREATED);
    let link: Value = link.json().await.unwrap();
    let finish = request(
        server,
        agent,
        Method::POST,
        &format!("{task_path}/finish"),
        json!({"state":"done","result":{"headline":"Reports reconciled"}}),
    )
    .await;
    assert_eq!(finish.status(), StatusCode::OK);
    let key = link["key"].as_str().unwrap();
    (
        format!("{task_path}/comments"),
        format!("{base}/files/{key}/comments"),
    )
}

async fn assert_thread_pages(server: &Server, caller: &Value, path: &str) {
    let first = list_page(server, caller, path, &[("limit", "1")]).await;
    let items = first["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .map(|comment| comment["number"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        [1, 3, 4]
    );
    assert_eq!(first["count"], 4);
    let cursor = first["next_cursor"].as_str().unwrap();
    let second = list_page(server, caller, path, &[("limit", "1"), ("cursor", cursor)]).await;
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["number"], 2);
    assert_eq!(second["count"], 4);
    assert_eq!(second["next_cursor"], Value::Null);
}

async fn assert_deleted_rows(server: &Server, caller: &Value, path: &str) {
    for number in [1, 3] {
        let response = request(
            server,
            caller,
            Method::DELETE,
            &format!("{path}/{number}"),
            Value::Null,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let listed = list_page(server, caller, path, &[]).await;
    assert_eq!(listed["count"], 3);
    assert_eq!(listed["items"][0]["number"], 1);
    assert_eq!(listed["items"][0]["state"], "deleted");
    assert_eq!(listed["items"][0]["body"], Value::Null);
    assert_eq!(listed["items"][0]["version"], Value::Null);
    for field in ["removed_by", "removed_at"] {
        assert_eq!(listed["items"][0].get(field), Some(&Value::Null));
    }
    assert_eq!(listed["items"][1]["number"], 4);
}

async fn assert_edit_and_replay(
    server: &Server,
    caller: &Value,
    item: &str,
    before: &Value,
) -> Value {
    let key = Uuid::now_v7().to_string();
    let edit = json!({"body":"Check with @alice and @bob. Keep @nobody and a@alice.com."});
    let response = send(server, caller, (Method::PATCH, item, &key), edit.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let changed: Value = response.json().await.unwrap();
    for field in ["id", "number", "thread", "version"] {
        assert_eq!(changed["comment"][field], before[field]);
    }
    let comment = &changed["comment"];
    assert_eq!(comment["mentions"][0]["username"], "alice");
    assert_eq!(comment["mentions"][1]["id"], before["author"]["id"]);
    assert_eq!(comment["mentions"].as_array().unwrap().len(), 2);
    let canonical = format!(
        "Check with @{{person:{}}} and @{{person:{}}}. Keep @nobody and a@alice.com.",
        comment["mentions"][0]["id"].as_str().unwrap(),
        before["author"]["id"].as_str().unwrap(),
    );
    assert_eq!(comment["body"], canonical);
    for (request_key, input) in [
        (key, edit.clone()),
        (Uuid::now_v7().to_string(), edit),
        (Uuid::now_v7().to_string(), json!({"body": canonical})),
    ] {
        let response = send(server, caller, (Method::PATCH, item, &request_key), input).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.json::<Value>().await.unwrap(), changed);
    }
    comment.clone()
}

async fn assert_former_mention_length(server: &Server, owner: &Value, path: &str, first: &Value) {
    let path = format!("{path}/{}", first["number"]);
    let mut body = first["body"].as_str().unwrap().to_owned();
    assert!(body.starts_with("@{person:"));
    body.pop();
    body.push('y');
    let response = request(server, owner, Method::PATCH, &path, json!({"body":body})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let comment = &response.json::<Value>().await.unwrap()["comment"];
    assert_eq!(comment["body"], body);
    assert_eq!(comment["mentions"][0]["name"], "Robert");
    body.push('z');
    assert_problem(
        request(server, owner, Method::PATCH, &path, json!({"body":body})).await,
        StatusCode::FORBIDDEN,
        "comment.too_long",
    )
    .await;
}

async fn assert_delete_and_replay(server: &Server, caller: &Value, item: &str) {
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = send(server, caller, (Method::DELETE, item, &key), Value::Null).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"outcome":"done"})
        );
    }
    let fresh = Uuid::now_v7().to_string();
    assert_problem(
        send(server, caller, (Method::DELETE, item, &fresh), Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

const INBOX: &str = "/v1/namespaces/team/inbox";
const PEOPLE_UPDATES: &str = "/v1/namespaces/team/inbox?kind=people_and_spaces";
const OTHER_DEVICE: &str = "Dw4NDAsKCQgHBgUEAwIBAAECAwQFBgcICQoLDA0ODxA";

#[tokio::test]
async fn comment_mentions_follow_current_quotes_and_record_visibility() {
    let _events = observe_postgres_event_log().await;
    let (server, owner) = server_with_comments().await;
    let agent = authorize_for(&server, &owner, "Report agent").await;
    let file = numbered_file_comments(&server, &agent).await;
    let (_, linked) = records(&server, &agent).await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let session = bob_session(&server, DEVICE_A).await;
    assert_file_mention(&server, &owner, &bob, &session, &file).await;
    assert_removed_mention(&server, &owner, &bob, &session, &linked).await;
    assert_rule_proposal_mention(&server, &owner, &bob).await;
    server.stop().await;
}

async fn numbered_file_comments(server: &Server, agent: &Value) -> String {
    let task = create(server, agent, SPACE, "Reconcile the reports").await;
    let base = namespace_space_path(SPACE);
    let upload = format!("{base}/tasks/{}/upload", task["task_id"].as_str().unwrap());
    let mut key = String::new();
    for (number, content) in [(1, "First report"), (2, "Second report")] {
        let response = request(
            server,
            agent,
            Method::POST,
            &upload,
            json!({
                "name": "report.txt", "description": "Reconciliation", "content": content,
                "encoding": "utf-8", "size": content.len()
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let saved: Value = response.json().await.unwrap();
        assert_eq!(saved["version"], number);
        let saved_key = saved["key"].as_str().unwrap();
        if number == 1 {
            key = saved_key.to_owned();
        } else {
            assert_eq!(saved_key, key);
        }
    }
    format!("{base}/files/{key}/comments")
}

async fn assert_file_mention(
    server: &Server,
    owner: &Value,
    bob: &Value,
    first: &Value,
    file: &str,
) {
    let key = file.split('/').nth_back(1).unwrap();
    let second = bob_session(server, OTHER_DEVICE).await;
    let comment = add(
        server,
        owner,
        file,
        json!({"body":"@bob Review the first draft.","version":1}),
    )
    .await;
    assert_eq!(comment["version"]["number"], 1);
    let update = wait_for_comment_update(server, bob, key).await;
    let update_path = format!("{INBOX}/{}", update["id"].as_str().unwrap());
    assert_eq!(update["short_link"], Value::Null);
    assert_mention_read_state(server, &update["id"], first, &second).await;
    let mut hints = events(server, first, "/v1/namespaces/team/changes")
        .await
        .unwrap();
    let item = format!("{file}/{}", comment["number"]);
    edit_file_mention(server, owner, &item).await;
    let carol = login(server, "carol").await;
    let carol_mention = wait_for_comment_update(server, &carol, key).await;
    hints.hint("person", "inbox").await.unwrap();
    assert_eq!(comment_updates(server, &carol, key).await.len(), 1);
    let bobs = comment_updates(server, bob, key).await;
    assert_eq!(bobs.len(), 1);
    assert_eq!(bobs[0]["id"], update["id"]);
    assert!(
        carol_mention["text"]
            .as_str()
            .unwrap()
            .ends_with("“@bob @carol Review this revision.”")
    );
    let detail = list_page(server, bob, &update_path, &[]).await;
    assert_eq!(detail["action"], Value::Null);
    assert_eq!(detail["records"][0]["kind"], "file");
    assert_eq!(detail["text"], carol_mention["text"]);
    assert_eq!(detail["text"], bobs[0]["text"]);
    assert_eq!(
        request(server, owner, Method::DELETE, &item, Value::Null)
            .await
            .status(),
        StatusCode::OK
    );
    hints.hint("person", "inbox").await.unwrap();
    assert!(comment_updates(server, bob, key).await.is_empty());
    assert_mention_hidden(server, bob, &update_path).await;
}

async fn assert_removed_mention(
    server: &Server,
    owner: &Value,
    bob: &Value,
    session: &Value,
    file: &str,
) {
    let key = file.split('/').nth_back(1).unwrap();
    let comment = add(
        server,
        owner,
        file,
        json!({"body":"@bob The estimate needs checking."}),
    )
    .await;
    let update = wait_for_comment_update(server, bob, key).await;
    let mut hints = events(server, session, "/v1/namespaces/team/changes")
        .await
        .unwrap();
    let path = format!("{file}/{}/text", comment["number"]);
    let response = confirm_removal(server, owner, &path).await;
    assert_eq!(response.status(), StatusCode::OK);
    hints.hint("person", "inbox").await.unwrap();
    let detail = list_page(
        server,
        bob,
        &format!("{INBOX}/{}", update["id"].as_str().unwrap()),
        &[],
    )
    .await;
    let text = detail["text"].as_str().unwrap();
    let remover = comment["author"]["name"].as_str().unwrap();
    assert!(text.contains(&format!("Removed by {remover} · ")));
    assert!(!text.contains("The estimate needs checking."));
}

async fn edit_file_mention(server: &Server, owner: &Value, item: &str) {
    let members = format!("{}/members", namespace_space_path(SPACE));
    let added = request(
        server,
        owner,
        Method::POST,
        &members,
        json!({"person":"carol","role":"contributor"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let edit = request(
        server,
        owner,
        Method::PATCH,
        item,
        json!({"body":"@bob @carol Review this revision."}),
    )
    .await;
    assert_eq!(edit.status(), StatusCode::OK);
}

async fn bob_session(server: &Server, device: &str) -> Value {
    server
        .create_session(
            "127.0.0.1",
            Some(device),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn assert_mention_read_state(server: &Server, update: &Value, first: &Value, second: &Value) {
    let list = format!("{INBOX}?unread=true");
    let counts = format!("{INBOX}/counts");
    let get = |path| get_inbox(server, second["access_token"].as_str().unwrap(), path);
    let has_update = |page: Value| {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == *update)
    };
    assert!(has_update(get(&list).await.unwrap()));
    let unread = get(&counts).await.unwrap()["unread"].as_u64().unwrap();
    let marked = mark_read_ok(
        server,
        first["access_token"].as_str().unwrap(),
        "team",
        Some(&Uuid::now_v7().to_string()),
        &json!({"update":update,"read":true}),
    )
    .await
    .unwrap();
    assert_eq!(marked, 1);
    assert!(!has_update(get(&list).await.unwrap()));
    assert_eq!(
        get(&counts).await.unwrap()["unread"].as_u64().unwrap() + 1,
        unread
    );
}

async fn assert_rule_proposal_mention(server: &Server, owner: &Value, bob: &Value) {
    let collection = format!("{}/knowledge", namespace_space_path(SPACE));
    let entry = seed(server, owner, "guide").await;
    let key = entry["key"].as_str().unwrap();
    let entry_path = by_key(key);
    let marked = mark(server, owner, &entry_path, true).await;
    let rule = format!("{entry_path}/rule");
    let proposed = request(
        server,
        bob,
        Method::POST,
        &rule,
        json!({"version":marked["version"],"rule":false}),
    )
    .await;
    assert_eq!(proposed.status(), StatusCode::CREATED);
    let proposed: Value = proposed.json().await.unwrap();
    let request_row = &proposed["requests"][0];
    let child = request_row["proposals"][0]["id"].as_str().unwrap();
    let path = format!("{collection}/proposals/{child}/comments");
    space_member(server, owner, Method::PATCH, "admin").await;
    let comment = add(
        server,
        owner,
        &path,
        json!({"body":"@bob Check the current rule."}),
    )
    .await;
    let update = wait_for_comment_update(server, bob, key).await;
    let update_path = format!("{INBOX}/{}", update["id"].as_str().unwrap());
    let detail = list_page(server, bob, &update_path, &[]).await;
    assert_eq!(detail["records"][0]["key"], key);
    assert_eq!(detail["records"][1]["key"], request_row["key"]);
    assert!(request_row["short_link"].is_string());
    assert_eq!(
        detail["records"][1]["short_link"],
        request_row["short_link"]
    );
    assert_eq!(detail["records"][0]["state"], "In force");
    assert_eq!(detail["records"][1]["state"], "Pending");
    assert_eq!(detail["record_id"], detail["records"][0]["id"]);
    assert_eq!(
        detail["records"][1]["title"],
        format!("Knowledge proposal for {key}")
    );
    assert_eq!(
        detail["records"][1]["read_command"],
        format!(
            "lorebay request show {} --space team/{SPACE}",
            request_row["key"].as_str().unwrap()
        )
    );
    space_member(server, owner, Method::PATCH, "contributor").await;
    assert_mention_hidden(server, bob, &update_path).await;
    assert_browser_removal(server, owner, &path, &comment).await;
}

async fn assert_mention_hidden(server: &Server, person: &Value, path: &str) {
    assert_problem(
        request(server, person, Method::GET, path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

async fn wait_for_comment_update(server: &Server, person: &Value, key: &str) -> Value {
    let page = wait_for_inbox_update(
        server,
        person["access_token"].as_str().unwrap(),
        PEOPLE_UPDATES,
        |row| is_comment_update(row, key),
    )
    .await
    .expect("The newly mentioned member receives an update");
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| is_comment_update(row, key))
        .unwrap()
        .clone()
}

async fn comment_updates(server: &Server, person: &Value, key: &str) -> Vec<Value> {
    let page = get_inbox(
        server,
        person["access_token"].as_str().unwrap(),
        PEOPLE_UPDATES,
    )
    .await
    .unwrap();
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| is_comment_update(row, key))
        .cloned()
        .collect()
}

fn is_comment_update(row: &Value, key: &str) -> bool {
    row["kind"] == "comment" && row["record_key"] == key
}

#[tokio::test]
async fn remove_comment_preserves_result_reply_for_cli_owner() {
    let server = Server::configured_with_users(USERS, |config| {
        config["release"]["comments"] = json!(true);
        config["audit"] = json!(true);
    })
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    grant_org_admin(&server, &owner, "alice").await;
    let agent = authorize_for(&server, &owner, "Report agent").await;
    let (result, _) = records(&server, &agent).await;
    let bob = login(&server, "bob").await;
    space_member(&server, &owner, Method::POST, "admin").await;

    assert_active_removal(&server, &owner, &bob, &agent, &result).await;
    server.stop().await;
}

async fn assert_active_removal(
    server: &Server,
    owner: &Value,
    bob: &Value,
    agent: &Value,
    result: &str,
) {
    let start = add(server, owner, result, json!({"body":"Review the result."})).await;
    let body = "The internal estimate is obsolete.";
    let add_key = Uuid::now_v7().to_string();
    let payload = json!({"body":body, "reply_to":start["number"]});
    let added = send(
        server,
        bob,
        (Method::POST, result, &add_key),
        payload.clone(),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let original = added.json::<Value>().await.unwrap()["comment"].clone();
    for field in ["removed_by", "removed_at"] {
        assert_eq!(original.get(field), Some(&Value::Null));
    }
    let item = format!("{result}/{}", original["number"]);
    let path = format!("{item}/text");
    let key = Uuid::now_v7().to_string();
    assert_removal_preview(server, owner, result, &original, (&path, &key)).await;
    assert_removal_refused(server, agent, &path, "caller.person_only").await;
    assert_removal_refused(server, bob, &path, "access.role_not_allowed").await;
    let removed = assert_comment_removed(
        send(
            server,
            owner,
            (Method::DELETE, &path, &key),
            json!({"confirm":true}),
        )
        .await,
        &original,
        &start["author"],
    )
    .await;
    let replay = send(server, bob, (Method::POST, result, &add_key), payload).await;
    assert_eq!(replay.status(), StatusCode::CREATED);
    assert_eq!(replay.json::<Value>().await.unwrap()["comment"], removed);
    assert_removal_repeat(server, owner, &path, &key, &removed).await;
    assert_removal_audit(server, owner, body).await;
    assert_removal_preserves_reply(server, owner, bob, (result, &item), &removed).await;
}

async fn assert_removal_preview(
    server: &Server,
    owner: &Value,
    result: &str,
    original: &Value,
    (path, key): (&str, &str),
) {
    let preview = assert_problem(
        send(server, owner, (Method::DELETE, path, key), json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let task = result.split('/').nth_back(1).unwrap();
    assert_eq!(
        preview["errors"],
        json!([{
            "field":"confirm", "code":"required",
            "detail":"Confirm that this comment's text can't be brought back."
        }])
    );
    assert_eq!(
        preview["preview"],
        json!([format!(
            "The text of comment 2 on {task}'s result will be removed, and can't be brought back."
        )])
    );
    assert_eq!(
        list_page(server, owner, result, &[]).await["items"][1],
        *original
    );
}

async fn assert_removal_refused(server: &Server, caller: &Value, path: &str, code: &str) {
    let problem = assert_problem(
        confirm_removal(server, caller, path).await,
        StatusCode::FORBIDDEN,
        code,
    )
    .await;
    if code == "access.role_not_allowed" {
        assert_eq!(
            problem["detail"],
            "Only an Owner of Team can remove a comment's text."
        );
    }
}

async fn confirm_removal(server: &Server, caller: &Value, path: &str) -> reqwest::Response {
    let input = json!({"confirm":true});
    request(server, caller, Method::DELETE, path, input).await
}

async fn assert_comment_removed(
    response: reqwest::Response,
    original: &Value,
    remover: &Value,
) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    let response: Value = response.json().await.unwrap();
    let comment = &response["comment"];
    assert_eq!(response, json!({"outcome":"done", "comment":comment}));
    assert_eq!(comment["state"], "text_removed");
    assert_eq!(comment["body"], Value::Null);
    assert_eq!(comment["mentions"], json!([]));
    assert_eq!(comment["removed_by"], *remover);
    assert!(chrono::DateTime::parse_from_rfc3339(comment["removed_at"].as_str().unwrap()).is_ok());
    for field in [
        "id",
        "number",
        "thread",
        "author",
        "version",
        "created_at",
        "edited_at",
    ] {
        assert_eq!(comment[field], original[field], "{field} survives removal");
    }
    comment.clone()
}

async fn assert_removal_repeat(
    server: &Server,
    owner: &Value,
    path: &str,
    key: &str,
    removed: &Value,
) {
    for repeat in [key, &Uuid::now_v7().to_string()] {
        let response = send(
            server,
            owner,
            (Method::DELETE, path, repeat),
            json!({"confirm":true}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.json::<Value>().await.unwrap()["comment"], *removed);
    }
}

async fn assert_removal_audit(server: &Server, owner: &Value, body: &str) {
    let audit = list_page(
        server,
        owner,
        "/v1/namespaces/team/audit-events",
        &[("kind", "comment.removed")],
    )
    .await;
    let items = audit["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"], "comment.removed");
    assert!(!items[0].to_string().contains(body));
}

async fn assert_removal_preserves_reply(
    server: &Server,
    owner: &Value,
    author: &Value,
    (path, item): (&str, &str),
    removed: &Value,
) {
    for (caller, status, code) in [
        (author, StatusCode::CONFLICT, "comment.text_removed"),
        (owner, StatusCode::FORBIDDEN, "comment.not_author"),
    ] {
        assert_problem(
            request(
                server,
                caller,
                Method::PATCH,
                item,
                json!({"body":"Restore the body."}),
            )
            .await,
            status,
            code,
        )
        .await;
    }
    assert_problem(
        request(server, author, Method::DELETE, item, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let start = format!("{path}/1");
    assert_eq!(
        request(server, owner, Method::DELETE, &start, Value::Null)
            .await
            .status(),
        StatusCode::OK
    );
    assert_problem(
        confirm_removal(server, owner, &format!("{start}/text")).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let listed = list_page(server, owner, path, &[]).await;
    assert_eq!(listed["items"][0]["state"], "deleted");
    assert_eq!(listed["items"][1], *removed);
    let reply = add(
        server,
        author,
        path,
        json!({"body":"I checked the estimate.", "reply_to":2}),
    )
    .await;
    assert_eq!(reply["thread"], 1);
}

async fn assert_browser_removal(server: &Server, owner: &Value, path: &str, comment: &Value) {
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let item = format!("{path}/{}/text", comment["number"]);
    let response = server
        .internal(Method::DELETE, &item, "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({"confirm":true}))
        .send()
        .await
        .unwrap();
    let removed = assert_comment_removed(response, comment, &comment["author"]).await;
    let listed = list_page(server, owner, path, &[]).await;
    assert_eq!(listed["items"][0], removed);
}

#[tokio::test]
async fn personal_token_cannot_remove_comment_text() {
    let server = Server::configured_with_users(USERS, |config| {
        config["release"]["comments"] = json!(true);
        config["sign_in"]["fresh_for"] = json!("15m");
    })
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let created = personal_tokens::token(
        &server,
        &browser,
        json!({"name":"release-bot","can":"read-write"}),
    )
    .await;
    let token = json!({"access_token":created["secret"]});
    let agent = authorize_for(&server, &owner, "Report agent").await;
    let (path, _) = records(&server, &agent).await;
    let comment = add(&server, &owner, &path, json!({"body":"Keep the figures."})).await;
    let item = format!("{path}/{}/text", comment["number"]);
    let response = confirm_removal(&server, &token, &item).await;
    assert_problem(response, StatusCode::FORBIDDEN, "token.control").await;
    let page = list_page(&server, &owner, &path, &[]).await;
    assert_eq!(page["items"][0]["body"], "Keep the figures.");
    server.stop().await;
}
