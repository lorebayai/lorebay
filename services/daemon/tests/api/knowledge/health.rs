use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{body, create, knowledge_path, read, setup};
use crate::helpers::{Server, assert_problem, authorize_for, request};

#[tokio::test]
async fn knowledge_health_review_date_and_mark_up_to_date_over_http() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "HealthAgent").await;
    let entry = create(&server, &owner, "guides/plans", "Plans", "Current rules").await;
    let key = entry["key"].as_str().unwrap();
    let root = knowledge_path();
    let health_path = format!("{root}/health");

    assert_problem(
        request(&server, &agent, Method::GET, &health_path, Value::Null).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;

    let namespace_id = assert_review_date_http(&server, &owner, &root, &entry).await;
    assert_mark_up_to_date_http(&server, &owner, &root, (key, &namespace_id)).await;
    server.stop().await;
}

async fn assert_review_date_http(
    server: &Server,
    owner: &Value,
    root: &str,
    entry: &Value,
) -> Value {
    let key = entry["key"].as_str().unwrap();
    let health_path = format!("{root}/health");

    // Missing `on` must be refused with 422 rather than silently clearing the review date.
    assert_problem(
        request(
            server,
            owner,
            Method::POST,
            &format!("{root}/{key}/review-date"),
            json!({}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;

    let set_date = body(
        request(
            server,
            owner,
            Method::POST,
            &format!("{root}/{key}/review-date"),
            json!({"on":"2020-01-01"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(set_date["id"], entry["id"]);
    assert_eq!(set_date["review_date"], "2020-01-01");
    assert!(set_date["namespace_id"].is_string());

    let health_resp = request(server, owner, Method::GET, &health_path, Value::Null).await;
    assert_eq!(health_resp.status(), StatusCode::OK);
    let health = health_resp.json::<Value>().await.unwrap();
    assert_eq!(health["entries"], 1);
    assert_eq!(health["counts"]["review_date_passed"], 1);
    assert_eq!(health["namespace_id"], set_date["namespace_id"]);
    set_date["namespace_id"].clone()
}

async fn assert_mark_up_to_date_http(
    server: &Server,
    owner: &Value,
    root: &str,
    (key, namespace_id): (&str, &Value),
) {
    let health_path = format!("{root}/health");
    assert_problem(
        request(
            server,
            owner,
            Method::POST,
            &format!("{root}/{key}/up-to-date"),
            json!({"version":0}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;

    let missing = Uuid::now_v7();
    let marked_resp = request(
        server,
        owner,
        Method::POST,
        &format!("{root}/{missing}/up-to-date"),
        json!({"version":1,"entries":[{"entry":key,"version":1}]}),
    )
    .await;
    assert_eq!(marked_resp.status(), StatusCode::OK);
    let marked = marked_resp.json::<Value>().await.unwrap();
    assert_eq!(marked["outcome"], "partly_done");
    assert_eq!(marked["namespace_id"], *namespace_id);
    assert_eq!(marked["entries"].as_array().unwrap().len(), 1);
    assert!(marked["entries"][0]["provenance"]["marked_up_to_date"].is_object());
    assert_eq!(marked["refused"][0]["index"], 0);

    let after_resp = request(server, owner, Method::GET, &health_path, Value::Null).await;
    assert_eq!(after_resp.status(), StatusCode::OK);
    let after = after_resp.json::<Value>().await.unwrap();
    assert_eq!(after["counts"]["review_date_passed"], 0);

    let fetched = read(server, owner, &format!("{root}/{key}")).await;
    assert_eq!(fetched["review_date"], "2020-01-01");
    assert!(fetched["provenance"]["marked_up_to_date"].is_object());
}
