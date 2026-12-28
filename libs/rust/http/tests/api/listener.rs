use std::collections::BTreeMap;
use std::convert::Infallible;
use std::future::pending;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use futures_util::{StreamExt, stream};
use http::header::{CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, RETRY_AFTER, TRANSFER_ENCODING};
use http::request::Builder as RequestBuilder;
use http::{HeaderMap, HeaderValue, Request as HttpRequest, StatusCode};
use ipnet::IpNet;
use lorebay_config::{SectionSources, load_sections};
use lorebay_http::{
    BodyWhole, ClientIp, Config, ListenerKind, ProblemSettings, ResponseDeadline, RouteLimits,
    apply_limits, apply_listener, apply_problems, serve,
};
use lorebay_problem::ExitCodes;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, watch};
use tokio::time::{sleep, timeout};

use crate::helpers::{HOST, call, request};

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

#[tokio::test]
async fn client_ip_uses_internal_address_or_peer_on_internal_listener() {
    let router = listener_router(ListenerKind::Internal);
    for (address, client) in [
        ("198.51.100.20", "198.51.100.20"),
        ("203.0.113.9:40000", "10.0.0.2"),
    ] {
        let request = HttpRequest::get(HEADERS_PATH)
            .header("lorebay-client-address", address)
            .header("x-forwarded-for", "198.51.100.7");
        assert_client_ip(router.clone(), from_peer(request, "10.0.0.2:40000"), client).await;
    }
}

#[tokio::test]
async fn client_ip_matches_peer_when_served() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the scenario binds a loopback listener");
    let port = listener.local_addr().expect("the listener is bound").port();
    let (stop, stopped) = watch::channel(false);
    let router = listener_router(ListenerKind::Public);
    let server = tokio::spawn(serve(
        listener,
        router,
        stopped,
        lorebay_http::HttpLimits::default().accept_retry,
        lorebay_http::ConnectionLimits::default(),
    ));

    let response = Client::builder()
        .no_proxy()
        .build()
        .expect("the scenario creates a direct HTTP client")
        .get(format!("http://127.0.0.1:{port}{HEADERS_PATH}"))
        .send()
        .await
        .expect("the server answers the loopback request");
    let status = response.status();
    let body: Value = response.json().await.expect("the route returns JSON");

    stop.send_replace(true);
    server
        .await
        .expect("the server task completes")
        .expect("the listener shuts down cleanly");

    assert_eq!(
        status,
        StatusCode::OK,
        "the listener supplies the client IP needed by the handler"
    );
    assert_eq!(body["client_ip"], "127.0.0.1");
}

#[tokio::test]
async fn open_connections_cost_little_memory() {
    let clones = Arc::new(AtomicUsize::new(0));
    let router = listener_router(ListenerKind::Public).route(
        "/v1/idle",
        get(|| async {}).layer(Extension(CountClones(Arc::clone(&clones)))),
    );
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the scenario binds a loopback listener");
    let address = listener.local_addr().expect("the listener is bound");
    let (stop, stopped) = watch::channel(false);
    let server = tokio::spawn(serve(
        listener,
        router,
        stopped,
        lorebay_http::HttpLimits::default().accept_retry,
        lorebay_http::ConnectionLimits::default(),
    ));
    let before = clones.load(Ordering::SeqCst);

    let mut idle = Vec::new();
    for _ in 0..3 {
        let stream = TcpStream::connect(address).await;
        idle.push(stream.expect("the listener takes a connection"));
    }
    // Connections are accepted in order, so this answer means the idle ones are being served.
    Client::builder()
        .no_proxy()
        .build()
        .expect("the scenario creates a direct HTTP client")
        .get(format!("http://{address}{HEADERS_PATH}"))
        .send()
        .await
        .expect("the server answers the loopback request");
    let after = clones.load(Ordering::SeqCst);

    drop(idle);
    stop.send_replace(true);
    server
        .await
        .expect("the server task completes")
        .expect("the listener shuts down cleanly");
    assert_eq!(after, before);
}

#[tokio::test]
async fn client_ip_reports_server_problem_without_peer() {
    let (status, headers, body) =
        call(listener_router(ListenerKind::Public), request(HEADERS_PATH)).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Internal error",
            "status": 500,
            "code": "server.internal",
            "detail": "Something went wrong on lorebay.example.com. Try again."
        })
    );
}

#[test]
fn client_ip_trusted_proxies_load_networks_and_bare_addresses() {
    #[derive(Deserialize)]
    struct Settings {
        http: Config,
    }

    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .environment(BTreeMap::from([(
            "LOREBAY__HTTP__TRUSTED_PROXIES".to_owned(),
            "10.0.0.0/8, 192.0.2.7".to_owned(),
        )]))
        .build();
    let settings: Settings = load_sections(&sources)
        .expect("the proxy networks are valid")
        .settings;
    assert_eq!(
        settings.http.trusted_proxies,
        [proxy_network("10.0.0.0/8"), proxy_network("192.0.2.7/32")]
    );
    let json: Config = serde_json::from_value(json!({"trusted_proxies": ["2001:db8::7"]}))
        .expect("a bare IPv6 address is a valid proxy network");
    assert_eq!(json.trusted_proxies, [proxy_network("2001:db8::7/128")]);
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

struct CountClones(Arc<AtomicUsize>);

impl Clone for CountClones {
    fn clone(&self) -> Self {
        self.0.fetch_add(1, Ordering::SeqCst);
        Self(Arc::clone(&self.0))
    }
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
    let stalled = stream::iter([chunk("{")]).chain(stream::pending());
    let empty_frames = stream::unfold((), |()| async {
        sleep(Duration::from_millis(30)).await;
        Some((chunk(Bytes::new()), ()))
    });
    for stream in [Body::from_stream(stalled), Body::from_stream(empty_frames)] {
        assert_body_timeout(limited_router(), post_body("/v1/stall", stream)).await;
    }
}

#[tokio::test]
async fn ready_body_reaches_handler_when_consumption_starts_after_idle_limit() {
    let router = render_limits(
        Router::new().route(
            "/v1/upload",
            post(|request: Request| async move {
                sleep(ROUTE_BUDGET).await;
                let mut stream = request.into_body().into_data_stream();
                let mut length = 0;
                while let Some(bytes) = stream.next().await {
                    length += bytes.map_err(|_| StatusCode::BAD_REQUEST)?.len();
                    sleep(ROUTE_BUDGET).await;
                }
                Ok::<_, StatusCode>(Json(length))
            }),
        ),
        RouteLimits::builder()
            .body_idle(Duration::from_millis(25))
            .body_whole(BodyWhole::Unbounded)
            .build(),
    );
    let stream = stream::iter([chunk("{"), chunk("}")]);
    let request = post_body("/v1/upload", Body::from_stream(stream));
    let (status, headers, body) = call(router, request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "application/json");
    assert_eq!(body, 2);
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

#[tokio::test]
async fn early_body_refusal_closes_http1_connection_for_next_request() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the scenario binds a loopback listener");
    let address = listener.local_addr().expect("the listener is bound");
    let (stop, stopped) = watch::channel(false);
    let server = tokio::spawn(serve(
        listener,
        limited_router(),
        stopped,
        lorebay_http::HttpLimits::default().accept_retry,
        lorebay_http::ConnectionLimits::default(),
    ));
    let client = Client::builder()
        .no_proxy()
        .build()
        .expect("the scenario creates a direct HTTP client");

    let oversized = client
        .post(format!("http://{address}/v1/echo"))
        .header(CONTENT_TYPE, "application/json")
        .body(vec![b'x'; 1_048_577])
        .send()
        .await
        .expect("the server answers the oversized request");
    assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        oversized.headers().get(CONNECTION),
        Some(&HeaderValue::from_static("close"))
    );

    let next = client
        .post(format!("http://{address}/v1/echo"))
        .header(CONTENT_TYPE, "application/json")
        .body("{}")
        .send()
        .await
        .expect("the next request opens a fresh connection and succeeds");
    assert_eq!(next.status(), StatusCode::OK);

    stop.send_replace(true);
    server
        .await
        .expect("the server task completes")
        .expect("the listener shuts down cleanly");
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

fn upload_router(consumed: Arc<Notify>) -> Router {
    render_limits(
        Router::new().route(
            "/v1/upload",
            post(move |request| read_chunks(request, consumed)),
        ),
        RouteLimits::builder()
            .body_whole(BodyWhole::Unbounded)
            .timeout(ROUTE_BUDGET)
            .media_types(vec!["ApplicatioN/octeT-StreaM"])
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
    let (parts, body) = request.into_parts();
    let deadline = parts
        .extensions
        .get::<ResponseDeadline>()
        .expect("the route supplies a response deadline");
    assert!(deadline.remaining().is_none());
    let mut stream = body.into_data_stream();
    let mut length = 0;
    while let Some(bytes) = stream.next().await {
        length += bytes.expect("the fixture stream yields bytes").len();
        consumed.notify_one();
    }
    assert!(
        deadline
            .remaining()
            .is_some_and(|left| !left.is_zero() && left <= ROUTE_BUDGET)
    );
    Json(length)
}
