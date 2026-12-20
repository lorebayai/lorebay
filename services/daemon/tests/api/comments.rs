use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, assert_problem, authorize_for, create_password_session_ok, create_space,
    list_page, login, namespace_space_path, request,
};
use crate::idempotency::send;
use crate::space_members::helpers::USERS;
use crate::tasks::helpers::{SPACE, create, space_member};
use crate::users::rename_person;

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
