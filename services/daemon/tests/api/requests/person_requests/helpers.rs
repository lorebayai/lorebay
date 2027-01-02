use crate::helpers::done_result;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use super::knowledge_proposals::authorize_claude_agent;
use crate::knowledge::helpers::change as change_knowledge;
use crate::tasks::helpers as tasks;

use crate::helpers::{
    Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for, create_space, list_page,
    login, namespace_space_path, request, request_key,
};

/// Sam and Juno, and Dana's agent Harbor holding a task in their space.
pub async fn setup_team() -> (Server, Value, Value, Value, Value) {
    setup_team_configured(|_| {}).await
}

/// [`setup_team`] with extra daemon configuration for the test server.
pub async fn setup_team_configured(
    configure: impl FnOnce(&mut Value),
) -> (Server, Value, Value, Value, Value) {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        configure,
    )
    .await;
    let sam = server.tokens().await;
    create_space(&server, &sam, "Team").await;
    tasks::space_member(&server, &sam, Method::POST, "owner").await;
    let juno = authorize_claude_agent(&server, &sam, "Juno").await;
    let dana = login(&server, "bob").await;
    let harbor = authorize_for(&server, &dana, "Harbor").await;
    let task = tasks::create(&server, &harbor, "team", "Improve guide").await;
    (server, sam, juno, harbor, task)
}

pub fn knowledge_path() -> String {
    format!("{}/knowledge", namespace_space_path("team"))
}

pub fn requests_path() -> String {
    format!("{}/requests", namespace_space_path("team"))
}

pub fn submit_path() -> String {
    format!("{}/knowledge/propose", namespace_space_path("team"))
}

pub async fn proposal_path(server: &Server, key: &str) -> String {
    let id = if key.starts_with("R-") {
        let owner = server.tokens().await;
        let parent = read(server, &owner, key).await;
        assert_eq!(parent["proposals"].as_array().unwrap().len(), 1);
        parent["proposals"][0]["id"].as_str().unwrap().to_owned()
    } else {
        key.to_owned()
    };
    format!("{}/knowledge/proposals/{id}", namespace_space_path("team"))
}

pub async fn setup() -> (Server, Value) {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    (server, owner)
}

pub async fn setup_without_step_up() -> (Server, Value) {
    let server = Server::executable_configured(None, |config| {
        config["release"]["step_up"] = json!(false);
    })
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    (server, owner)
}

pub async fn body(response: Response, status: StatusCode) -> Value {
    let observed = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(observed, status, "{body}");
    let body = done_result(body);
    if let Some(requests) = body.get("requests").and_then(Value::as_array) {
        assert_eq!(requests.len(), 1);
        let mut submitted = requests[0].clone();
        let ids = submitted
            .as_object_mut()
            .unwrap()
            .remove("proposal_ids")
            .unwrap();
        assert_eq!(ids.as_array().unwrap().len(), 1);
        assert!(
            submitted["proposals"]
                .as_array()
                .unwrap()
                .iter()
                .any(|proposal| proposal["id"] == ids[0])
        );
        submitted
    } else {
        body
    }
}

pub fn batch(mut proposal: Value) -> Value {
    let task = proposal
        .as_object_mut()
        .and_then(|proposal| proposal.remove("task_id"));
    let mut body = json!({"proposals": [proposal]});
    if let Some(task) = task {
        body["task_id"] = task;
    }
    body
}

pub fn creation(name: &str) -> Value {
    json!({"action":"create", "path":name, "summary":"Summary", "content":"Content"})
}

pub fn by_key(key: &str) -> String {
    format!("{}/{key}", requests_path())
}

pub async fn submit_response(server: &Server, caller: &Value, request_body: Value) -> Response {
    request(
        server,
        caller,
        Method::POST,
        &submit_path(),
        batch(request_body),
    )
    .await
}

pub async fn submit(server: &Server, caller: &Value, request_body: Value) -> Value {
    submit_in(server, caller, "team", request_body).await
}

pub async fn submit_in(server: &Server, caller: &Value, space: &str, proposal: Value) -> Value {
    let path = format!("{}/knowledge/propose", namespace_space_path(space));
    let response = request(server, caller, Method::POST, &path, batch(proposal)).await;
    body(response, StatusCode::CREATED).await
}

pub async fn read(server: &Server, caller: &Value, key: &str) -> Value {
    list_page(server, caller, &by_key(key), &[]).await
}

pub async fn approve(server: &Server, caller: &Value, key: &str) -> Value {
    let current = read(server, caller, key).await;
    let proposal = current["proposals"][0]["id"].as_str().unwrap().to_owned();
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/approve", proposal_path(server, &proposal).await),
            json!({"hash":current["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub async fn reject(server: &Server, caller: &Value, key: &str) -> Value {
    let current = read(server, caller, key).await;
    let proposal = current["proposals"][0]["id"].as_str().unwrap().to_owned();
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/decline", proposal_path(server, &proposal).await),
            json!({"text":"Superseded","hash":current["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub async fn seed(server: &Server, owner: &Value, name: &str) -> Value {
    let mut input = creation(name);
    input.as_object_mut().unwrap().remove("action");
    body(
        request(server, owner, Method::POST, &knowledge_path(), input).await,
        StatusCode::CREATED,
    )
    .await
}

pub async fn entry(server: &Server, caller: &Value, key: &str) -> Value {
    list_page(server, caller, &format!("{}/{key}", knowledge_path()), &[]).await
}

pub fn with_task(mut body: Value, task: &Value) -> Value {
    body["task_id"] = task["task_id"].clone();
    body
}

pub async fn submit_from_task(server: &Server, agent: &Value, task: &Value) -> Value {
    body(
        request(
            server,
            agent,
            Method::POST,
            &submit_path(),
            batch(with_task(json!({"action":"create","path":"Agent guide","summary":"Summary","content":"Content","rationale":"Improve the guide"}), task)),
        )
        .await,
        StatusCode::CREATED,
    )
    .await
}

pub async fn submit_deleted_targets(server: &Server, owner: &Value, agent: &Value, task: &Value) {
    let seeded = seed(server, owner, "Deleted guide").await;
    let key = seeded["key"].as_str().unwrap();
    delete_entry(server, owner, key).await;
    let result = submit(
        server,
        agent,
        with_task(
            json!({"action":"change","version":2,"rationale":"Restore the guide","target_path":"deleted GUIDE","summary":"Restore summary"}),
            task,
        ),
    )
    .await;
    let proposal = result["proposals"].as_array().unwrap().last().unwrap();
    assert_eq!(proposal["base_version"], 2);
    assert_eq!(
        proposal["target"],
        json!({"kind":"entry","id":seeded["id"],"key":key,"short_link":null,"path":"Deleted guide","title":"Deleted guide","version":2})
    );
    assert_eq!(result["key"], request_key(1));
    assert_eq!(result["task_title"], "Improve guide");
    assert_eq!(
        read(server, owner, &request_key(1)).await["proposals"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["new_summary"],
        "Restore summary"
    );
    assert_problem(
        submit_response(
            server,
            owner,
            json!({"action":"delete","version":2,"target_key":key}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.entry_removed",
    )
    .await;
    assert_problem(
        submit_response(
            server,
            agent,
            json!({"action":"delete","version":2,"target_key":key}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let restore = read(server, owner, &request_key(1)).await;
    assert_eq!(
        restore["proposals"].as_array().unwrap().last().unwrap()["status"],
        "pending"
    );
}

pub async fn versions(server: &Server, caller: &Value, key: &str) -> Value {
    list_page(
        server,
        caller,
        &format!("{}/{key}/history", knowledge_path()),
        &[("limit", "100")],
    )
    .await["items"]
        .clone()
}

pub async fn prior_entry(server: &Server, caller: &Value, key: &str, version: i64) -> Value {
    list_page(
        server,
        caller,
        &format!("{}/{key}", knowledge_path()),
        &[("r", &version.to_string())],
    )
    .await
}

pub async fn change_entry(server: &Server, owner: &Value, key: &str, changes: Value) -> Value {
    change_knowledge(
        server,
        owner,
        &format!("{}/{key}", knowledge_path()),
        changes,
    )
    .await
}

pub async fn delete_entry(server: &Server, owner: &Value, key: &str) -> Value {
    let version = entry(server, owner, key).await["version"].as_i64().unwrap();
    body(
        request(
            server,
            owner,
            Method::DELETE,
            &format!("{}/{key}?version={version}", knowledge_path()),
            Value::Null,
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub fn assert_version(
    version: &Value,
    number: i64,
    kind: &str,
    person: &str,
    person_request: Option<&str>,
) {
    assert_eq!(version["version"], number);
    assert_eq!(version["kind"], kind);
    let provenance = &version["provenance"];
    // A request's version is applied by its approver, a direct write by its writer.
    let applied_by = match person_request {
        Some(_) => &provenance["approved_by"],
        None => &provenance["written_by"]["person"],
    };
    assert_eq!(applied_by["name"], person);
    assert!(provenance["at"].is_string());
    assert_eq!(version["request_key"], json!(person_request));
}

pub async fn revise(server: &Server, caller: &Value, key: &str, mut changes: Value) -> Value {
    changes["proposal_id"] = read(server, caller, key).await["proposals"][0]["id"].clone();
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/revisions", by_key(key)),
            changes,
        )
        .await,
        StatusCode::CREATED,
    )
    .await
}

pub async fn approve_revision(server: &Server, caller: &Value, key: &str, revision: i64) -> Value {
    let current = read(server, caller, key).await;
    assert_eq!(current["proposals"][0]["revision"], revision);
    let proposal = current["proposals"][0]["id"].as_str().unwrap().to_owned();
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/approve", proposal_path(server, &proposal).await),
            json!({"hash":current["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}
