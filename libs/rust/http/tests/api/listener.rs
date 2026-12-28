use std::convert::Infallible;
use std::future::pending;
use std::net::SocketAddr;
use std::task::Poll;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{StreamExt, stream};
use http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use http::request::Builder as RequestBuilder;
use http::{HeaderMap, HeaderValue, Request as HttpRequest, StatusCode};
use ipnet::IpNet;
use lorebay_http::{
    BodyWhole, ClientIp, ListenerKind, ProblemSettings, RouteLimits, apply_limits, apply_listener,
    apply_problems,
};
use lorebay_problem::ExitCodes;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use crate::helpers::{HOST, call};

const ROUTE_BUDGET: Duration = Duration::from_millis(100);
const SLOW: Duration = Duration::from_millis(500);
const TEST_BUDGET: Duration = Duration::from_secs(3);
const HEADERS_PATH: &str = "/v1/headers";

#[tokio::test]
async fn forwarding_headers_never_reach_handler() {
    let router = listener_router(ListenerKind::Public);
    let request = HttpRequest::get(HEADERS_PATH)
        .header("cookie", "session=example")
        .header("forwarded", "for=203.0.113.9")
        .header("x-forwarded-for", "198.51.100.7")
        .header("x-forwarded-proto", "https")
        .header("x-forwarded-extra", "example")
        .header("x-real-ip", "203.0.113.9")
        .header("lorebay-client-address", "198.51.100.20")
        .header("connection", "x-hop")
        .header("connection", "invalid token, X-Other-Hop")
        .header("x-hop", "first")
        .header("x-other-hop", "second")
        .header("keep-alive", "timeout=5")
        .header("proxy-authorization", "Bearer proxy")
        .header("proxy-connection", "keep-alive")
        .header("te", "trailers")
        .header("trailer", "x-trailing")
        .header("transfer-encoding", "chunked")
        .header("upgrade", "websocket")
        .header("authorization", "Bearer caller");
    let (status, _, body) = call(router.clone(), from_peer(request, "10.0.0.2:40000")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"headers": ["authorization"], "client_ip": "198.51.100.7"})
    );

    let nominated = HttpRequest::get(HEADERS_PATH)
        .header("connection", "Authorization, X-Forwarded-For")
        .header("authorization", "Bearer caller")
        .header("x-forwarded-for", "198.51.100.7")
        .header("x-visible", "example");
    let (status, _, body) = call(router.clone(), from_peer(nominated, "10.0.0.2:40000")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"headers": ["x-visible"], "client_ip": "198.51.100.7"})
    );

    let preflight = HttpRequest::options(HEADERS_PATH)
        .header("origin", "https://lorebay.example.com")
        .header("access-control-request-method", "POST");
    let (status, headers, _) = call(router, from_peer(preflight, "10.0.0.2:40000")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!headers.contains_key("access-control-allow-origin"));
}

#[tokio::test]
async fn client_ip_comes_from_trusted_proxy_hops() {
    let router = listener_router(ListenerKind::Public);
    for (peer, fields, client) in [
        (
            "10.0.0.2:40000",
            &["203.0.113.9, 198.51.100.7, 10.0.0.5"][..],
            "198.51.100.7",
        ),
        (
            "10.0.0.2:40000",
            &["203.0.113.9, 198.51.100.7", "10.0.0.5"],
            "198.51.100.7",
        ),
        ("10.0.0.2:40000", &["garbage, 10.0.0.5"], "10.0.0.5"),
        (
            "10.0.0.2:40000",
            &["203.0.113.9", "garbage", "10.0.0.5"],
            "10.0.0.5",
        ),
        ("10.0.0.2:40000", &["10.0.0.4, 10.0.0.5"], "10.0.0.4"),
        ("192.0.2.1:40000", &["198.51.100.7, 10.0.0.5"], "192.0.2.1"),
    ] {
        let mut request = HttpRequest::get(HEADERS_PATH);
        for field in fields {
            request = request.header("x-forwarded-for", *field);
        }
        assert_client_ip(router.clone(), from_peer(request, peer), client).await;
    }

    let request =
        HttpRequest::get(HEADERS_PATH).header("x-forwarded-for", b"\xff, 10.0.0.5".as_slice());
    assert_client_ip(router, from_peer(request, "10.0.0.2:40000"), "10.0.0.5").await;
}

fn listener_router(kind: ListenerKind) -> Router {
    let routes = Router::new().route(HEADERS_PATH, get(seen_headers).options(seen_headers));
    let settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Omit)
        .host(HOST)
        .build();
    apply_problems(
        apply_listener(routes, kind, vec![proxy_network("10.0.0.0/8")]),
        settings,
    )
}

#[expect(clippy::expect_used, reason = "an invalid network fails the scenario")]
fn proxy_network(cidr: &str) -> IpNet {
    cidr.parse().expect("the fixture uses a valid CIDR")
}

#[expect(
    clippy::expect_used,
    reason = "an invalid fixture request fails the scenario"
)]
fn from_peer(builder: RequestBuilder, peer: &str) -> Request {
    let address: SocketAddr = peer.parse().expect("the fixture has a valid peer address");
    builder
        .extension(address)
        .body(Body::empty())
        .expect("the fixture has valid request headers")
}

async fn seen_headers(ClientIp(client): ClientIp, headers: HeaderMap) -> Json<Value> {
    let mut names: Vec<_> = headers.keys().map(|name| name.as_str()).collect();
    names.sort_unstable();
    Json(json!({"headers": names, "client_ip": client}))
}

async fn assert_client_ip(router: Router, request: Request, expected: &str) {
    let (status, _, body) = call(router, request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"headers": [], "client_ip": expected}));
}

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
async fn stalled_body_answers_request_timeout() {
    let stalled = stream::iter([chunk("{")]).chain(stream::pending());
    let empty_frames = stream::unfold((), |()| async {
        sleep(Duration::from_millis(30)).await;
        Some((chunk(Bytes::new()), ()))
    });
    for stream in [Body::from_stream(stalled), Body::from_stream(empty_frames)] {
        assert_body_timeout(limited_router(), post_body("/v1/stall", stream)).await;
    }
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
            .body_whole(BodyWhole::Unbounded)
            .build(),
    );
    let whole = render_limits(
        Router::new()
            .route("/v1/whole", post(echo))
            .route("/v1/unread", post(unread)),
        RouteLimits::builder()
            .body_idle(Duration::from_secs(2))
            .body_whole(Duration::from_millis(250))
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
