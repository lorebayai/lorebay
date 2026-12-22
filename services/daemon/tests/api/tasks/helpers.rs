use lorebay_core::decode_task_id;
use sea_orm::ConnectionTrait;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::device_sign_in::{codes, decide, exchange};

use crate::helpers::{
    DEVICE_A, Server, assert_invalid_cursor_times, assert_problem, authorize_for,
    create_password_session_ok, create_space, list_page, list_response, namespace_space_path,
    request, task_key, two_people, with_millis,
};

pub const SPACE: &str = "team";

pub fn tasks_path() -> String {
    format!("{}/tasks", namespace_space_path(SPACE))
}

pub fn mcp_task(task: Value) -> Value {
    let mut task = with_millis(task);
    assert!(task.as_object_mut().unwrap().remove("space").is_some());
    task
}

pub async fn setup() -> (Server, Value, Value) {
    let server = two_people().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = authorize_for(&server, &person, "Research agent").await;
    (server, person, agent)
}

pub async fn create(server: &Server, tokens: &Value, space: &str, title: &str) -> Value {
    let response = request(
        server,
        tokens,
        Method::POST,
        &format!("{}/tasks", namespace_space_path(space)),
        json!({"title":title}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

pub async fn plan(server: &Server, tokens: &Value, parent: &Value, title: &str) -> Value {
    let response = request(
        server,
        tokens,
        Method::POST,
        &tasks_path(),
        json!({"title":title,"parent":parent["task_id"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

pub async fn checkpoint_request(
    server: &Server,
    tokens: &Value,
    space: &str,
    id: &str,
    content: &str,
) -> Response {
    request(
        server,
        tokens,
        Method::POST,
        &format!("{}/tasks/{id}/checkpoints", namespace_space_path(space)),
        json!({"headline":content}),
    )
    .await
}

pub async fn append(server: &Server, tokens: &Value, task: &Value, content: &str) -> Value {
    let response = checkpoint_request(
        server,
        tokens,
        SPACE,
        task["task_id"].as_str().unwrap(),
        content,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

pub async fn read(server: &Server, tokens: &Value, key: &str) -> Value {
    let task = list_page(server, tokens, &format!("{}/{key}", tasks_path()), &[]).await;
    assert_task_space(server, tokens, &task).await;
    task
}

pub async fn outline(server: &Server, tokens: &Value, key: &str) -> Value {
    list_page(
        server,
        tokens,
        &format!("{}/{key}/history", tasks_path()),
        &[("limit", "100")],
    )
    .await["items"]
        .clone()
}

pub async fn space_member(server: &Server, owner: &Value, method: Method, role: &str) {
    let members = format!("{}/members", namespace_space_path("team"));
    let (path, body, status) = match method {
        Method::POST => (
            members,
            json!({"person":"bob","role":role}),
            StatusCode::CREATED,
        ),
        Method::DELETE => (
            format!("{members}/bob"),
            json!({"confirm":true}),
            StatusCode::OK,
        ),
        _ => (
            format!("{members}/bob"),
            json!({"role":role}),
            StatusCode::OK,
        ),
    };
    let response = request(server, owner, method, &path, body).await;
    assert_eq!(response.status(), status);
}

pub async fn read_checkpoint_pages(server: &Server, tokens: &Value, key: &str, expected: &[Value]) {
    let path = format!("{}/{key}", tasks_path());
    let mut rows = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut query = vec![("include_outline", "true"), ("limit", "2")];
        if let Some(cursor) = &cursor {
            query.push(("cursor", cursor));
        }
        let page = list_page(server, tokens, &path, &query).await;
        assert_eq!(page["key"], key);
        assert_task_space(server, tokens, &page).await;
        let checkpoints = &page["outline"];
        let items = checkpoints["items"].as_array().unwrap();
        assert!(items.len() <= 2);
        rows.extend(items.iter().cloned());
        assert!(rows.len() <= expected.len());
        match checkpoints["next_cursor"].as_str() {
            Some(next) => {
                assert_eq!(items.len(), 2);
                assert_ne!(cursor.as_deref(), Some(next));
                cursor = Some(next.to_owned());
            }
            None => break,
        }
    }
    assert_eq!(rows, expected);
}

pub async fn assert_checkpoint_cursors(
    server: &Server,
    person: &Value,
    bob: &Value,
    expected: &[Value],
) {
    let path = format!("{}/{}", tasks_path(), task_key(1));
    let history = format!("{path}/history");
    let page = list_page(
        server,
        person,
        &path,
        &[("include_outline", "true"), ("limit", "2")],
    )
    .await;
    let cursor = page["outline"]["next_cursor"].as_str().unwrap();
    let tail = list_page(server, person, &history, &[("cursor", cursor)]).await;
    assert_eq!(tail["items"], json!(&expected[2..]));
    assert_eq!(tail["count"], expected.len());
    assert_problem(
        list_response(
            &path,
            server,
            bob,
            &[("include_outline", "true"), ("cursor", cursor)],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    for query in [
        [("limit", "0")],
        [("limit", "101")],
        [("cursor", "invalid")],
    ] {
        assert_problem(
            list_response(&history, server, person, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    assert_invalid_cursor_times(server, person, &history, cursor, |time| time.to_string()).await;
    let agent = authorize_for(server, person, "Paging agent").await;
    let other = create(server, &agent, SPACE, "Other task").await;
    let other_path = format!(
        "{}/{}/history",
        tasks_path(),
        other["key"].as_str().unwrap()
    );
    assert_problem(
        list_response(&other_path, server, person, &[("cursor", cursor)]).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
}

pub async fn assert_task_space(server: &Server, tokens: &Value, task: &Value) {
    let space = list_page(server, tokens, &namespace_space_path(SPACE), &[]).await;
    assert_eq!(task["space"], active_task_space(&space));
    assert!(task["task_id"].is_string());
    assert!(task.get("id").is_none());
}

pub fn active_task_space(space: &Value) -> Value {
    json!({
        "id": space["id"],
        "slug": space["slug"],
        "name": space["name"],
        "state": "active",
        "archived_by": null,
        "archived_at": null, "hold": null,
    })
}

pub async fn assert_task_schema(server: &Server) {
    let response = server
        .client
        .get(format!(
            "http://{}/openapi.json",
            server.internal_listen_address
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let document = response.json::<Value>().await.unwrap();
    assert_task_list_parameters(&document);
    let schema = &document["paths"]["/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}"]["get"]
        ["responses"]["200"]["content"]["application/json"]["schema"];
    let task = unwrap_delivery_schema(&document, schema);
    let parts = task["allOf"].as_array().unwrap();
    let space_summary_ref = parts[0]["$ref"].as_str().unwrap();
    let space_summary = document
        .pointer(space_summary_ref.strip_prefix('#').unwrap())
        .unwrap();
    let summary_ref = space_summary["allOf"][0]["$ref"].as_str().unwrap();
    let summary = document
        .pointer(summary_ref.strip_prefix('#').unwrap())
        .unwrap();
    let task = &parts[1];
    assert!(
        task["required"]
            .as_array()
            .unwrap()
            .contains(&json!("space")),
        "Task details require a space"
    );
    let required = summary["required"].as_array().unwrap();
    assert!(required.contains(&json!("task_id")));
    assert_eq!(summary["properties"]["task_id"]["type"], "string");
    for schema in [summary, task] {
        assert!(schema["properties"].get("id").is_none());
    }
    assert_checkpoint_schema(&document, summary, &space_summary["allOf"][1]);
    assert_task_flag_schema(&document, summary);
    let space = &task["properties"]["space"];
    assert_task_space_schema(&document, space);
    assert_namespace_task_schema(&document, summary_ref, space);
}

fn assert_task_space_schema(document: &Value, schema: &Value) {
    let space_ref = schema["$ref"].as_str().unwrap();
    assert_eq!(*schema, json!({"$ref":space_ref}));
    let space = document
        .pointer(space_ref.strip_prefix('#').unwrap())
        .unwrap();
    let properties = space["properties"].as_object().unwrap();
    assert_eq!(properties.len(), 7);
    for field in ["id", "slug", "name", "state"] {
        assert!(
            space["required"]
                .as_array()
                .unwrap()
                .contains(&json!(field))
        );
        assert_eq!(space["properties"][field]["type"], "string");
    }
    for field in ["archived_by", "archived_at", "hold"] {
        assert!(properties.contains_key(field));
    }
}

fn unwrap_delivery_schema<'a>(document: &'a Value, schema: &Value) -> &'a Value {
    let wrapper = schema["allOf"].as_array().unwrap();
    let delivery_properties = wrapper[1]["properties"].as_object().unwrap();
    assert!(delivery_properties.contains_key("session_start"));
    assert!(delivery_properties.contains_key("space_context"));
    document
        .pointer(
            wrapper[0]["$ref"]
                .as_str()
                .unwrap()
                .strip_prefix('#')
                .unwrap(),
        )
        .unwrap()
}

fn assert_task_flag_schema(document: &Value, summary: &Value) {
    let flag_ref = summary["properties"]["flags"]["items"]["$ref"]
        .as_str()
        .unwrap();
    let flag = document
        .pointer(flag_ref.strip_prefix('#').unwrap())
        .unwrap();
    let kind_ref = flag["properties"]["kind"]["$ref"].as_str().unwrap();
    let kind = document
        .pointer(kind_ref.strip_prefix('#').unwrap())
        .unwrap();
    assert_eq!(
        kind["enum"],
        json!(["agent_silent", "claim_lapsed", "not_started", "quiet"])
    );
}

fn assert_task_list_parameters(document: &Value) {
    let path = "/v1/namespaces/{namespace}/spaces/{space}/tasks";
    let params = document["paths"][path]["get"]["parameters"]
        .as_array()
        .unwrap();
    for name in ["own", "claimable"] {
        let param = params.iter().find(|param| param["name"] == name).unwrap();
        assert_eq!(param["schema"]["type"], "boolean");
        assert_ne!(param["required"], true);
    }
    for name in ["limit", "cursor"] {
        assert!(params.iter().any(|param| param["name"] == name));
    }
    assert!(!params.iter().any(|param| param["name"] == "own_open"));
}

pub async fn assert_task_paths(server: &Server, callers: &[&Value], expected: &Value) {
    let spaces: BTreeSet<_> = [
        SPACE,
        expected["space"]["id"].as_str().unwrap(),
        expected["space"]["slug"].as_str().unwrap(),
    ]
    .into_iter()
    .collect();
    for caller in callers {
        for &space in &spaces {
            for task in [
                expected["key"].as_str().unwrap(),
                expected["task_id"].as_str().unwrap(),
            ] {
                let path = format!("{}/tasks/{task}", namespace_space_path(space));
                assert_eq!(&list_page(server, caller, &path, &[]).await, expected);
            }
        }
    }
}

pub async fn assert_task_tenant_boundary(
    server: &Server,
    person: &Value,
    task: &Value,
    missing: &Value,
) {
    let space = list_page(server, person, &namespace_space_path(SPACE), &[]).await;
    let team = list_page(server, person, "/v1/namespaces/team", &[]).await;
    let session = create_password_session_ok(server, DEVICE_A).await;
    let token = session["access_token"].as_str().unwrap();
    let personal = server
        .internal(Method::GET, "/v1/namespaces/alice", "127.0.0.1")
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(personal.status(), StatusCode::OK);
    let personal = personal.json::<Value>().await.unwrap();
    assert_eq!(personal["kind"], "personal");
    assert_ne!(personal["id"], team["id"]);
    assert_namespace_task_tenant_boundary(server, person, &session, missing).await;
    for space in [SPACE, space["id"].as_str().unwrap()] {
        let path = format!(
            "/v1/namespaces/alice/spaces/{space}/tasks/{}",
            task["task_id"].as_str().unwrap()
        );
        let response = server
            .internal(Method::GET, &path, "127.0.0.1")
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(
            &assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await,
            missing
        );
        assert_eq!(
            &assert_problem(
                request(server, person, Method::GET, &path, Value::Null).await,
                StatusCode::NOT_FOUND,
                "not_found.generic"
            )
            .await,
            missing
        );
    }
}

fn assert_namespace_task_schema(document: &Value, summary: &str, space: &Value) {
    let operation = &document["paths"]["/v1/namespaces/{namespace}/tasks"]["get"];
    assert_eq!(operation["operationId"], "list_namespace_tasks");
    let page = unwrap_delivery_schema(
        document,
        &operation["responses"]["200"]["content"]["application/json"]["schema"],
    );
    let parts = page["properties"]["items"]["items"]["allOf"]
        .as_array()
        .unwrap();
    assert_eq!(parts[0], json!({"$ref":summary}));
    assert_eq!(parts[1]["properties"]["space"], *space);
    assert_eq!(parts[1]["required"], json!(["space"]));
    for (status, codes) in [
        ("401", vec!["agent_sign_in.ended"]),
        (
            "403",
            vec![
                "agent.no_space",
                "agent.disconnected",
                "agent.declined",
                "agent.join_waiting",
                "space.sponsor_removed",
            ],
        ),
    ] {
        let description = operation["responses"][status]["description"]
            .as_str()
            .unwrap();
        for code in codes {
            assert!(
                description.contains(code),
                "The response documents this refusal"
            );
        }
    }
}

async fn assert_namespace_task_tenant_boundary(
    server: &Server,
    person: &Value,
    session: &Value,
    missing: &Value,
) {
    assert_eq!(
        &assert_problem(
            request(
                server,
                person,
                Method::GET,
                "/v1/namespaces/alice/tasks",
                Value::Null
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic"
        )
        .await,
        missing
    );
    let codes = codes(server).await;
    let decision = decide(server, &codes, session, "confirm", Some("alice")).await;
    assert_eq!(decision.status(), StatusCode::OK);
    let personal_token = exchange(server, "lorebay-cli", &codes).await;
    assert_eq!(personal_token.status(), StatusCode::OK);
    let personal_token = personal_token.json::<Value>().await.unwrap();
    assert_eq!(
        &assert_problem(
            request(
                server,
                &personal_token,
                Method::GET,
                "/v1/namespaces/team/tasks",
                Value::Null
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic"
        )
        .await,
        missing
    );
}

fn assert_checkpoint_schema(document: &Value, summary: &Value, space: &Value) {
    for field in ["group", "state_changed_at"] {
        assert!(summary["properties"].get(field).is_none());
        assert!(
            space["required"]
                .as_array()
                .unwrap()
                .contains(&json!(field))
        );
    }
    assert!(space["properties"].get("latest_checkpoint").is_none());
    assert!(
        summary["required"]
            .as_array()
            .unwrap()
            .contains(&json!("latest_checkpoint"))
    );
    let schemas = &document["components"]["schemas"];
    let shapes = ["Page_CheckpointResponse", "AgentCheckpointPreviewResponse"]
        .map(|name| json!({"$ref":format!("#/components/schemas/{name}")}));
    assert_eq!(
        schemas["TaskOutlineIncludeResponse"]["oneOf"],
        json!(shapes)
    );
    for (name, fields) in [
        ("AgentCheckpointPreviewResponse", vec!["items", "omitted"]),
        ("LatestCheckpointResponse", vec!["headline", "at"]),
        (
            "CheckpointResponse",
            vec!["id", "at", "agent", "headline", "body", "steps", "chapter"],
        ),
        (
            "CheckpointAddedResponse",
            vec!["outcome", "task_id", "key", "title", "checkpoint"],
        ),
    ] {
        let schema = &schemas[name];
        assert_eq!(
            schema["properties"].as_object().unwrap().len(),
            fields.len() + usize::from(name == "CheckpointAddedResponse")
        );
        for field in fields {
            assert!(
                schema["required"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(field)),
                "Checkpoint schemas require every response member"
            );
        }
    }
}

pub async fn abandon(server: &Server, task: &Value) {
    let database = server.open_database().await;
    lorebay_testkit::age_task(
        &database,
        Expr::col(Alias::new("random_id"))
            .eq(decode_task_id(task["task_id"].as_str().unwrap()).unwrap()),
    )
    .await
    .unwrap();
    database.close().await.unwrap();
}

pub async fn expire_claim(server: &Server, task: &Value, elapsed: Duration) {
    let database = server.open_database().await;
    lorebay_testkit::expire_claim(
        &database,
        Expr::col(Alias::new("random_id"))
            .eq(decode_task_id(task["task_id"].as_str().unwrap()).unwrap()),
        elapsed,
    )
    .await
    .unwrap();
    database.close().await.unwrap();
}

pub async fn seed_lapsed_return(server: &Server, task: &Value) {
    // The API cannot create a return caused by a lapsed claim on demand.
    let task_id = decode_task_id(task["task_id"].as_str().unwrap()).unwrap();
    let returned: DateTimeUtc = SystemTime::now().into();
    let lapsed = returned - chrono::Duration::days(1);
    let database = server.open_database().await;
    let updated = database
        .execute(
            &Query::update()
                .table(Alias::new("space_task"))
                .value(Alias::new("state"), "planned")
                .value(
                    Alias::new("person_id"),
                    Expr::col(Alias::new("planner_person_id")),
                )
                .value(Alias::new("lapsed_holder"), Expr::col(Alias::new("holder")))
                .value(Alias::new("holder"), Option::<uuid::Uuid>::None)
                .value(Alias::new("holding_sign_in_id"), Option::<uuid::Uuid>::None)
                .value(Alias::new("holding_session_key"), Option::<String>::None)
                .value(
                    Alias::new("claim_lapses_at"),
                    Option::<DateTimeWithTimeZone>::None,
                )
                .value(
                    Alias::new("claim_lease_started_at"),
                    Option::<DateTimeWithTimeZone>::None,
                )
                .value(Alias::new("claim_lapsed_at"), lapsed.fixed_offset())
                .value(Alias::new("quiet"), false)
                .value(Alias::new("state_changed_at"), returned.fixed_offset())
                .value(Alias::new("state_changed_by"), Option::<uuid::Uuid>::None)
                .value(
                    Alias::new("state_changed_agent_id"),
                    Option::<uuid::Uuid>::None,
                )
                .and_where(Expr::col(Alias::new("random_id")).eq(task_id))
                .and_where(Expr::col(Alias::new("state")).eq("working"))
                .and_where(Expr::col(Alias::new("planner_person_id")).is_not_null())
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(updated.rows_affected(), 1);
    database.close().await.unwrap();
}
