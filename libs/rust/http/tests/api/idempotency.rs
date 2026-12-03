use std::time::Duration;

use axum::body::Body;
use axum::routing::any;
use axum::{Json, Router};
use http::header::{CONTENT_TYPE, RETRY_AFTER};
use http::{HeaderMap, HeaderValue, Method, Request, StatusCode};
use lorebay_database::Backend;
use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyItem, IdempotencyKey, KeyedWrite, RequestDigest,
    RouteCall, claim_write, idempotency_layer,
};
use lorebay_types::Clock;
use sea_orm::TransactionTrait;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{
    EXAMPLE_ACCOUNT, FAIL_NOTE, HOLD_NOTE, PASSWORDS, backend, call, notes_database, notes_router,
    request,
};

#[tokio::test]
async fn key_not_uuid_v7_answers_validation_failed() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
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
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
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

#[tokio::test]
async fn replayed_write_returns_first_answer() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let first = created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);
    let repeat = created(
        call(
            router.clone(),
            note_request(NOTES, ACCOUNT, r#"{ "ignored": true, "text": "one" }"#),
        )
        .await,
    );
    assert_eq!(
        repeat, first,
        "the typed request identifies the first outcome"
    );
    assert_count(&router, 1).await;

    let other = created(call(router.clone(), note_request(NOTES, OTHER_ACCOUNT, ONE)).await);
    assert_ne!(other, first, "each caller owns their own write");
    assert_count(&router, 2).await;
}

#[tokio::test]
async fn key_past_lifetime_answers_key_expired() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let first = created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);

    fixture
        .state
        .clock
        .advance(KEY_AGE - Duration::from_secs(1));
    let repeat = call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await;
    assert_eq!(
        repeat.0,
        StatusCode::CREATED,
        "the first receipt starts the lifetime"
    );

    fixture.state.clock.advance(Duration::from_secs(1));
    let (status, headers, body) = call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Idempotency key expired",
            "status": 422,
            "code": "idempotency.key_expired",
            "detail": "This Idempotency-Key is more than 30 days old. Send the request with a new key.",
            "exit_code": 2
        }),
        "the boundary is measured from the first receipt"
    );
    assert_eq!(
        created(repeat),
        first,
        "the key stays valid until the boundary"
    );
    assert_count(&router, 1).await;
}

#[tokio::test]
async fn key_reused_with_other_request_answers_key_reused() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let first_path = format!("{NOTES}/{ACCOUNT}");
    let other_path = format!("{NOTES}/{OTHER_ACCOUNT}");
    created(call(router.clone(), note_request(&first_path, ACCOUNT, ONE)).await);
    created(call(router.clone(), note_request(NOTES, OTHER_ACCOUNT, ONE)).await);
    for (path, account, body) in [
        (first_path.as_str(), ACCOUNT, TWO),
        ("/v1/notes/pinned", OTHER_ACCOUNT, ONE),
        (other_path.as_str(), ACCOUNT, ONE),
    ] {
        let (status, headers, body) = call(router.clone(), note_request(path, account, body)).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "a key binds the original body, route, and resolved objects"
        );
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Idempotency key reused",
                "status": 422,
                "code": "idempotency.key_reused",
                "detail": "This Idempotency-Key was used for a different request. Send the new request with a new key.",
                "exit_code": 2
            })
        );
    }
    assert_count(&router, 2).await;
}

#[tokio::test]
async fn secret_body_keeps_no_digest_of_it() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let first = created(call(router.clone(), note_request(PASSWORDS, ACCOUNT, ONE)).await);
    let repeat = created(call(router.clone(), note_request(PASSWORDS, ACCOUNT, TWO)).await);
    assert_eq!(
        repeat, first,
        "only the route identifies a write with a secret body"
    );
    assert_count(&router, 1).await;
}

#[tokio::test]
async fn crash_before_commit_leaves_no_record() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let mut fail = note_request(NOTES, ACCOUNT, ONE);
    fail.headers_mut()
        .insert(FAIL_NOTE, HeaderValue::from_static("1"));
    let (status, _, body) = call(router.clone(), fail).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["code"], "server.internal");
    assert_count(&router, 0).await;

    let recovered = created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);
    let repeat = created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);
    assert_eq!(
        repeat, recovered,
        "only the committed retry owns the recorded outcome"
    );
    assert_count(&router, 1).await;
}

#[tokio::test]
async fn concurrent_call_waits_for_first_outcome() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let mut first = note_request(NOTES, ACCOUNT, ONE);
    first
        .headers_mut()
        .insert(HOLD_NOTE, HeaderValue::from_static("1"));
    let repeat = async {
        timeout(FIXTURE_DEADLINE, fixture.state.claimed.notified())
            .await
            .expect("the repeat must start after the first claim");
        call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await
    };
    let (first, repeat) = tokio::join!(call(router.clone(), first), repeat);
    assert_eq!(
        created(repeat),
        created(first),
        "only the first concurrent write runs"
    );
    assert_count(&router, 1).await;
}

#[tokio::test]
async fn concurrent_call_answers_in_progress_past_wait() {
    if backend() == Backend::Sqlite {
        return;
    }
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let holding = fixture
        .admin
        .begin()
        .await
        .expect("the first writer needs an unbounded transaction");
    let route = RouteCall::builder().method("POST").route(NOTES).build();
    let digest = RequestDigest::of(&route, &json!({"text": "one"}))
        .expect("the typed note can be serialized");
    let write = KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(
            ACCOUNT.parse().expect("the account has a UUID"),
        ))
        .key(IdempotencyKey::parse(KEY).expect("the scenario uses a valid key"))
        .call(route)
        .digest(digest)
        .received_at(fixture.state.clock.now())
        .build();
    let claim = claim_write(&holding, &write)
        .await
        .expect("the first writer holds the key");
    assert!(
        matches!(claim, Claim::Fresh(_)),
        "no earlier writer owns the key"
    );
    let (repeat, ()) = tokio::join!(
        call(router.clone(), note_request(NOTES, ACCOUNT, ONE)),
        async {
            sleep(Duration::from_millis(1_200)).await;
            holding
                .rollback()
                .await
                .expect("the first writer releases the lock");
        },
    );
    let (status, headers, body) = repeat;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "the lock deadline expires before the first transaction finishes"
    );
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(headers[RETRY_AFTER], "1");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Idempotency request in progress",
            "status": 503,
            "code": "idempotency.in_progress",
            "detail": "A request with this Idempotency-Key is still running. Try again in a moment.",
            "exit_code": 8
        })
    );
    assert_count(&router, 0).await;
}

const KEY: &str = "019afab0-c42b-7000-8000-000000000000";
const ACCOUNT: &str = "019afab0-c42b-7000-8000-00000000001a";
const OTHER_ACCOUNT: &str = "019afab0-c42b-7000-8000-00000000001b";
const NOTES: &str = "/v1/notes";
const ONE: &str = r#"{"text":"one"}"#;
const TWO: &str = r#"{"text":"two"}"#;
const KEY_AGE: Duration = Duration::from_secs(30 * 86_400);
const FIXTURE_DEADLINE: Duration = Duration::from_secs(3);

#[expect(
    clippy::expect_used,
    reason = "an invalid fixture request fails the scenario"
)]
fn note_request(path: &str, account: &str, body: &'static str) -> Request<Body> {
    Request::post(path)
        .header(EXAMPLE_ACCOUNT, account)
        .header("Idempotency-Key", KEY)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .expect("the fixture supplies a valid request")
}

#[expect(
    clippy::expect_used,
    reason = "the response needs a valid note ID to compare"
)]
fn created((status, _, body): (StatusCode, HeaderMap, Value)) -> Uuid {
    assert_eq!(
        status,
        StatusCode::CREATED,
        "the response identifies a created note"
    );
    let id = serde_json::from_value(body["id"].clone()).expect("the note has a UUID");
    assert_eq!(body, json!({"id": id}));
    id
}

async fn assert_count(router: &Router, count: u64) {
    let (status, _, body) = call(router.clone(), request("/v1/notes/count")).await;
    assert_eq!(status, StatusCode::OK, "the saved notes are readable");
    assert_eq!(
        body,
        json!({"count": count}),
        "only committed new writes add notes"
    );
}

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
