use lorebay_core::decode_task_id;
use sea_orm::sea_query::{Alias, Expr, ExprTrait};
use std::collections::BTreeSet;
use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::accounts::device_sign_in::{codes, decide, exchange};

use crate::helpers::{
    DEVICE_A, Server, assert_problem, authorize_for, create_password_session_ok, create_space,
    list_page, namespace_space_path, request, two_people,
};

pub const SPACE: &str = "team";

pub fn tasks_path() -> String {
    format!("{}/tasks", namespace_space_path(SPACE))
}

pub async fn setup() -> (Server, Value, Value) {
    setup_on(two_people().await).await
}

/// The same team, space and agent on a server started another way.
pub async fn setup_on(server: Server) -> (Server, Value, Value) {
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

pub fn without_reader_hints(mut task: Value) -> Value {
    let fields = task.as_object_mut().unwrap();
    fields.remove("hears_next_chat");
    fields.remove("agent_active");
    fields.remove("sponsor_can_rework");
    fields.remove("offering");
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
    if method == Method::POST {
        let response = request(
            server,
            owner,
            method,
            &members,
            json!({"person":"bob","role":role}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        return;
    }
    let path = format!("{members}/bob");
    let mut body = if method == Method::DELETE {
        json!({"confirm":false})
    } else {
        json!({"role":role,"confirm":false})
    };
    let response = request(server, owner, method.clone(), &path, body.clone()).await;
    let response = if response.status() == StatusCode::UNPROCESSABLE_ENTITY {
        let preview = response.json::<Value>().await.unwrap();
        let confirmation = preview["confirmation"].as_str().unwrap();
        body["confirm"] = json!(true);
        body["confirmation"] = json!(confirmation);
        request(server, owner, method, &path, body).await
    } else {
        response
    };
    assert_eq!(response.status(), StatusCode::OK);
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

pub async fn assert_task_paths(server: &Server, callers: &[&Value], expected: &Value) {
    let spaces: BTreeSet<_> = [
        SPACE,
        expected["space"]["id"].as_str().unwrap(),
        expected["space"]["slug"].as_str().unwrap(),
    ]
    .into_iter()
    .collect();
    let expected = without_reader_hints(expected.clone());
    for caller in callers {
        for &space in &spaces {
            for task in [
                expected["key"].as_str().unwrap(),
                expected["task_id"].as_str().unwrap(),
            ] {
                let path = format!("{}/tasks/{task}", namespace_space_path(space));
                assert_eq!(
                    without_reader_hints(list_page(server, caller, &path, &[]).await),
                    expected
                );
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
