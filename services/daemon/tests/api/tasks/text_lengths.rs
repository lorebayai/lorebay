use reqwest::{Method, StatusCode};
use serde_json::json;

use super::helpers::{SPACE, create, read, setup, setup_on, tasks_path};
use crate::helpers::{
    Server, assert_problem, escaped_notes, full_failed_finish, list_page, namespace_path, request,
};

#[tokio::test]
async fn task_title_uses_configured_length() {
    let server = Server::executable_configured(None, |config| {
        config["texts"]["title"] = json!(400);
    })
    .await;
    let (server, person, agent) = setup_on(server).await;
    let task = create(&server, &agent, SPACE, &"\u{4e2d}".repeat(400)).await;
    assert_eq!(
        read(&server, &person, "T-1").await["title"],
        "\u{4e2d}".repeat(400)
    );
    let problem = assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &tasks_path(),
            json!({"title":"\u{4e2d}".repeat(401)}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let detail = problem["errors"][0]["detail"].as_str().unwrap();
    assert!(
        detail.contains("401") && detail.contains("400"),
        "{problem}"
    );
    assert_eq!(
        read(&server, &person, task["key"].as_str().unwrap()).await["title"],
        task["title"]
    );
    server.stop().await;
}

#[tokio::test]
async fn lowering_note_keeps_checkpoint_readable_and_refuses_new_long_body() {
    let (server, person, agent) = setup().await;
    create(&server, &agent, SPACE, "Checkpoint").await;
    let path = format!("{}/T-1/checkpoints", tasks_path());
    let response = request(
        &server,
        &agent,
        Method::POST,
        &path,
        json!({"headline":"Progress", "body":"x".repeat(20_000)}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["texts"]["note"] = json!(1_000);
    })
    .await;
    let history = list_page(
        &server,
        &person,
        &format!("{}/T-1/history", tasks_path()),
        &[],
    )
    .await;
    assert_eq!(history["items"][0]["body"], "x".repeat(20_000));
    let problem = assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &path,
            json!({"headline":"More", "body":"x".repeat(1_001)}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let detail = problem["errors"][0]["detail"].as_str().unwrap();
    let detail = detail.replace(',', "");
    assert!(
        detail.contains("1001") && detail.contains("1000"),
        "{problem}"
    );
    server.stop().await;
}

#[tokio::test]
async fn failed_finish_accepts_eight_full_escaped_notes_and_refuses_oversized_body() {
    let server =
        Server::executable_configured(None, |config| config["texts"]["note"] = json!(100_000))
            .await;
    let (server, person, agent) = setup_on(server).await;
    create(&server, &agent, SPACE, "Record the partial result").await;
    let path = format!("{}/T-1/finish", tasks_path());
    let body = escaped_notes(&full_failed_finish());
    let post = |body| {
        server
            .client
            .post(format!("http://{}{path}", server.address))
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("content-type", "application/json")
            .body(body)
    };
    let response = post(body).send().await.unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    let stored = read(&server, &person, "T-1").await;
    assert_eq!(stored["failure"]["tried"], "😀".repeat(100_000));
    assert_eq!(
        stored["result"]["confidence"]["reason"],
        "😀".repeat(100_000)
    );
    let size = 12 * (8 * 100_000 + 200 + 2_000) + 64 * 1024;
    assert_problem(
        post(" ".repeat(size + 1)).send().await.unwrap(),
        StatusCode::PAYLOAD_TOO_LARGE,
        "validation.payload_too_large",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn list_filter_uses_configured_search_length() {
    let server = Server::executable_configured(None, |config| {
        config["texts"]["advanced"]["search"] = json!(400)
    })
    .await;
    let (server, person, _) = setup_on(server).await;
    let path = namespace_path("/spaces");
    let get = |query: String| {
        server
            .client
            .get(format!("http://{}{path}?q={query}", server.address))
            .bearer_auth(person["access_token"].as_str().unwrap())
    };
    assert_eq!(
        get("s".repeat(400)).send().await.unwrap().status(),
        StatusCode::OK
    );
    let refused = assert_problem(
        get("s".repeat(401)).send().await.unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let detail = refused["errors"][0]["detail"].as_str().unwrap();
    assert_eq!(refused["errors"][0]["field"], "q");
    assert!(
        detail.contains("401") && detail.contains("400"),
        "{refused}"
    );
    server.stop().await;
}
