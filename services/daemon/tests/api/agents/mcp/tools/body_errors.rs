use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    ACCEPT_TYPES, NEWEST_VERSION, Server, VERSION_HEADER, assert_problem, authorize_for,
    call_error, create_space, invoke, knowledge_key, list_page, request, request_body, task_key,
};
use crate::requests::person_requests::helpers::{batch, requests_path, submit_path};
use crate::tasks::helpers::{self as tasks, SPACE, tasks_path};

const MALFORMED: (StatusCode, &str) = (StatusCode::BAD_REQUEST, "validation.malformed");
const FAILED: (StatusCode, &str) = (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed");

#[tokio::test]
async fn mcp_refuses_more_json_values_than_valid_call_holds() {
    let (server, _, agent) = setup().await;
    let mut body = request_body("tools/list", NEWEST_VERSION);
    body["params"]["values"] = json!(vec![0; 100_000]);
    let response = server
        .client
        .post(format!(
            "http://{}{}",
            server.address,
            server.mcp_path().await
        ))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, NEWEST_VERSION)
        .header("mcp-method", "tools/list")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_problem(response, StatusCode::BAD_REQUEST, "validation.malformed").await;
    server.stop().await;
}

#[tokio::test]
async fn ask_question_names_wrong_option() {
    let (server, _, agent) = setup().await;
    let error = call_error(
        &server,
        &agent,
        "ask_question",
        json!({"question":"When?", "options":[{"label":"Today"}, {"recommended":true}, false]}),
    )
    .await;
    assert_eq!(
        error["errors"],
        json!([{
            "field":"options[1].label", "code":"required", "detail":"`options[1].label` is required."
        }])
    );
    server.stop().await;
}

#[tokio::test]
async fn ask_question_names_blank_option() {
    let (server, _, agent) = setup().await;
    let error = call_error(
        &server,
        &agent,
        "ask_question",
        json!({"question":"When?", "options":[{"label":"Today"}, {"label":"<!-- no label -->"}]}),
    )
    .await;
    assert_eq!(error["errors"][0]["field"], "options[1].label");
    server.stop().await;
}

#[tokio::test]
async fn list_people_names_invalid_person_id_item() {
    let (server, _, agent) = setup().await;
    for (ids, field) in [
        (json!(["not-a-uuid"]), "person_id[0]"),
        (
            json!(["00000000-0000-0000-0000-00000000000A"]),
            "person_id[0]",
        ),
        (json!([Uuid::now_v7(), "not-a-uuid"]), "person_id[1]"),
    ] {
        let error = call_error(&server, &agent, "list_people", json!({"person_id":ids})).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], field);
        assert_eq!(error["errors"][0]["code"], "invalid");
    }
    server.stop().await;
}

#[tokio::test]
async fn create_task_names_invalid_body_fields() {
    let (server, person, agent) = setup().await;
    let target = ("start_task", Method::POST, tasks_path());
    let body = json!({"space_id":server.space_id()});
    assert_nul_task_body(&server, &agent, target, body, "title").await;
    for (body, field, code, message) in [
        (json!({}), "title", "required", "`title` is required."),
        (
            json!({"title":false}),
            "title",
            "invalid",
            "`title` must be a string.",
        ),
        (
            json!({"title":"Valid", "unknown":"private-sentinel"}),
            "unknown",
            "invalid",
            "Unknown argument `unknown`.",
        ),
        (
            json!({"title":"Valid", "a`b":"private-sentinel"}),
            "a`b",
            "invalid",
            "Unknown argument `a`b`.",
        ),
    ] {
        let mut arguments = body.clone();
        arguments["space_id"] = json!(server.space_id());
        let error = call_error(&server, &agent, "start_task", arguments).await;
        assert_error(&error, field, code, message);
        let response = request(&server, &agent, Method::POST, &tasks_path(), body).await;
        assert_problem(response, StatusCode::BAD_REQUEST, "validation.malformed").await;
    }
    let error = call_error(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(), "title":"Valid", "parent":false}),
    )
    .await;
    assert_error(&error, "parent", "invalid", "`parent` must be a string.");
    let error = call_error(
        &server,
        &agent,
        "start_task",
        json!({"planned":1, "unknown":true}),
    )
    .await;
    assert_eq!(
        error["errors"],
        json!([
            {"field":"planned", "code":"invalid", "detail":"Unknown argument `planned`."},
            {"field":"unknown", "code":"invalid", "detail":"Unknown argument `unknown`."},
            {"field":"title", "code":"required", "detail":"`title` is required."}
        ])
    );
    assert_eq!(
        list_page(&server, &person, &tasks_path(), &[]).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn propose_knowledge_names_invalid_action_fields() {
    let (server, person, agent) = setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Original").await;
    let original = tasks::read(&server, &person, &task_key(1)).await;
    for (body, field, code, message) in [
        (
            json!({"action":"create", "summary":"Summary", "content":"Content"}),
            "path",
            "required",
            "`path` is required.",
        ),
        (
            json!({"action":"create", "path":"Guide", "content":"Content"}),
            "summary",
            "required",
            "`summary` is required.",
        ),
        (
            json!({"action":"create", "path":"Guide", "summary":"Summary"}),
            "content",
            "required",
            "`content` is required.",
        ),
        (
            json!({"action":"private-sentinel"}),
            "action",
            "invalid",
            "`action` must be one of `change`, `create`, `delete`.",
        ),
        (
            json!({"action":"create", "path":"Guide", "summary":"Summary", "content":"Content", "target_entry_id":"private-sentinel"}),
            "target_entry_id",
            "invalid",
            "`target_entry_id` is not accepted.",
        ),
        (
            json!({"action":"delete","version":1, "target_entry_id":knowledge_key(1), "name":"private-sentinel"}),
            "name",
            "invalid",
            "`name` is not accepted.",
        ),
    ] {
        let error = request_errors(&server, &person, &agent, &task, (body, FAILED)).await;
        assert_error(&error, field, code, message);
    }
    for (body, field, code, message) in [
        (json!({}), "action", "required", "`action` is required."),
        (
            json!({"action":"delete","version":1, "target_entry_id":knowledge_key(1), "a`b":"private-sentinel"}),
            "a`b",
            "invalid",
            "Unknown argument `a`b`.",
        ),
    ] {
        let error = request_errors(&server, &person, &agent, &task, (body, MALFORMED)).await;
        assert_error(&error, field, code, message);
    }
    assert_refused_request_fields(&server, &agent, &task).await;
    assert_nothing_requested(&server, &person, &original).await;
    server.stop().await;
}

#[tokio::test]
async fn propose_knowledge_names_wrongly_typed_body_fields() {
    let (server, person, agent) = setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Original").await;
    let original = tasks::read(&server, &person, &task_key(1)).await;
    for (body, field) in [
        (json!({"action":5}), "action"),
        (json!({"action":false}), "action"),
        (json!({"action":{"private-sentinel":true}}), "action"),
        (
            json!({"action":"create", "path":5, "summary":"Summary", "content":"Content"}),
            "path",
        ),
        (
            json!({"action":"create", "path":{"private-sentinel":true}, "summary":"Summary", "content":"Content"}),
            "path",
        ),
        (
            json!({"action":"delete","version":1, "target_entry_id":5}),
            "target_entry_id",
        ),
        (
            json!({"action":"delete","version":1, "target_entry_id":["private-sentinel"]}),
            "target_entry_id",
        ),
        (
            json!({"action":"change","version":1, "target_entry_id":knowledge_key(1), "summary":false}),
            "summary",
        ),
    ] {
        let error = request_errors(&server, &person, &agent, &task, (body, MALFORMED)).await;
        assert_error(
            &error,
            field,
            "invalid",
            &format!("`{field}` must be a string."),
        );
    }
    assert_nothing_requested(&server, &person, &original).await;
    server.stop().await;
}

#[tokio::test]
async fn change_task_names_invalid_body_fields() {
    let (server, person, agent) = setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Original").await;
    let original = tasks::read(&server, &person, &task_key(1)).await;
    let path = format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap());
    let body = json!({"task_id":task["task_id"]});
    let update = ("change_task", Method::PATCH, path.clone());
    assert_nul_task_body(&server, &agent, update, body.clone(), "result.next").await;
    let checkpoint = (
        "add_checkpoint",
        Method::POST,
        format!("{path}/checkpoints"),
    );
    assert_nul_task_body(&server, &agent, checkpoint, body, "headline").await;
    for (changes, (field, code, detail), (http_status, http_code)) in [
        (
            json!({"title":"Must not apply", "result_version":1}),
            (
                "result_version",
                "invalid",
                "Unknown argument `result_version`.",
            ),
            MALFORMED,
        ),
        (
            json!({"result":{"headline":"x".repeat(201)}}),
            (
                "result.headline",
                "too_long",
                "Text has 201 characters; the limit is 200.",
            ),
            FAILED,
        ),
    ] {
        let mut arguments = changes.clone();
        arguments["task_id"] = task["task_id"].clone();
        let error = call_error(&server, &agent, "change_task", arguments).await;
        assert_error(&error, field, code, detail);
        let response = request(&server, &agent, Method::PATCH, &path, changes).await;
        let problem = assert_problem(response, http_status, http_code).await;
        if http_status == StatusCode::UNPROCESSABLE_ENTITY {
            assert_eq!(problem["errors"], error["errors"]);
        }
    }
    let error = call_error(
        &server,
        &agent,
        "change_task",
        json!({"title":"Must not apply"}),
    )
    .await;
    assert_error(&error, "task_id", "required", "`task_id` is required.");
    assert_eq!(tasks::read(&server, &person, &task_key(1)).await, original);
    server.stop().await;
}

#[tokio::test]
async fn start_task_reports_body_when_json_is_not_object() {
    let (server, person, agent) = setup().await;
    let mut body = request_body("tools/call", NEWEST_VERSION);
    body["params"]["name"] = json!("start_task");
    let mcp = server.mcp_path().await;
    let missing = server
        .client
        .post(format!("http://{}{mcp}", server.address))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, NEWEST_VERSION)
        .header("mcp-method", "tools/call")
        .header("mcp-name", "start_task")
        .json(&body)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        missing["result"]["structuredContent"]["errors"],
        json!([
            {"field":"title", "code":"required", "detail":"`title` is required."}
        ])
    );
    let error = call_error(&server, &agent, "start_task", Value::Null).await;
    assert_eq!(
        error["errors"],
        missing["result"]["structuredContent"]["errors"]
    );
    for body in [json!([]), json!(false), json!("private-sentinel"), json!(0)] {
        let response = request(&server, &agent, Method::POST, &tasks_path(), body.clone()).await;
        let problem =
            assert_problem(response, StatusCode::BAD_REQUEST, "validation.malformed").await;
        assert!(!problem.to_string().contains("private-sentinel"));
        let result = invoke(&server, &agent, "start_task", body, NEWEST_VERSION).await;
        assert_eq!(result["isError"], true);
        assert_error(
            &result["structuredContent"],
            "body",
            "invalid",
            "`body` must be a JSON object.",
        );
    }
    let response = server
        .client
        .post(format!("{}{}", server.api_base(), tasks_path()))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("content-type", "application/json")
        .body("{\"title\":\"private-sentinel\"")
        .send()
        .await
        .unwrap();
    let problem = assert_problem(response, StatusCode::BAD_REQUEST, "validation.malformed").await;
    assert!(!problem.to_string().contains("private-sentinel"));
    assert_eq!(
        list_page(&server, &person, &tasks_path(), &[]).await["items"],
        json!([])
    );
    server.stop().await;
}

async fn request_errors(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    (body, (status, code)): (Value, (StatusCode, &str)),
) -> Value {
    let mut arguments = body.clone();
    arguments["task_id"] = task["task_id"].clone();
    arguments["rationale"] = json!("Improve the guide");
    let error = call_error(server, agent, "propose_knowledge", arguments.clone()).await;
    for (caller, body) in [(agent, web_names(&arguments)), (person, web_names(&body))] {
        let response = request(server, caller, Method::POST, &submit_path(), batch(body)).await;
        let problem = assert_problem(response, status, code).await;
        if status == StatusCode::UNPROCESSABLE_ENTITY {
            assert_eq!(problem["errors"], web_names(&error["errors"]));
        }
    }
    error
}

fn web_names(value: &Value) -> Value {
    serde_json::from_str(&value.to_string().replace("target_entry_id", "target_key")).unwrap()
}

async fn assert_nothing_requested(server: &Server, person: &Value, original: &Value) {
    assert_eq!(tasks::read(server, person, &task_key(1)).await, *original);
    assert_eq!(
        list_page(server, person, &requests_path(), &[]).await["items"],
        json!([])
    );
}

async fn assert_refused_request_fields(server: &Server, agent: &Value, task: &Value) {
    let error = call_error(
        server,
        agent,
        "propose_knowledge",
        json!({"rationale":"Improve the guide","task_id":task["task_id"], "action":"delete","version":1, "target_entry_id":knowledge_key(1),
            "name":"private-sentinel", "summary":"private-sentinel", "content":"private-sentinel"}),
    )
    .await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(
        error["errors"],
        json!([
            {"field":"name", "code":"invalid", "detail":"`name` is not accepted."},
            {"field":"summary", "code":"invalid", "detail":"`summary` is not accepted."},
            {"field":"content", "code":"invalid", "detail":"`content` is not accepted."}
        ])
    );
    assert!(!error.to_string().contains("private-sentinel"));
}

fn assert_error(error: &Value, field: &str, code: &str, message: &str) {
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(
        error["errors"],
        json!([{"field":field, "code":code, "detail":message}])
    );
    assert!(!error.to_string().contains("private-sentinel"));
}

async fn assert_nul_task_body(
    server: &Server,
    agent: &Value,
    (tool, method, path): (&str, Method, String),
    mut arguments: Value,
    field: &str,
) {
    if let Some((outer, inner)) = field.split_once('.') {
        arguments[outer] = json!({inner: "Bad\0text"});
    } else {
        arguments[field] = json!("Bad\0text");
    }
    let error = call_error(server, agent, tool, arguments.clone()).await;
    assert_error(&error, field, "invalid", "Must not contain NUL bytes.");
    arguments.as_object_mut().unwrap().remove("task_id");
    arguments.as_object_mut().unwrap().remove("space_id");
    let problem = assert_problem(
        request(server, agent, method, &path, arguments).await,
        FAILED.0,
        FAILED.1,
    )
    .await;
    assert_eq!(problem["errors"], error["errors"]);
}

async fn setup() -> (Server, Value, Value) {
    let server = Server::executable().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = authorize_for(&server, &person, "Research agent").await;
    (server, person, agent)
}
