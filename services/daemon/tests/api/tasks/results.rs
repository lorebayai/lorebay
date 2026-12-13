use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::join_agent_in_space;
use crate::helpers::{
    Server, assert_problem, authorize_for, call, call_error, list_page, login, millis, request,
    task_key, with_millis,
};

use super::helpers::{
    SPACE, assert_task_space, create, mcp_task, read, setup, space_member, tasks_path,
};

#[tokio::test]
async fn update_task_keeps_result_versions_and_refuses_stale_replacements() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Versioned work").await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    assert_unwritten(&server, &person, &path).await;
    let first = call(
        &server,
        &agent,
        "update_task",
        json!({
            "task_id":task["task_id"], "result":"First result"
        }),
    )
    .await;
    assert_eq!(first["result_version"], 1);
    let peer = authorize_for(&server, &person, "Continuing agent").await;
    call(
        &server,
        &peer,
        "claim_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    let second = replace(
        &server,
        &peer,
        &task,
        json!({"result":"Second result", "result_version":1}),
    )
    .await;
    assert_eq!(second["result_version"], 2);
    refuse_stale(&server, &peer, &task, &second).await;
    refuse_version_without_result(&server, &peer, &task, &second).await;
    let third = call(&server, &peer, "update_task", json!({
        "task_id":task["task_id"], "result":"", "result_version":second["result_version"], "state":"done"
    })).await;
    assert_eq!(third["result_version"], 3);
    assert_eq!(third["result"], "");
    let history = list_page(&server, &person, &path, &[("include_results", "true")]).await;
    assert_task_space(&server, &person, &history).await;
    assert_eq!(history["task_id"], task["task_id"]);
    assert_result_history(&history, &first, &second, &third);
    check_pages(&server, &peer, &history["results"]).await;
    let fourth = with_millis(
        replace(
            &server,
            &peer,
            &task,
            json!({"result":"", "result_version":3}),
        )
        .await,
    );
    assert_eq!(fourth["result_version"], 4);
    assert_eq!(fourth["state_changed_at"], third["state_changed_at"]);
    assert_eq!(fourth["ended_at"], third["ended_at"]);
    server.stop().await;
}

#[tokio::test]
async fn update_task_serializes_result_writes_at_same_version() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Concurrent work").await;
    let first = replace(
        &server,
        &agent,
        &task,
        json!({"result":"First", "result_version":null}),
    )
    .await;
    assert_eq!(first["result_version"], 1);
    let path = format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap());
    let (left, right) = tokio::join!(
        request(
            &server,
            &agent,
            Method::PATCH,
            &path,
            json!({"result":"Left", "result_version":1})
        ),
        request(
            &server,
            &agent,
            Method::PATCH,
            &path,
            json!({"result":"Right", "result_version":1})
        )
    );
    let (success, conflict) = if left.status() == StatusCode::OK {
        (left, right)
    } else {
        (right, left)
    };
    assert_eq!(success.status(), StatusCode::OK);
    let winner = success.json::<Value>().await.unwrap();
    assert_eq!(winner["result_version"], 2);
    assert_problem(conflict, StatusCode::CONFLICT, "task.result_changed").await;
    assert_eq!(read(&server, &person, &task_key(1)).await, winner);
    let history = list_page(
        &server,
        &person,
        &format!("{}/{}", tasks_path(), task_key(1)),
        &[("include_results", "true")],
    )
    .await["results"]
        .clone();
    assert_eq!(history["items"].as_array().unwrap().len(), 2);
    assert_eq!(history["items"][0]["result"], winner["result"]);
    server.stop().await;
}

#[tokio::test]
async fn read_task_results_checks_membership_and_history_queries() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Shared results").await;
    replace(&server, &agent, &task, json!({"result":"Shared"})).await;
    let bob = login(&server, "bob").await;
    let viewer = authorize_for(&server, &bob, "Reader").await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    let results = format!("{path}?include_results=true");
    assert_problem(
        request(&server, &bob, Method::GET, &results, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    space_member(&server, &person, Method::POST, "viewer").await;
    join_agent_in_space(&server, &bob, &viewer, server.space_id(), "Reader").await;
    for caller in [&bob, &viewer] {
        let history = list_page(&server, caller, &path, &[("include_results", "true")]).await;
        assert_eq!(history["results"]["items"][0]["result"], "Shared");
    }
    let task = call(
        &server,
        &viewer,
        "get_task",
        json!({
            "task_id":task["task_id"],"include_results":true
        }),
    )
    .await;
    let web =
        list_page(&server, &bob, &path, &[("include_results", "true")]).await["results"].clone();
    assert_eq!(
        (
            &task["results"]["data"],
            &task["results"]["meta"]["next_cursor"]
        ),
        (&with_millis(web["items"].clone()), &web["next_cursor"])
    );
    check_history_queries(&server, &viewer).await;
    space_member(&server, &person, Method::DELETE, "").await;
    assert_problem(
        request(&server, &viewer, Method::GET, &results, Value::Null).await,
        StatusCode::FORBIDDEN,
        "space.sponsor_removed",
    )
    .await;
    server.stop().await;
}

fn assert_result_history(history: &Value, first: &Value, second: &Value, third: &Value) {
    assert_eq!(
        with_millis(history["results"]["items"].clone()),
        json!([
            {"version":3,"result":"","person":"alice","agent_name":"Continuing agent","agent_id":third["agent_id"],"created_at":third["last_activity_at"]},
            {"version":2,"result":"Second result","person":"alice","agent_name":"Continuing agent","agent_id":second["agent_id"],"created_at":millis(&second["last_activity_at"])},
            {"version":1,"result":"First result","person":"alice","agent_name":"Research agent","agent_id":first["agent_id"],"created_at":first["last_activity_at"]}
        ])
    );
}

async fn replace(server: &Server, agent: &Value, task: &Value, changes: Value) -> Value {
    let response = request(
        server,
        agent,
        Method::PATCH,
        &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
        changes,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let changed = response.json::<Value>().await.unwrap();
    assert_task_space(server, agent, &changed).await;
    assert_eq!(changed["task_id"], task["task_id"]);
    changed
}

async fn refuse_stale(server: &Server, agent: &Value, task: &Value, expected: &Value) {
    for version in [json!(1), Value::Null] {
        let changes = json!({"result":"Lost update", "result_version":version, "state":"done", "title":"Lost title"});
        let mut finish = changes.clone();
        finish.as_object_mut().unwrap().remove("title");
        let response = request(
            server,
            agent,
            Method::POST,
            &format!(
                "{}/{}/finish",
                tasks_path(),
                task["task_id"].as_str().unwrap()
            ),
            finish,
        )
        .await;
        assert_problem(response, StatusCode::CONFLICT, "task.result_changed").await;
        let mut arguments = changes;
        arguments["task_id"] = task["task_id"].clone();
        assert_eq!(
            call_error(server, agent, "update_task", arguments).await["code"],
            "task.result_changed"
        );
    }
    assert_eq!(
        call_error(
            server,
            agent,
            "update_task",
            json!({
                "task_id":task["task_id"], "result":"Omitted version"
            })
        )
        .await["code"],
        "task.result_changed"
    );
    assert_eq!(&read(server, agent, &task_key(1)).await, expected);
}

async fn check_pages(server: &Server, agent: &Value, history: &Value) {
    let task_id = read(server, agent, &task_key(1)).await["task_id"].clone();
    let first = call(
        server,
        agent,
        "get_task",
        json!({
            "task_id":task_id, "include_results":true, "page_size":2
        }),
    )
    .await;
    let mut web = mcp_task(
        list_page(
            server,
            agent,
            &format!("{}/{}", tasks_path(), task_key(1)),
            &[("include_results", "true"), ("limit", "2")],
        )
        .await,
    );
    web["results"] = json!({"data":web["results"]["items"], "meta":{"next_cursor":web["results"]["next_cursor"]}});
    assert_eq!(first, web);
    assert_eq!(
        first["results"]["data"],
        with_millis(json!(history["items"].as_array().unwrap()[..2]))
    );
    let cursor = first["results"]["meta"]["next_cursor"].as_str().unwrap();
    let last = call(
        server,
        agent,
        "get_task",
        json!({
            "task_id":task_id, "include_results":true, "page_size":2, "cursor":cursor
        }),
    )
    .await;
    let web = list_page(
        server,
        agent,
        &format!("{}/{}", tasks_path(), task_key(1)),
        &[
            ("include_results", "true"),
            ("limit", "2"),
            ("cursor", cursor),
        ],
    )
    .await["results"]
        .clone();
    let page = &last["results"];
    assert_eq!(
        (&page["data"], &page["meta"]["next_cursor"]),
        (&with_millis(web["items"].clone()), &web["next_cursor"])
    );
    assert_eq!(
        last["results"]["data"],
        with_millis(json!([history["items"][2]]))
    );
    assert_eq!(last["results"]["meta"], json!({}));
}

async fn assert_unwritten(server: &Server, person: &Value, path: &str) {
    assert_eq!(
        list_page(server, person, path, &[("include_results", "true")]).await["results"]["items"],
        json!([])
    );
    assert_eq!(
        read(server, person, &task_key(1)).await["result_version"],
        0
    );
}

async fn check_history_queries(server: &Server, agent: &Value) {
    let task_id = read(server, agent, &task_key(1)).await["task_id"].clone();
    for query in [
        "include_results=true&include_outline=true",
        "include_results=true&cursor=invalid",
        "include_results=true&limit=0",
    ] {
        assert_problem(
            request(
                server,
                agent,
                Method::GET,
                &format!("{}/{}?{query}", tasks_path(), task_key(1)),
                Value::Null,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    for arguments in [
        json!({"include_results":true,"include_outline":true}),
        json!({"include_results":true,"cursor":"invalid"}),
        json!({"include_results":true,"page_size":0}),
    ] {
        let mut arguments = arguments;
        arguments["task_id"] = task_id.clone();
        assert_eq!(
            call_error(server, agent, "get_task", arguments).await["code"],
            "request.invalid_query"
        );
    }
}

async fn refuse_version_without_result(
    server: &Server,
    agent: &Value,
    task: &Value,
    expected: &Value,
) {
    assert_problem(
        request(
            server,
            agent,
            Method::PATCH,
            &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
            json!({"title":"Must not apply", "result_version":2}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        call_error(
            server,
            agent,
            "update_task",
            json!({"task_id":task["task_id"],"title":"Must not apply","result_version":2})
        )
        .await["code"],
        "request.invalid_body"
    );
    assert_eq!(&read(server, agent, &task_key(1)).await, expected);
}
