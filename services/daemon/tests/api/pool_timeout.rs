use std::time::Duration;

use futures_util::future::join_all;
use lorebay_http::SERVER_TIMEOUT;
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::agents::agent_files::helpers::{complete, register};
use crate::helpers::{
    ACCEPT_TYPES, DEVICE_A, NEWEST_VERSION, Server, TEST_USERNAME, VERSION_HEADER, assert_problem,
    create_password_session_ok, file_url, namespace_path, oauth, pause_postgres_event_log,
    read_headers, request, request_body, upload_ok, wait_for_postgres_locks,
};
use crate::tasks::helpers::{SPACE, create, setup_on, tasks_path};

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no LOCK TABLE statement"
)]
async fn pool_timeout_returns_retryable_unavailability_and_recovers_on_postgres() {
    let capacity = json!({"database_connections": 3, "advanced": {"database": {"wait": "1s"}}});
    let (server, person, agent) = setup_with_pool(capacity).await;
    let database = server.open_database().await;
    if database.get_database_backend() != DbBackend::Postgres {
        database.close().await.unwrap();
        server.stop().await;
        return;
    }
    let task = create(&server, &agent, SPACE, "Contended task").await;
    let download = prepare_download(&server, &person, &agent, &task).await;
    let operations = authenticated_operations(&server, &agent, &task).await;
    let _event_log_visibility = pause_postgres_event_log().await;
    let lock = database.begin().await.unwrap();
    lock.execute_raw(Statement::from_string(
        DbBackend::Postgres,
        "LOCK TABLE space_task IN ACCESS EXCLUSIVE MODE",
    ))
    .await
    .unwrap();
    let mut blockers = block_pool(&server, &agent);
    let observer = server.open_database().await;
    wait_for_postgres_locks(&observer, 3).await;
    let probes = join_all(
        timeout_requests(&server, &person, &agent, &download)
            .await
            .into_iter()
            .map(async |(seconds, exit_code, request)| {
                let answer = request.timeout(Duration::from_secs(seconds)).send();
                assert_timeout(answer.await.unwrap(), exit_code).await;
            }),
    );
    tokio::join!(probes, refuse_operations(operations));
    lock.rollback().await.unwrap();
    drop(_event_log_visibility);
    while let Some(response) = blockers.join_next().await {
        assert_eq!(response.unwrap().status(), StatusCode::OK);
    }
    let response = request(
        &server,
        &person,
        Method::GET,
        &namespace_path("/spaces"),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    observer.close().await.unwrap();
    database.close().await.unwrap();
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no LOCK TABLE statement"
)]
async fn request_timeout_answers_calls_held_by_lock_and_by_pool_on_postgres() {
    let capacity = json!({"database_connections": 3, "request_timeout": "1s"});
    let (server, person, agent) = setup_with_pool(capacity).await;
    let database = server.open_database().await;
    if database.get_database_backend() != DbBackend::Postgres {
        database.close().await.unwrap();
        server.stop().await;
        return;
    }
    let task = create(&server, &agent, SPACE, "Contended task").await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let _event_log_visibility = pause_postgres_event_log().await;
    let lock = database.begin().await.unwrap();
    lock.execute_raw(Statement::from_string(
        DbBackend::Postgres,
        "LOCK TABLE space_task IN ACCESS EXCLUSIVE MODE",
    ))
    .await
    .unwrap();
    let mut held = JoinSet::new();
    for (exit_code, call) in task_reads(&server, &agent, &browser, &task).await {
        held.spawn(async move { assert_timeout(call.send().await.unwrap(), exit_code).await });
    }
    let observer = server.open_database().await;
    wait_for_postgres_locks(&observer, 3).await;
    let spaces = namespace_path("/spaces");
    let queued = request(&server, &person, Method::GET, &spaces, Value::Null).await;
    assert_timeout(queued, json!(8)).await;
    while let Some(answered) = held.join_next().await {
        answered.unwrap();
    }
    lock.rollback().await.unwrap();
    let response = request(&server, &agent, Method::GET, &tasks_path(), Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    observer.close().await.unwrap();
    database.close().await.unwrap();
    server.stop().await;
}

/// A team on a server that, on Postgres, takes `capacity`.
async fn setup_with_pool(capacity: Value) -> (Server, Value, Value) {
    let server = Server::configured(|config| {
        let url = config["database_url"].as_str();
        if url.is_some_and(|url| url.starts_with("postgres")) {
            config["capacity"] = capacity;
        }
    })
    .await;
    setup_on(server).await
}

/// A Web API, an MCP and a browser read of the task, each with the exit code its refusal holds.
async fn task_reads(
    server: &Server,
    agent: &Value,
    browser: &Value,
    task: &Value,
) -> [(Value, RequestBuilder); 3] {
    let agent = agent["access_token"].as_str().unwrap();
    let mcp = server.mcp_path().await;
    let mut list = request_body("tools/call", NEWEST_VERSION);
    list["params"]["name"] = json!("list_tasks");
    list["params"]["arguments"] = json!({"space_id": server.space_id()});
    let seen = format!(
        "/v1/namespaces/team/since-you-looked?read=live_view&space={}&task={}",
        server.space_id(),
        task["task_id"].as_str().unwrap()
    );
    [
        (
            json!(8),
            server
                .client
                .get(format!("{}{}", server.api_base(), tasks_path()))
                .bearer_auth(agent),
        ),
        (
            json!(8),
            server
                .client
                .post(format!("http://{}{mcp}", server.address))
                .bearer_auth(agent)
                .header("accept", ACCEPT_TYPES)
                .header(VERSION_HEADER, NEWEST_VERSION)
                .header("mcp-method", "tools/call")
                .header("mcp-name", "list_tasks")
                .json(&list),
        ),
        (
            Value::Null,
            server
                .internal(Method::GET, &seen, "127.0.0.1")
                .bearer_auth(browser["access_token"].as_str().unwrap()),
        ),
    ]
}

async fn assert_timeout(response: Response, exit_code: Value) {
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["retry-after"], "1");
    let problem = assert_problem(
        response,
        StatusCode::SERVICE_UNAVAILABLE,
        SERVER_TIMEOUT.code,
    )
    .await;
    assert_eq!(problem["title"], SERVER_TIMEOUT.title);
    assert_eq!(
        problem["detail"],
        "lorebayd is busy. Try again in a moment."
    );
    assert_eq!(problem["exit_code"], exit_code);
}

async fn authenticated_operations(
    server: &Server,
    agent: &Value,
    task: &Value,
) -> Vec<(TcpStream, Vec<u8>)> {
    let task_id = task["task_id"].as_str().unwrap();
    let mut mcp = request_body("tools/call", NEWEST_VERSION);
    mcp["params"]["name"] = json!("add_checkpoint");
    mcp["params"]["arguments"] = json!({"task_id": task_id, "headline": "MCP timeout"});
    let mut operations = Vec::new();
    for (path, body) in [
        (
            format!("/api{}/{task_id}/checkpoints", tasks_path()),
            json!({"headline": "Web API timeout"}),
        ),
        (server.mcp_path().await, mcp),
    ] {
        let body = serde_json::to_vec(&body).unwrap();
        let mut stream = TcpStream::connect(server.address).await.unwrap();
        let token = agent["access_token"].as_str().unwrap();
        let headers = format!(
            "POST {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nAccept: {ACCEPT_TYPES}\r\n{VERSION_HEADER}: {NEWEST_VERSION}\r\nmcp-method: tools/call\r\nmcp-name: add_checkpoint\r\nContent-Length: {}\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n",
            server.address,
            body.len()
        );
        stream.write_all(headers.as_bytes()).await.unwrap();
        // Reading the body starts only after authentication has returned its connection.
        assert!(
            read_headers(&mut stream)
                .await
                .starts_with("HTTP/1.1 100 Continue")
        );
        operations.push((stream, body));
    }
    operations
}

async fn refuse_operations(operations: Vec<(TcpStream, Vec<u8>)>) {
    join_all(operations.into_iter().map(async |(mut stream, body)| {
        stream.write_all(&body).await.unwrap();
        let mut response = Vec::new();
        timeout(Duration::from_secs(40), stream.read_to_end(&mut response))
            .await
            .unwrap()
            .unwrap();
        let response = String::from_utf8(response).unwrap();
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(
            headers.starts_with("HTTP/1.1 503 Service Unavailable"),
            "{response}"
        );
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("retry-after: 1"))
        );
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("content-type: application/problem+json"))
        );
        let body: Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["code"], SERVER_TIMEOUT.code);
        assert_eq!(body["title"], SERVER_TIMEOUT.title);
        assert_eq!(body["status"], SERVER_TIMEOUT.status);
        assert_eq!(body["detail"], "lorebayd is busy. Try again in a moment.");
        assert_eq!(body["exit_code"], 8);
    }))
    .await;
}

fn block_pool(server: &Server, agent: &Value) -> JoinSet<Response> {
    let mut requests = JoinSet::new();
    for _ in 0..3 {
        let request = server
            .client
            .get(format!("{}{}", server.api_base(), tasks_path()))
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .timeout(Duration::from_secs(90));
        requests.spawn(async move { request.send().await.unwrap() });
    }
    requests
}

async fn timeout_requests(
    server: &Server,
    person: &Value,
    agent: &Value,
    download: &Value,
) -> Vec<(u64, Value, RequestBuilder)> {
    let origin = format!("http://{}", server.address);
    let mcp = server.mcp_path().await;
    vec![
        (40, json!(8), server.client.get(format!("{}{}", server.api_base(), namespace_path("/spaces")))
            .bearer_auth(person["access_token"].as_str().unwrap())),
        (40, json!(8), server.client.post(format!("{origin}{mcp}"))
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("accept", ACCEPT_TYPES).header(VERSION_HEADER, NEWEST_VERSION)
            .header("mcp-method", "tools/list")
            .json(&request_body("tools/list", NEWEST_VERSION))),
        (20, json!(8), server.client.post(format!("{origin}{}", oauth("/register")))
            .json(&json!({"client_name": "Overload client", "redirect_uris": ["http://127.0.0.1:49152/callback"], "token_endpoint_auth_method": "none"}))),
        (20, json!(8), server.client.post(format!("{origin}{}", oauth("/device")))
            .form(&[("client_id", "lorebay-cli")])),
        (40, json!(8), server.client.get(file_url(server, download["url"].as_str().unwrap())).bearer_auth(person["access_token"].as_str().unwrap())),
        (40, Value::Null, server.internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
            .header("Lorebay-Device", DEVICE_A)
            .json(&json!({"method": "password", "login": TEST_USERNAME, "password": "wrong-password"}))),
    ]
}

async fn prepare_download(server: &Server, _person: &Value, agent: &Value, task: &Value) -> Value {
    let file = register(server, agent, task, 12).await;
    upload_ok(server, agent, &file, "File content").await;
    let key = file["key"].as_str().unwrap();
    assert_eq!(
        complete(server, agent, &file).await.status(),
        StatusCode::CREATED
    );
    json!({"url":format!("{}/v1/namespaces/team/spaces/{SPACE}/files/{key}/content",server.api_base())})
}
