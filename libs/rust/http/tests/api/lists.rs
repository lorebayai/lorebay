use axum::Router;
use http::StatusCode;
use http::header::CONTENT_TYPE;
use serde_json::{Value, json};

use crate::helpers::{call, example_router, list_request};

#[tokio::test]
async fn list_answers_items_and_next_cursor() {
    let router = example_router();
    let mut path = "/v1/items?limit=2&tag=first&tag=second".to_owned();
    let mut names = Vec::new();

    for (index, size) in [2, 2, 1].into_iter().enumerate() {
        let (status, headers, body) = call(router.clone(), list_request(&path, "a")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "application/json");
        let items = body["items"]
            .as_array()
            .expect("a page carries its items in an array");
        assert_eq!(items.len(), size);
        if index == 0 {
            assert_eq!(items[0]["id"], "019afab0-c42b-7000-8000-000000000000");
            assert_eq!(items[0]["updated_at"], "2026-11-26T02:42:13.123Z");
        }
        names.extend(items.iter().map(|item| item["name"].clone()));

        if index < 2 {
            let cursor = body["next_cursor"]
                .as_str()
                .expect("a page with more items carries a cursor");
            assert!(
                !cursor.is_empty(),
                "a client needs a cursor it can send back"
            );
            path = format!("/v1/items?limit=2&cursor={cursor}");
        } else {
            assert_eq!(body.get("next_cursor"), Some(&Value::Null));
        }
    }

    assert_eq!(names, ["Acorn", "Birch", "Cedar", "Dogwood", "Elm"]);
}

#[tokio::test]
async fn list_refuses_limit_outside_range() {
    let router = example_router();
    for limit in [
        "0",
        "101",
        "256",
        "many",
        "",
        "0&limit=2",
        "2&limit=0",
        "2&limit=3",
        "2&limit=2",
    ] {
        let path = format!("/v1/items?limit={limit}");
        assert_invalid(
            router.clone(),
            &path,
            "a",
            json!({"field": "limit", "code": "out_of_range", "detail": "Send a limit from 1 to 100."}),
        )
        .await;
    }
}

#[tokio::test]
async fn list_refuses_cursor_from_another_caller() {
    let router = example_router();
    let (status, _, page) = call(router.clone(), list_request("/v1/items?limit=2", "a")).await;
    assert_eq!(status, StatusCode::OK);
    let cursor = page["next_cursor"]
        .as_str()
        .expect("a caller needs a cursor to read the next page");
    let error = json!({
        "field": "cursor",
        "code": "invalid",
        "detail": "Send a cursor this list returned."
    });
    assert_invalid(
        router.clone(),
        &format!("/v1/items?cursor={cursor}"),
        "b",
        error.clone(),
    )
    .await;
    for query in [
        "cursor=!".to_owned(),
        format!("cursor=!&cursor={cursor}"),
        format!("cursor={cursor}&cursor=!"),
        format!("cursor={cursor}&cursor={cursor}"),
    ] {
        assert_invalid(
            router.clone(),
            &format!("/v1/items?{query}"),
            "a",
            error.clone(),
        )
        .await;
    }
}

async fn assert_invalid(router: Router, path: &str, caller: &'static str, error: Value) {
    let (status, headers, body) = call(router, list_request(path, caller)).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Validation failed",
            "status": 422,
            "code": "validation.failed",
            "detail": error["detail"],
            "exit_code": 2,
            "errors": [error],
        })
    );
}
