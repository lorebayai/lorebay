use axum::body::Body;
use axum::routing::any;
use axum::{Json, Router};
use http::header::CONTENT_TYPE;
use http::{Method, Request, StatusCode};
use lorebay_http::{IdempotencyItem, IdempotencyKey, idempotency_layer};
use serde_json::{Value, json};

use crate::helpers::{call, notes_router};

#[tokio::test]
async fn key_not_uuid_v7_answers_validation_failed() {
    let router = notes_router(());
    for keys in [
        &["169c717c-afcc-43d9-ba29-6231e12bc7ff"][..],
        &["019afab0-c42b-7000-0000-000000000000"],
        &["not-a-uuid"],
        &[KEY, "not-a-uuid"],
        &[KEY, "019afab0-c42b-7000-8000-000000000001"],
        &[KEY, KEY],
    ] {
        let mut request = Request::post("/v1/notes");
        for &key in keys {
            request = request.header("Idempotency-Key", key);
        }
        let request = request
            .body(Body::empty())
            .expect("a request can carry an invalid idempotency key");
        let (status, headers, body) = call(router.clone(), request).await;

        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "a write needs a single UUIDv7 when it sends a key"
        );
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Validation failed",
                "status": 422,
                "code": "validation.failed",
                "detail": "Some values in this call aren't valid.",
                "errors": [{
                    "field": "Idempotency-Key",
                    "code": "invalid_format",
                    "detail": "Send a UUIDv7 as the Idempotency-Key."
                }],
                "exit_code": 2
            })
        );
    }
}

#[tokio::test]
async fn item_outside_index_format_answers_validation_failed() {
    let router = notes_router(());
    for items in [
        &["-1"][..],
        &["2147483648"],
        &["2.5"],
        &[""],
        &["0", "-1"],
        &["0", "1"],
        &["0", "0"],
    ] {
        let mut request = Request::post("/v1/notes");
        for &item in items {
            request = request.header("Idempotency-Item", item);
        }
        let request = request
            .body(Body::empty())
            .expect("a request can carry an invalid idempotency item");
        let (status, headers, body) = call(router.clone(), request).await;

        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "a bulk item needs a single non-negative index below 2³¹"
        );
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Validation failed",
                "status": 422,
                "code": "validation.failed",
                "detail": "Some values in this call aren't valid.",
                "errors": [{
                    "field": "Idempotency-Item",
                    "code": "invalid_format",
                    "detail": "Send the item's index as the Idempotency-Item."
                }],
                "exit_code": 2
            })
        );
    }
}

#[tokio::test]
async fn write_passes_valid_headers_to_optional_extractors() {
    let router = inspection_router();
    for (method, item) in [
        (Method::POST, 0),
        (Method::PUT, 2_147_483_647_u32),
        (Method::PATCH, 3),
        (Method::DELETE, 1),
    ] {
        let request = Request::builder()
            .method(method)
            .uri("/inspection")
            .header("Idempotency-Key", KEY)
            .header("Idempotency-Item", item)
            .body(Body::empty())
            .expect("a write can carry a key and item index");
        let (status, _, body) = call(router.clone(), request).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"key": KEY, "item": item}));
    }

    let request = Request::post("/inspection")
        .body(Body::empty())
        .expect("a write can omit the optional headers");
    let (status, _, body) = call(router, request).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"key": null, "item": null}));
}

#[tokio::test]
async fn read_passes_without_extracting_write_headers() {
    let router = inspection_router();
    for (keys, items) in [
        (&[KEY][..], &["0"][..]),
        (&["not-a-uuid"], &["-1"]),
        (&[KEY, "not-a-uuid"], &["0", "-1"]),
    ] {
        let mut request = Request::get("/inspection");
        for &key in keys {
            request = request.header("Idempotency-Key", key);
        }
        for &item in items {
            request = request.header("Idempotency-Item", item);
        }
        let request = request
            .body(Body::empty())
            .expect("a read can carry write headers");
        let (status, _, body) = call(router.clone(), request).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"key": null, "item": null}));
    }
}

const KEY: &str = "019afab0-c42b-7000-8000-000000000000";

fn inspection_router() -> Router {
    Router::new()
        .route("/inspection", any(inspect_headers))
        .layer(idempotency_layer())
}

async fn inspect_headers(
    key: Option<IdempotencyKey>,
    item: Option<IdempotencyItem>,
) -> Json<Value> {
    Json(json!({
        "key": key.map(|value| value.get().to_string()),
        "item": item.map(IdempotencyItem::get)
    }))
}
