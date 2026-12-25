use std::time::Duration;

use axum::Router;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{ACCEPT_LANGUAGE, CONTENT_LANGUAGE, CONTENT_TYPE, RETRY_AFTER, VARY};
use http::{HeaderValue, StatusCode};
use lorebay_http::{
    AUTH_UNAUTHORIZED, CALLER_ACCOUNT_DELETED, CALLER_ACCOUNT_STOPPED, CALLER_BROWSER_ONLY,
    CLI_SIGN_IN_ENDED, IDEMPOTENCY_IN_PROGRESS, IDEMPOTENCY_KEY_EXPIRED, IDEMPOTENCY_KEY_REUSED,
    MESSAGES, NOT_FOUND_GENERIC, ProblemNotice, ProblemResponse, ProblemSettings, REQUEST_TIMEOUT,
    REQUEST_TOO_MANY_UPLOADS, SERVER_FEATURE_UNSUPPORTED, SERVER_INTERNAL, SERVER_TIMEOUT,
    SESSION_ENDED, SESSION_FRESH_SIGN_IN_REQUIRED, VALIDATION_FAILED, VALIDATION_MALFORMED,
    VALIDATION_METHOD_NOT_ALLOWED, VALIDATION_PAYLOAD_TOO_LARGE, VALIDATION_UNSUPPORTED_MEDIA_TYPE,
    apply_problems, invalid_limit, malformed, payload_too_large, server_timeout, too_many_uploads,
};
use lorebay_messages::{Catalogs, Locale, Message};
use lorebay_problem::{ErrorCode, ExitCodes, Problem};
use serde_json::json;

use crate::helpers::{HOST, call, example_router, request};

#[tokio::test]
async fn problem_answers_contract_members_under_v1() {
    let router = example_router().merge(render(Router::new().route(
        "/v1/malformed",
        get(|| async { ProblemResponse::from(malformed()) }),
    )));
    let missing = json!({
        "type": "about:blank",
        "title": "Missing",
        "status": 404,
        "code": "example.missing",
        "detail": "Example E-1 doesn't exist or you don't have access.",
        "exit_code": 4
    });
    let unreadable = json!({
        "type": "about:blank",
        "title": "Malformed call",
        "status": 400,
        "code": "validation.malformed",
        "detail": "Lorebay couldn't read this call.",
        "exit_code": 2
    });
    for (path, status, expected) in [
        ("/v1/missing", StatusCode::NOT_FOUND, missing),
        ("/v1/malformed", StatusCode::BAD_REQUEST, unreadable),
    ] {
        let (actual_status, headers, body) = call(router.clone(), request(path)).await;

        assert_eq!(actual_status, status);
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert!(
            !headers.contains_key(RETRY_AFTER),
            "a refusal the caller must correct has no retry delay"
        );
        assert_eq!(body, expected);
    }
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
                        .detail(Message::verbatim("The handler's private detail"))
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
                get(|| async {
                    ProblemResponse::from(too_many_uploads(3, Duration::from_secs(1)))
                }),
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
        (0, "This is larger than 0 bytes, the most this call takes."),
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

#[tokio::test]
async fn refusal_follows_accept_language() {
    let router = render(Router::new().route("/limit", get(|| async { invalid_limit(100) })));
    let mut asked = request("/limit");
    asked
        .headers_mut()
        .insert(ACCEPT_LANGUAGE, HeaderValue::from_static("qaa"));

    let (_, headers, body) = call(router, asked).await;

    assert_eq!(headers[CONTENT_LANGUAGE], "qaa");
    assert_eq!(headers[VARY], "Accept-Language");
    assert_eq!(body["title"], "[qaa] Validation failed");
    assert_eq!(body["detail"], "[qaa] Send a limit from 1 to 100.");
    assert_eq!(
        body["errors"][0]["detail"],
        "[qaa] Send a limit from 1 to 100."
    );
}

#[tokio::test]
async fn refusal_without_header_is_english() {
    let router = render(Router::new().route("/limit", get(|| async { invalid_limit(100) })));

    let (_, headers, body) = call(router, request("/limit")).await;

    assert_eq!(headers[CONTENT_LANGUAGE], "en");
    assert_eq!(headers[VARY], "Accept-Language");
    assert_eq!(body["title"], "Validation failed");
    assert_eq!(body["detail"], "Send a limit from 1 to 100.");
}

#[tokio::test]
async fn notice_joins_refusal_once() {
    for detail in [
        "Sign in to continue.",
        "You left Team. Sign in to continue.",
    ] {
        let router = render(Router::new().route(
            "/noticed",
            get(move || async move { noticed("You left Team.", detail) }),
        ));

        let (_, _, body) = call(router, request("/noticed")).await;

        assert_eq!(body["detail"], "You left Team. Sign in to continue.");
    }
}

fn noticed(notice: &str, detail: &str) -> Response {
    let problem = Problem::builder()
        .code(AUTH_UNAUTHORIZED)
        .detail(Message::verbatim(detail))
        .build();
    let mut response = ProblemResponse::from(problem).into_response();
    let notice = ProblemNotice(Message::verbatim(notice));
    response.extensions_mut().insert(notice);
    response
}

#[test]
fn code_titles_match_catalog() {
    let catalogs = Catalogs::new(&[&lorebay_problem::MESSAGES, &MESSAGES]);
    for code in [
        AUTH_UNAUTHORIZED,
        CALLER_ACCOUNT_DELETED,
        CALLER_ACCOUNT_STOPPED,
        CALLER_BROWSER_ONLY,
        CLI_SIGN_IN_ENDED,
        IDEMPOTENCY_IN_PROGRESS,
        IDEMPOTENCY_KEY_EXPIRED,
        IDEMPOTENCY_KEY_REUSED,
        NOT_FOUND_GENERIC,
        REQUEST_TIMEOUT,
        REQUEST_TOO_MANY_UPLOADS,
        SERVER_FEATURE_UNSUPPORTED,
        SERVER_INTERNAL,
        SERVER_TIMEOUT,
        SESSION_ENDED,
        SESSION_FRESH_SIGN_IN_REQUIRED,
        VALIDATION_FAILED,
        VALIDATION_MALFORMED,
        VALIDATION_METHOD_NOT_ALLOWED,
        VALIDATION_PAYLOAD_TOO_LARGE,
        VALIDATION_UNSUPPORTED_MEDIA_TYPE,
    ] {
        let id = code.code.replace(['.', '_'], "-");
        let title = catalogs.title(&id, &Locale::ENGLISH);
        assert_eq!(title.as_deref(), Some(code.title), "{id}");
    }
}

fn render(router: Router) -> Router {
    let settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Include)
        .host(HOST)
        .build();
    apply_problems(router, settings)
}
