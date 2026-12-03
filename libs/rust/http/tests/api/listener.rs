use std::convert::Infallible;
use std::future::pending;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{StreamExt, stream};
use http::header::{CONTENT_LENGTH, CONTENT_TYPE, RETRY_AFTER, TRANSFER_ENCODING};
use http::{HeaderValue, StatusCode};
use lorebay_http::{ProblemSettings, RouteLimits, apply_limits, apply_problems};
use lorebay_problem::ExitCodes;
use serde_json::json;
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};

use crate::helpers::{HOST, call, request};

const ROUTE_BUDGET: Duration = Duration::from_millis(100);
const SLOW: Duration = Duration::from_millis(500);
const TEST_BUDGET: Duration = Duration::from_secs(3);

#[tokio::test]
async fn body_past_limit_answers_payload_too_large() {
    let bytes = Bytes::from(vec![b'x'; 1_048_577]);
    let mut declared = post_body("/v1/echo", Body::from(bytes.clone()));
    declared
        .headers_mut()
        .insert(CONTENT_LENGTH, HeaderValue::from_static("1048577"));
    let stream = stream::iter([
        chunk(bytes.slice(..1_048_576)),
        chunk(bytes.slice(1_048_576..)),
    ]);
    let streamed = post_body("/v1/echo", Body::from_stream(stream));
    let unreadable = stream::poll_fn(|_| -> Poll<Option<Result<Bytes, Infallible>>> {
        panic!("a declared oversize body can be refused before reading its first frame");
    });
    let mut declared_before_read = post_body("/v1/echo", Body::from_stream(unreadable));
    declared_before_read
        .headers_mut()
        .insert(CONTENT_LENGTH, HeaderValue::from_static("1048577"));

    for request in [declared, streamed, declared_before_read] {
        let (status, headers, body) = call(limited_router(), request).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Payload too large",
                "status": 413,
                "code": "validation.payload_too_large",
                "detail": "This is larger than 1 MiB, the most this call takes.",
                "exit_code": 2
            })
        );
    }
}

#[tokio::test]
async fn unsupported_content_type_answers_unsupported_media_type() {
    let mut request = post_body("/v1/echo", Body::from("text"));
    request.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("Text/Plain ; charset=utf-8"),
    );
    request
        .headers_mut()
        .insert(CONTENT_LENGTH, HeaderValue::from_static("1048577"));
    let (status, headers, body) = call(limited_router(), request).await;

    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Unsupported media type",
            "status": 415,
            "code": "validation.unsupported_media_type",
            "detail": "This call doesn't take text/plain.",
            "exit_code": 2
        })
    );
}

#[tokio::test]
async fn body_without_content_type_answers_unsupported_media_type() {
    let plain = post_body("/v1/echo", Body::from("{}"));
    let mut declared = post_body("/v1/echo", Body::empty());
    declared
        .headers_mut()
        .insert(CONTENT_LENGTH, HeaderValue::from_static("2"));
    let mut chunked = post_body("/v1/echo", Body::empty());
    chunked
        .headers_mut()
        .insert(TRANSFER_ENCODING, HeaderValue::from_static("chunked"));

    for mut request in [plain, declared, chunked] {
        request.headers_mut().remove(CONTENT_TYPE);
        let (status, headers, body) = call(limited_router(), request).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(body["code"], "validation.unsupported_media_type");
        assert_eq!(
            body["detail"],
            "This call doesn't take a body without a Content-Type."
        );
        assert_eq!(body["exit_code"], 2);
    }
}

#[tokio::test]
async fn stalled_body_answers_request_timeout() {
    let stream = stream::iter([chunk("{")]).chain(stream::pending());
    assert_body_timeout(
        limited_router(),
        post_body("/v1/stall", Body::from_stream(stream)),
    )
    .await;
}

#[tokio::test]
async fn continuously_arriving_body_answers_request_timeout_after_whole_deadline() {
    let stream = stream::unfold(0, |sent| async move {
        if sent == 20 {
            return None;
        }
        sleep(Duration::from_millis(30)).await;
        Some((chunk("a"), sent + 1))
    });
    assert_body_timeout(
        limited_router(),
        post_body("/v1/whole", Body::from_stream(stream)),
    )
    .await;
}

#[tokio::test]
async fn unread_body_answers_request_timeout_after_whole_deadline() {
    let stream = stream::pending::<Result<Bytes, Infallible>>();
    assert_body_timeout(
        limited_router(),
        post_body("/v1/unread", Body::from_stream(stream)),
    )
    .await;
}

#[tokio::test]
async fn slow_route_answers_server_timeout_with_retry_after() {
    for request in [request("/v1/slow"), post_body("/v1/slow", Body::from("{}"))] {
        let (status, headers, body) = call(limited_router(), request).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(headers[RETRY_AFTER], "1");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Server busy",
                "status": 503,
                "code": "server.timeout",
                "detail": "lorebay.example.com is busy. Try again in a moment.",
                "exit_code": 8
            })
        );
    }
}

#[tokio::test]
async fn slow_body_reaches_handler_before_route_timeout_starts() {
    let consumed = Arc::new(Notify::new());
    let router = upload_router(Arc::clone(&consumed));
    let later = stream::once(async move {
        consumed.notified().await;
        sleep(SLOW).await;
        chunk("}")
    });
    let stream = stream::iter([chunk("{")]).chain(later);
    let mut request = post_body("/v1/upload", Body::from_stream(stream));
    request.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("Application/Octet-Stream ; example=bytes"),
    );

    let (status, _, body) = timeout(TEST_BUDGET, call(router, request))
        .await
        .expect("the handler can read the first chunk before the body is complete");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, 2);
}

#[tokio::test]
async fn configured_body_limit_accepts_size_above_axum_default() {
    let router = render_limits(
        Router::new().route("/v1/echo", post(echo)),
        RouteLimits::builder().body_limit(3_000_000_usize).build(),
    );
    let request = post_body("/v1/echo", Body::from(vec![b'x'; 3_000_000]));
    let (status, _, body) = call(router, request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, 3_000_000);
}

#[expect(
    clippy::expect_used,
    reason = "an invalid fixture request fails the scenario"
)]
fn post_body(path: &str, body: Body) -> Request {
    Request::post(path)
        .header(CONTENT_TYPE, "application/json")
        .body(body)
        .expect("the fixture supplies a valid request path")
}

fn limited_router() -> Router {
    let echo_router = Router::new().route("/v1/echo", post(echo));
    let stalled = render_limits(
        Router::new().route("/v1/stall", post(echo)),
        RouteLimits::builder()
            .body_idle(Duration::from_millis(200))
            .build(),
    );
    let whole = render_limits(
        Router::new()
            .route("/v1/whole", post(echo))
            .route("/v1/unread", post(unread)),
        RouteLimits::builder()
            .body_idle(Duration::from_secs(2))
            .body_whole(Some(Duration::from_millis(250)))
            .build(),
    );
    let slow = render_limits(
        Router::new().route("/v1/slow", get(slow).post(slow_after_read)),
        RouteLimits::builder().timeout(ROUTE_BUDGET).build(),
    );
    render_limits(echo_router, RouteLimits::builder().build())
        .merge(stalled)
        .merge(whole)
        .merge(slow)
}

fn upload_router(consumed: Arc<Notify>) -> Router {
    render_limits(
        Router::new().route(
            "/v1/upload",
            post(move |request| read_chunks(request, consumed)),
        ),
        RouteLimits::builder()
            .body_whole(None)
            .timeout(ROUTE_BUDGET)
            .media_types(vec!["application/octet-stream"])
            .build(),
    )
}

fn render_limits(router: Router, limits: RouteLimits) -> Router {
    let settings = ProblemSettings::builder()
        .host(HOST)
        .exit_codes(ExitCodes::Include)
        .build();
    apply_problems(apply_limits(router, limits), settings)
}

fn chunk(bytes: impl Into<Bytes>) -> Result<Bytes, Infallible> {
    Ok(bytes.into())
}

#[expect(clippy::expect_used, reason = "a blocked fixture fails the scenario")]
async fn assert_body_timeout(router: Router, request: Request) {
    let (status, headers, body) = timeout(TEST_BUDGET, call(router, request))
        .await
        .expect("the request limit ends a call with an incomplete body");
    assert_eq!(status, StatusCode::REQUEST_TIMEOUT);
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Request timeout",
            "status": 408,
            "code": "request.timeout",
            "detail": "The call took too long to arrive. Try again.",
            "exit_code": 8
        })
    );
}

async fn echo(bytes: Bytes) -> Json<usize> {
    Json(bytes.len())
}

async fn slow() -> Json<()> {
    sleep(SLOW).await;
    Json(())
}

async fn slow_after_read(_bytes: Bytes) -> Json<()> {
    slow().await
}

async fn unread(request: Request) -> Json<()> {
    pending::<()>().await;
    drop(request);
    Json(())
}

#[expect(
    clippy::expect_used,
    reason = "a failed fixture stream fails the scenario"
)]
async fn read_chunks(request: Request, consumed: Arc<Notify>) -> Json<usize> {
    let mut stream = request.into_body().into_data_stream();
    let mut length = 0;
    while let Some(bytes) = stream.next().await {
        length += bytes.expect("the fixture stream yields bytes").len();
        consumed.notify_one();
    }
    Json(length)
}
