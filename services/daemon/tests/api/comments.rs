use crate::accounts::personal_tokens;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, assert_problem, authorize_for, create_password_session_ok, create_space,
    grant_org_admin, list_page, login, namespace_path, namespace_space_path, request,
};
use crate::idempotency::send;
use crate::knowledge::helpers::{by_key, mark, seed};
use crate::requests::inbox::wait_for_inbox_update;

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
async fn comment_retry_refuses_author_demoted_to_viewer() {
    let (server, owner) = server_with_comments().await;
    let agent = authorize_for(&server, &owner, "Report agent").await;
    let task = create(&server, &agent, SPACE, "Review totals").await;
    let task_path = format!(
        "{}/tasks/{}",
        namespace_space_path(SPACE),
        task["key"].as_str().unwrap()
    );
    let finished = request(
        &server,
        &agent,
        Method::POST,
        &format!("{task_path}/finish"),
        json!({"state":"done","result":{"headline":"Totals checked"}}),
    )
    .await;
    assert_eq!(finished.status(), StatusCode::OK);
    let path = format!("{task_path}/comments");
    let bob = login(&server, "bob").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let body = json!({"body":"Check the totals."});
    let key = Uuid::now_v7().to_string();
    let posted = send(&server, &bob, (Method::POST, &path, &key), body.clone()).await;
    assert_eq!(posted.status(), StatusCode::CREATED);

    space_member(&server, &owner, Method::PATCH, "viewer").await;
    let replay = send(&server, &bob, (Method::POST, &path, &key), body).await;
    assert_problem(replay, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
    server.stop().await;
}

#[tokio::test]
async fn proposal_comment_mention_is_hidden_after_recipient_demotion() {
    let (server, owner) = server_with_comments().await;
    let entry = seed(&server, &owner, "guide").await;
    let key = entry["key"].as_str().unwrap();
    let path = by_key(key);
    let marked = mark(&server, &owner, &path, true).await;
    let bob = login(&server, "bob").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let proposal = request(
        &server,
        &bob,
        Method::POST,
        &format!("{path}/rule"),
        json!({"rule":false, "version":marked["version"]}),
    )
    .await;
    assert_eq!(proposal.status(), StatusCode::CREATED);
    let proposal: Value = proposal.json().await.unwrap();
    let child = proposal["requests"][0]["proposals"][0]["id"]
        .as_str()
        .unwrap();
    let path = format!(
        "{}/knowledge/proposals/{child}/comments",
        namespace_space_path(SPACE)
    );
    space_member(&server, &owner, Method::PATCH, "admin").await;
    add(
        &server,
        &owner,
        &path,
        json!({"body":"@bob Check the rule."}),
    )
    .await;

    let inbox = namespace_path("/inbox");
    let mentions_entry = |row: &Value| row["kind"] == "comment" && row["record_key"] == key;
    let page = wait_for_inbox_update(
        &server,
        bob["access_token"].as_str().unwrap(),
        &format!("{inbox}?kind=people_and_spaces"),
        mentions_entry,
    )
    .await
    .unwrap();
    let item = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| mentions_entry(row))
        .unwrap();
    let detail = format!("{inbox}/{}", item["id"].as_str().unwrap());
    let shown = request(&server, &bob, Method::GET, &detail, Value::Null).await;
    assert_eq!(shown.status(), StatusCode::OK);

    space_member(&server, &owner, Method::PATCH, "contributor").await;
    let hidden = request(&server, &bob, Method::GET, &detail, Value::Null).await;
    assert_problem(hidden, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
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
