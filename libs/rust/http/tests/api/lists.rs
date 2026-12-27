use axum::extract::FromRequestParts;
use axum::{Extension, Router};
use chrono::{DateTime, Utc};
use http::StatusCode;
use http::header::CONTENT_TYPE;
use lorebay_http::{ApiTime, HttpLimits, PageQuery, PageSizes};
use serde_json::{Value, json};

use crate::helpers::{call, example_router, list_request, request};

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
async fn list_defaults_to_twenty_five_items() {
    let (mut parts, _) = request("/v1/items").into_parts();
    let query = PageQuery::from_request_parts(&mut parts, &())
        .await
        .expect("a caller may omit the page limit");

    assert_eq!(query.limit(), 25);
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

#[test]
fn list_time_arguments_require_utc_with_milliseconds() {
    for canonical in [
        "2026-11-26T02:42:13.123Z",
        "2026-11-26T02:42:13.000Z",
        "1990-12-31T23:59:60.123Z",
    ] {
        let time: ApiTime =
            serde_json::from_value(json!(canonical)).expect("callers may send an API timestamp");
        assert_eq!(
            serde_json::to_value(time).expect("an API timestamp is a JSON value"),
            canonical
        );
    }
    for time in [
        "2026-11-26T03:42:13.123+01:00",
        "2026-11-26T02:42:13.123+00:00",
        "2026-11-26T02:42:13Z",
        "2026-11-26T02:42:13.123000Z",
    ] {
        assert!(
            serde_json::from_value::<ApiTime>(json!(time)).is_err(),
            "the wire format gives callers one representation for a timestamp"
        );
    }
}

const MISPLACED_LEAP_SECONDS: [&str; 4] = [
    "2026-11-26T02:42:60.123Z",
    "2026-11-30T02:59:60.123Z",
    "2026-11-30T23:58:60.123Z",
    "2026-11-26T23:59:60.123Z",
];

#[test]
fn list_time_refuses_misplaced_leap_seconds_on_input() {
    for value in MISPLACED_LEAP_SECONDS {
        assert!(
            serde_json::from_value::<ApiTime>(json!(value)).is_err(),
            "a UTC leap second belongs in the last minute of a month"
        );
    }
}

#[test]
fn list_time_refuses_misplaced_leap_seconds_on_output() {
    for value in MISPLACED_LEAP_SECONDS {
        let time = DateTime::parse_from_rfc3339(value)
            .expect("the fixture must reach the API wrapper")
            .to_utc();
        assert!(
            serde_json::to_value(ApiTime(time)).is_err(),
            "an API timestamp cannot emit a leap second outside the last minute of a UTC month"
        );
    }
}

#[test]
fn list_time_refuses_unrepresentable_years() {
    let time = ApiTime(DateTime::<Utc>::MAX_UTC);
    assert!(
        serde_json::to_value(time).is_err(),
        "RFC 3339 timestamps have four-digit years"
    );
}

#[tokio::test]
async fn list_takes_limit_up_to_largest_page_server_sets() {
    let pages = PageSizes::builder().largest(300_u16).build();
    let limits = HttpLimits::builder().pages(pages).build();
    let router = example_router().layer(Extension(limits));

    let (status, ..) = call(router.clone(), list_request("/v1/items?limit=300", "a")).await;

    assert_eq!(status, StatusCode::OK);
    let error = json!({
        "field": "limit",
        "code": "out_of_range",
        "detail": "Send a limit from 1 to 300."
    });
    assert_invalid(router, "/v1/items?limit=301", "a", error).await;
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
