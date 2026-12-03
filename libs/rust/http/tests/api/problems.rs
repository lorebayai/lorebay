use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::response::IntoResponse;
use axum::routing::get;
use http::header::{CONTENT_TYPE, RETRY_AFTER};
use http::{Request, StatusCode};
use lorebay_http::{
    ProblemResponse, ProblemSettings, VALIDATION_MALFORMED, apply_problems, malformed,
    payload_too_large, server_timeout, too_many_uploads,
};
use lorebay_problem::{ErrorCode, ExitCodes, Problem};
use serde_json::json;

use crate::helpers::{HOST, call, example_router};

#[tokio::test]
async fn problem_answers_contract_members_under_v1() {
    let (status, headers, body) = call(example_router(), request("/v1/missing")).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert!(
        !headers.contains_key(RETRY_AFTER),
        "missing items have no retry delay"
    );
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Missing",
            "status": 404,
            "code": "example.missing",
            "detail": "Example E-1 doesn't exist or you don't have access.",
            "exit_code": 4
        })
    );
}

#[tokio::test]
async fn problem_omits_exit_code_on_web_only_route() {
    let (status, headers, body) = call(example_router(), request("/v1/session/missing")).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Missing",
            "status": 404,
            "code": "example.missing",
            "detail": "Example E-1 doesn't exist or you don't have access."
        })
    );
}

#[tokio::test]
async fn problem_with_status_outside_range_answers_server_internal() {
    let (status, headers, body) = call(example_router(), request("/v1/broken")).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Internal error",
            "status": 500,
            "code": "server.internal",
            "detail": "Something went wrong on lorebay.example.com. Try again.",
            "exit_code": 8
        })
    );
}

#[tokio::test]
async fn problem_rewrites_server_detail_when_code_metadata_differs() {
    for (code, status, detail) in [
        (
            "server.internal",
            StatusCode::INTERNAL_SERVER_ERROR,
            "Something went wrong on lorebay.example.com. Try again.",
        ),
        (
            "server.timeout",
            StatusCode::SERVICE_UNAVAILABLE,
            "lorebay.example.com is busy. Try again in a moment.",
        ),
    ] {
        let router = render(Router::new().route(
            "/failure",
            get(move || async move {
                let code = ErrorCode {
                    code,
                    status: status.as_u16(),
                    title: "Handler failure",
                    exit_code: 8,
                };
                ProblemResponse::from(
                    Problem::builder()
                        .code(code)
                        .detail("The handler's private detail")
                        .build(),
                )
            }),
        ));
        let (actual_status, headers, body) = call(router, request("/failure")).await;

        assert_eq!(actual_status, status);
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Handler failure",
                "status": status.as_u16(),
                "code": code,
                "detail": detail,
                "exit_code": 8
            })
        );
    }
}

#[tokio::test]
async fn problem_defers_body_to_router_layer() {
    let response = ProblemResponse::from(malformed()).into_response();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(
        !response.headers().contains_key(CONTENT_TYPE),
        "the problem layer owns the media type"
    );
    let problem = response
        .extensions()
        .get::<Box<Problem>>()
        .expect("the problem layer needs the handler's refusal");
    assert_eq!(problem.code, VALIDATION_MALFORMED);
    assert_eq!(problem.detail, "Lorebay couldn't read this call.");
    assert!(
        to_bytes(response.into_body(), 0).await.is_ok(),
        "the handler's refusal leaves rendering to the router"
    );
}

#[tokio::test]
async fn problem_sets_retry_after_when_requested_or_unavailable() {
    let router = render(
        Router::new()
            .route(
                "/busy",
                get(|| async { ProblemResponse::from(server_timeout()) }),
            )
            .route(
                "/delayed",
                get(|| async {
                    let mut problem = server_timeout();
                    problem.retry_after = Some(Duration::from_millis(1_250));
                    ProblemResponse::from(problem)
                }),
            )
            .route(
                "/uploads",
                get(|| async { ProblemResponse::from(too_many_uploads(3)) }),
            ),
    );

    let busy = json!({
        "type": "about:blank",
        "title": "Server busy",
        "status": 503,
        "code": "server.timeout",
        "detail": "lorebay.example.com is busy. Try again in a moment.",
        "exit_code": 8
    });
    let uploads = json!({
        "type": "about:blank",
        "title": "Too many uploads",
        "status": 429,
        "code": "request.too_many_uploads",
        "detail": "You have 3 uploads open. Try again once one ends.",
        "exit_code": 8
    });
    for (path, status, seconds, expected) in [
        ("/busy", StatusCode::SERVICE_UNAVAILABLE, "1", busy.clone()),
        ("/delayed", StatusCode::SERVICE_UNAVAILABLE, "2", busy),
        ("/uploads", StatusCode::TOO_MANY_REQUESTS, "1", uploads),
    ] {
        let (actual_status, headers, body) = call(router.clone(), request(path)).await;

        assert_eq!(actual_status, status);
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(headers[RETRY_AFTER], seconds);
        assert_eq!(body, expected);
    }
}

#[tokio::test]
async fn problem_displays_upload_limit_in_readable_units() {
    for (limit, detail) in [
        (
            1_048_576,
            "This is larger than 1 MiB, the most this call takes.",
        ),
        (
            64_000,
            "This is larger than 64 KB, the most this call takes.",
        ),
        (
            5_000_000,
            "This is larger than 5,000,000 bytes, the most this call takes.",
        ),
    ] {
        let router = render(Router::new().route(
            "/upload",
            get(move || async move { ProblemResponse::from(payload_too_large(limit)) }),
        ));
        let (status, headers, body) = call(router, request("/upload")).await;

        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Payload too large",
                "status": 413,
                "code": "validation.payload_too_large",
                "detail": detail,
                "exit_code": 2
            })
        );
    }
}

#[expect(
    clippy::expect_used,
    reason = "an invalid fixture request fails the scenario"
)]
fn request(path: &str) -> Request<Body> {
    Request::get(path)
        .body(Body::empty())
        .expect("the fixture supplies a valid request path")
}

fn render(router: Router) -> Router {
    let settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Include)
        .host(HOST)
        .build();
    apply_problems(router, settings)
}
