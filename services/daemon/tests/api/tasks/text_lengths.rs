use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::helpers::{SPACE, create, read, setup, setup_on, tasks_path};
use crate::helpers::{Server, assert_problem, done_result, list_page, request};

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
async fn finish_task_keeps_five_configured_full_sections() {
    let server = Server::executable_configured(None, |config| {
        config["texts"]["note"] = json!(100_000);
    })
    .await;
    let (server, person, agent) = setup_on(server).await;
    let task = create(&server, &agent, SPACE, "Large result").await;
    let text = "x".repeat(100_000);
    let result = json!({"headline":"Finished", "decisions":[{"choice":text}], "verified":[{"what":text,"outcome":"pass"}], "open":[{"text":text}], "next":text, "confidence":{"level":"high","reason":text}});
    let response = request(
        &server,
        &agent,
        Method::POST,
        &format!("{}/T-1/finish", tasks_path()),
        json!({"state":"done", "result":result}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let stored = read(&server, &person, task["key"].as_str().unwrap()).await;
    for value in [
        &stored["result"]["decisions"][0]["choice"],
        &stored["result"]["verified"][0]["what"],
        &stored["result"]["open"][0]["text"],
        &stored["result"]["next"],
        &stored["result"]["confidence"]["reason"],
    ] {
        assert_eq!(value, &json!(text));
    }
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
async fn lowering_note_allows_unchanged_draft_section_with_new_headline() {
    let (server, person, agent) = setup().await;
    create(&server, &agent, SPACE, "Draft").await;
    let path = format!("{}/T-1", tasks_path());
    let text = "x".repeat(20_000);
    let response = request(
        &server,
        &agent,
        Method::PATCH,
        &path,
        json!({"result":{"headline":"Before", "decisions":[{"choice":text}], "next":text}}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["texts"]["note"] = json!(1_000);
    })
    .await;
    let response = request(
        &server,
        &agent,
        Method::PATCH,
        &path,
        json!({"result":{"headline":"After", "decisions":[{"choice":text}], "next":text}}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let changed = done_result(response.json::<Value>().await.unwrap());
    assert_eq!(changed["result"]["headline"], "After");
    let stored = read(&server, &person, "T-1").await;
    assert_eq!(stored["result"]["next"], text);
    assert_eq!(stored["result"]["decisions"][0]["choice"], text);
    server.stop().await;
}
