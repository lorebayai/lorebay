use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    Server, assert_problem, call, call_error, create_space, list_page, login, request,
};
use crate::idempotency::send;
use crate::tasks::helpers::{setup, space_member};

const GOALS: &str = "/v1/namespaces/team/spaces/team/goals";

fn input() -> Value {
    json!({"title":"Launch plan", "outcome":"The team can use the release", "checks":[{"wording":"The release is usable"}], "due":"2099-12-31"})
}

#[tokio::test]
async fn goals_answer_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let document: Value = server
        .internal(Method::GET, "/openapi.json", "127.0.0.1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let goal_path = "/v1/namespaces/{namespace}/spaces/{space}/goals";
    let context_path = "/v1/namespaces/{namespace}/spaces/{space}/personal-context";
    for (path, schema) in [(goal_path, "GoalSetRequest"), (context_path, "SetRequest")] {
        assert_eq!(
            document["paths"][path]["post"]["requestBody"]["content"]["application/json"]["schema"]
                ["$ref"],
            format!("#/components/schemas/{schema}")
        );
    }
    let schemas = &document["components"]["schemas"];
    assert!(schemas["GoalSetRequest"]["properties"]["checks"].is_object());
    assert!(schemas["SetRequest"]["properties"]["text"].is_object());
    let response = request(&server, &person, Method::POST, GOALS, input()).await;
    let status = response.status();
    let created: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["outcome"], "done");
    let goal = &created;
    let read = list_page(&server, &agent, &format!("{GOALS}/G-1"), &[]).await;
    let mcp = call(&server, &agent, "get_goal", json!({"goal_id":goal["id"]})).await;
    assert_eq!(read, mcp);
    let page = list_page(&server, &agent, GOALS, &[]).await;
    let mcp = call(
        &server,
        &agent,
        "list_goals",
        json!({"space_id":goal["space"]["id"]}),
    )
    .await;
    assert_eq!(page, mcp);
    let refused = call_error(&server, &agent, "list_goals", json!({"cursor":"invalid"})).await;
    assert_eq!(refused["errors"][0]["field"], "cursor");
    assert_eq!(refused["detail"], "Send a cursor this list returned.");
    assert_eq!(
        call_error(&server, &agent, "get_goal", json!({"goal_id":"G-1"})).await["code"],
        "not_found.generic"
    );
    server.stop().await;
}

#[tokio::test]
async fn keyed_set_goal_hides_a_private_space_from_an_outsider_agent() {
    let (server, person, agent) = setup().await;
    create_space(&server, &person, "Private goals").await;
    let private = "/v1/namespaces/team/spaces/private-goals/goals";
    for key in [None, Some(Uuid::now_v7().to_string())] {
        let response = if let Some(key) = key {
            send(&server, &agent, (Method::POST, private, &key), input()).await
        } else {
            request(&server, &agent, Method::POST, private, input()).await
        };
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    let response = send(
        &server,
        &agent,
        (Method::POST, GOALS, &Uuid::now_v7().to_string()),
        input(),
    )
    .await;
    assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
    space_member(&server, &person, Method::POST, "viewer").await;
    let viewer = login(&server, "bob").await;
    for key in [None, Some(Uuid::now_v7().to_string())] {
        let response = if let Some(key) = key {
            send(&server, &viewer, (Method::POST, GOALS, &key), input()).await
        } else {
            request(&server, &viewer, Method::POST, GOALS, input()).await
        };
        let problem =
            assert_problem(response, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
        assert_eq!(problem["detail"], "Viewers in Team don't set goals.");
    }
    server.stop().await;
}

#[tokio::test]
async fn goal_writes_answer_on_the_web_api_and_read_the_same_through_mcp() {
    let (server, person, agent) = setup().await;
    let mut terms = input();
    terms["constraints"] = json!("Ask before spending");
    request(&server, &person, Method::POST, GOALS, terms)
        .await
        .error_for_status()
        .unwrap();
    let path = format!("{GOALS}/G-1");
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = send(
            &server,
            &person,
            (Method::PATCH, &path, &key),
            json!({"version":1,"title":"Changed launch"}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.json::<Value>().await.unwrap()["terms"]["version"],
            2
        );
    }
    let response = request(
        &server,
        &person,
        Method::PATCH,
        &path,
        json!({"version":2,"constraints":null}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let value: Value = response.json().await.unwrap();
    assert_eq!(value["terms"]["version"], 3);
    assert_eq!(value["terms"]["constraints"], Value::Null);
    finish_goal_writes(&server, &person, &agent, &path).await;
    server.stop().await;
}

async fn finish_goal_writes(server: &Server, person: &Value, agent: &Value, path: &str) {
    let response = request(
        server,
        person,
        Method::PATCH,
        &format!("{path}/gates"),
        json!({"add":{"wording":"Ask first","person":"alice"}}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap()["terms"]["version"],
        4
    );
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{path}/drop"),
        json!({"reason":"Partner pulled out"}),
    )
    .await;
    let preview = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(preview["preview"], json!([]));
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{path}/drop"),
        json!({"reason":"Partner pulled out","confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.json::<Value>().await.unwrap()["state"], "dropped");
    reopen_and_read(server, person, agent, path).await;
}

#[tokio::test]
async fn keyed_goal_writes_hide_a_private_space_from_an_outsider_agent() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    create_space(&server, &person, "Private goals").await;
    let private = "/v1/namespaces/team/spaces/private-goals/goals";
    request(&server, &person, Method::POST, private, input())
        .await
        .error_for_status()
        .unwrap();
    for key in [None, Some(Uuid::now_v7().to_string())] {
        let path = format!("{private}/G-1");
        let body = json!({"version":1,"title":"Changed"});
        let response = if let Some(key) = key {
            send(&server, &agent, (Method::PATCH, &path, &key), body).await
        } else {
            request(&server, &agent, Method::PATCH, &path, body).await
        };
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    let response = send(
        &server,
        &agent,
        (
            Method::PATCH,
            &format!("{GOALS}/G-1"),
            &Uuid::now_v7().to_string(),
        ),
        json!({"version":1,"title":"Changed"}),
    )
    .await;
    let problem = assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
    assert_eq!(
        problem["detail"],
        format!(
            "G-1 is not changed. Only {} can edit G-1.",
            goal["owner"]["name"].as_str().unwrap()
        )
    );
    server.stop().await;
}

async fn reopen_and_read(server: &Server, person: &Value, agent: &Value, path: &str) {
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{path}/reopen"),
        json!({}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let reopened: Value = response.json().await.unwrap();
    assert_eq!(reopened["terms"]["version"], 5);
    let read = list_page(server, agent, path, &[]).await;
    assert_eq!(
        read,
        call(server, agent, "get_goal", json!({"goal_id":reopened["id"]})).await
    );
}
