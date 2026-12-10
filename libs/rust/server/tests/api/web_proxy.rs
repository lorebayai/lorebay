use std::convert::Infallible;
use std::fs;
use std::future::{Future, pending};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Request;
use axum::http::header::{CONTENT_LENGTH, TRANSFER_ENCODING};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{Html, IntoResponse, Response};
use futures_util::{StreamExt, stream};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use lorebay_auth::ConsentPages;
use lorebay_config::SectionSources;
use lorebay_http::{BODY_IDLE_LIMIT, ROUTE_TIMEOUT, serve as serve_http};
use lorebay_server::{Server, ServerCommand, ServerConfig};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tower::ServiceExt;

use crate::REQUEST_TIMEOUT;
use crate::helpers::{Fixture, TEST_HASH_KEY};
use crate::listeners::{self, configure, request};

const CHUNKS: usize = 2048;
const CHUNK_SIZE: usize = 65536;

#[tokio::test]
async fn web_fallback_streams_browser_requests_and_responses() {
    let mut fixture = Fixture::new().await;
    fixture.config.bases.web = Some("https://lorebay.example.com:8443".into());
    let uploaded = Arc::new(Notify::new());
    let sent = Arc::new(AtomicUsize::new(0));
    let finished = Arc::new(Notify::new());
    let (observed, mut records) = mpsc::unbounded_channel();
    let app = Router::new().fallback({
        let uploaded = uploaded.clone();
        let transfer = (sent.clone(), finished.clone());
        move |request: Request| {
            let uploaded = uploaded.clone();
            let transfer = transfer.clone();
            let observed = observed.clone();
            record_stream(request, uploaded, transfer, observed)
        }
    });
    let (origin, upstream) = serve(app).await;
    fixture.config.web_process_url = Some(origin);
    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    let (public, serving) = serve(router).await;
    let client = Client::builder(TokioExecutor::new()).build_http::<Body>();
    check_framing(&client, &public, &mut records).await;
    check_transfer_length(&fixture, &client).await;
    let outgoing = stream_request(&public, gated_body("first", "last", uploaded));
    let response = bounded(client.request(outgoing)).await.unwrap();
    assert_browser_request(bounded(records.recv()).await.unwrap());
    assert_streamed_response(response.map(Body::new), sent, finished).await;
    assert!(records.try_recv().is_err(), "redirect must not be followed");
    serving.abort();
    upstream.abort();
    fixture.close().await;
}

#[tokio::test]
async fn web_fallback_preserves_native_routes_and_listener_isolation() {
    let mut fixture = Fixture::new().await;
    let (observed, mut calls) = mpsc::unbounded_channel();
    let (origin, upstream) = serve(Router::new().fallback(move |request: Request| {
        observed.send(request.uri().clone()).unwrap();
        async { "web" }
    }))
    .await;
    let builder = Server::builder(fixture.config.clone());
    let router = builder.build().await.unwrap();
    let missing = Request::builder().uri("/home").body(Body::empty()).unwrap();
    let response = router.oneshot(missing).await.unwrap();
    assert_eq!(response.status(), 404);
    let problem: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(
        problem,
        json!({"type":"about:blank", "title":"Not found", "status":404, "code":"not_found.generic", "detail":"The path doesn't exist or you don't have access.", "exit_code":4})
    );
    assert!(calls.try_recv().is_err());
    configure(&mut fixture.config);
    fixture.config.web_process_url = Some(origin);
    let mut config = fixture.config.clone();
    let builder = Server::builder(config.clone())
        .command(ServerCommand::Serve)
        .consent_pages(Arc::new(SuppliedPages));
    let (server, (public, internal, render)) = listeners::serve(builder).await;
    config.listen_address = public.unwrap();
    config.internal_listen_address = Some(internal);
    config.render_listen_address = render;
    check_native(&config).await;
    assert!(
        calls.try_recv().is_err(),
        "native routes must not reach upstream"
    );
    let client = Client::builder(TokioExecutor::new()).build_http::<Body>();
    assert_forwarded_get(&client, config.listen_address, "/home", &mut calls).await;
    assert!(
        request(config.listen_address, "GET", "/apiary", "")
            .await
            .starts_with("HTTP/1.1 200 OK")
    );
    assert_eq!(calls.try_recv().unwrap().to_string(), "/apiary");
    assert_forwarded_get(
        &client,
        config.listen_address,
        "/sign-in/code?code=BCDF-GHJK",
        &mut calls,
    )
    .await;
    server.abort();
    let _ = server.await;
    upstream.abort();
    fixture.close().await;
}

#[tokio::test]
async fn web_fallback_refuses_invalid_origins_and_bounds_upstream_failure() {
    let mut fixture = Fixture::new().await;
    let data = fixture.directory.path().join("not-created");
    fixture.config.data_directory = data.clone();
    for origin in [
        "",
        "file:///tmp/web",
        "http://user:pass@127.0.0.1",
        "http://127.0.0.1/prefix",
        "http://127.0.0.1/?q=1",
        "http://127.0.0.1/#fragment",
    ] {
        fixture.config.web_process_url = Some(origin.into());
        let error = Server::builder(fixture.config.clone())
            .build()
            .await
            .unwrap_err();
        assert!(error.to_string().contains("web_process_url"), "{error}");
        assert!(!data.exists());
    }
    fixture.config.web_process_url = Some("http://127.0.0.1:80/".into());
    check_absolute_form(&fixture).await;
    let (origin, upstream) = serve(Router::new().fallback(|request: Request| async {
        let response = pending::<Response>().await;
        drop(request);
        response
    }))
    .await;
    let file = fixture.directory.path().join("proxy.json");
    fs::write(
        &file,
        json!({
            "database_url": fixture.config.database_url.as_ref().unwrap().expose(),
            "data_directory": data, "web_process_url": origin, "identity": {"hash_key": TEST_HASH_KEY},
        })
        .to_string(),
    )
    .unwrap();
    let config = ServerConfig::load(
        &SectionSources::builder()
            .env_prefix("LOREBAY")
            .json_file(Some(file))
            .build(),
    )
    .unwrap();
    assert_eq!(config.web_process_url, Some(origin));
    let router = Server::builder(config).build().await.unwrap();
    check_blocked_upload(router.clone()).await;
    let response = timeout(
        ROUTE_TIMEOUT + REQUEST_TIMEOUT,
        router.oneshot(Request::builder().uri("/home").body(Body::empty()).unwrap()),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(response.status(), 500);
    let problem: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(problem["code"], "server.internal");
    upstream.abort();
    fixture.close().await;
}

async fn check_absolute_form(fixture: &Fixture) {
    fixture.config.validate().unwrap();
    let (observed, mut calls) = mpsc::unbounded_channel();
    let (origin, upstream) = serve(Router::new().fallback(move || {
        observed.send(()).unwrap();
        async { "unexpected upstream" }
    }))
    .await;
    let mut config = fixture.config.clone();
    config.web_process_url = Some(origin);
    let router = Server::builder(config).build().await.unwrap();
    let mut query_only = Request::new(Body::empty());
    *query_only.uri_mut() = Uri::builder().path_and_query("?only=1").build().unwrap();
    let response = router.clone().oneshot(query_only).await.unwrap();
    assert!(
        calls.try_recv().is_err(),
        "query-only target reached upstream: {response:?}"
    );
    assert_eq!(response.status(), 404);
    let problem: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(problem["code"], "not_found.generic");
    let (public, serving) = serve(router).await;
    let address = public.strip_prefix("http://").unwrap().parse().unwrap();
    for target in [
        format!("http://{address}/home"),
        "http://other.example".to_owned(),
        "http://other.example?only=1".to_owned(),
        "http://other.example/home".to_owned(),
    ] {
        let response = request(address, "GET", &target, "").await;
        assert!(
            calls.try_recv().is_err(),
            "upstream call: {target}: {response}"
        );
        assert!(
            response.starts_with("HTTP/1.1 404 Not Found"),
            "{target}: {response}"
        );
        assert!(
            response.contains("not_found.generic"),
            "{target}: {response}"
        );
    }
    serving.abort();
    upstream.abort();
}

pub(crate) async fn serve(router: Router) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let serving = tokio::spawn(async move {
        let (_running, stopped) = watch::channel(false);
        serve_http(listener, router, stopped).await.unwrap();
    });
    (origin, serving)
}

fn assert_absent(headers: &HeaderMap, names: &str) {
    for name in names.split_whitespace() {
        assert!(!headers.contains_key(name), "{name}: {headers:?}");
    }
}

async fn record_stream(
    request: Request,
    uploaded: Arc<Notify>,
    transfer: (Arc<AtomicUsize>, Arc<Notify>),
    observed: mpsc::UnboundedSender<(Method, Uri, HeaderMap)>,
) -> Response {
    let (parts, body) = request.into_parts();
    observed
        .send((parts.method.clone(), parts.uri, parts.headers))
        .unwrap();
    if parts.method == Method::HEAD {
        assert_eq!(bounded(to_bytes(body, 1024)).await.unwrap(), "payload");
        return Response::builder()
            .header(CONTENT_LENGTH, "123")
            .body(Body::empty())
            .unwrap();
    }
    if parts.method == Method::GET {
        return Response::new(Body::from(to_bytes(body, 1024).await.unwrap()));
    }
    let mut stream = body.into_data_stream();
    assert_eq!(stream.next().await.unwrap().unwrap(), "first");
    uploaded.notify_one();
    assert_eq!(stream.next().await.unwrap().unwrap(), "last");
    assert!(stream.next().await.is_none());
    Response::builder()
        .status(StatusCode::TEMPORARY_REDIRECT)
        .header("location", "/sign-in?next=%2Fhome")
        .header("set-cookie", "session=one; HttpOnly")
        .header("set-cookie", "csrf=two; Secure")
        .header("connection", "x-upstream-hop")
        .header("connection", "x-other-hop")
        .header("x-upstream-hop", "hidden")
        .header("x-other-hop", "hidden")
        .header("proxy-authenticate", "hidden")
        .body(Body::from_stream(
            stream::iter([Ok::<_, axum::Error>(Bytes::from("page"))])
                .chain(measured_body(transfer.0, transfer.1).into_data_stream()),
        ))
        .unwrap()
}

fn gated_body(first: &'static str, last: &'static str, gate: Arc<Notify>) -> Body {
    Body::from_stream(
        stream::iter([Ok::<_, Infallible>(Bytes::from(first))]).chain(stream::once(async move {
            gate.notified().await;
            Ok(Bytes::from(last))
        })),
    )
}

fn assert_browser_request((method, uri, headers): (Method, Uri, HeaderMap)) {
    assert_eq!(method, "PATCH");
    assert_eq!(
        uri.to_string(),
        "/team/a%2Fb/../%2e%2e/home?next=%2Fhome&x=1&x=2"
    );
    assert_eq!(headers["host"], "lorebay.example.com:8443");
    assert_eq!(headers["cookie"], "session=browser");
    assert_eq!(headers["authorization"], "Bearer browser");
    assert_absent(
        &headers,
        "connection x-client-hop x-other-hop forwarded x-forwarded-host x-real-ip lorebay-client-address",
    );
}

async fn assert_streamed_response(
    response: Response,
    sent: Arc<AtomicUsize>,
    finished: Arc<Notify>,
) {
    assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(response.headers()["location"], "/sign-in?next=%2Fhome");
    let cookies: Vec<_> = response.headers().get_all("set-cookie").iter().collect();
    assert_eq!(cookies, ["session=one; HttpOnly", "csrf=two; Secure"]);
    assert_absent(
        response.headers(),
        "connection x-upstream-hop x-other-hop proxy-authenticate",
    );
    assert_eq!(response.headers()[TRANSFER_ENCODING], "chunked");
    let mut body = response.into_body().into_data_stream();
    assert_eq!(bounded(body.next()).await.unwrap().unwrap(), "page");
    assert!(timeout(REQUEST_TIMEOUT, finished.notified()).await.is_err());
    assert!(
        sent.load(Ordering::Acquire) < CHUNKS,
        "upstream response was read eagerly"
    );
    let count = timeout(ROUTE_TIMEOUT, async {
        let mut count = 0;
        while let Some(bytes) = body.next().await {
            let bytes = bytes.unwrap();
            assert!(bytes.iter().all(|byte| *byte == b'x'));
            count += bytes.len();
        }
        count
    })
    .await
    .unwrap();
    assert_eq!(count, CHUNKS * CHUNK_SIZE);
}

fn stream_request(public: &str, body: Body) -> Request {
    Request::builder()
        .method("PATCH")
        .uri(format!(
            "{public}/team/a%2Fb/../%2e%2e/home?next=%2Fhome&x=1&x=2"
        ))
        .header("host", "attacker.invalid")
        .header("cookie", "session=browser")
        .header("authorization", "Bearer browser")
        .header("connection", "x-client-hop")
        .header("connection", "x-other-hop")
        .header("x-client-hop", "hidden")
        .header("x-other-hop", "hidden")
        .header("forwarded", "host=attacker.invalid")
        .header("x-forwarded-host", "attacker.invalid")
        .header("x-real-ip", "192.0.2.1")
        .header("lorebay-client-address", "192.0.2.2")
        .body(body)
        .unwrap()
}

fn measured_body(sent: Arc<AtomicUsize>, finished: Arc<Notify>) -> Body {
    let bytes = Bytes::from(vec![b'x'; CHUNK_SIZE]);
    Body::from_stream(stream::iter((0..CHUNKS).map(move |_| {
        if sent.fetch_add(1, Ordering::AcqRel) + 1 == CHUNKS {
            finished.notify_one();
        }
        Ok::<_, Infallible>(bytes.clone())
    })))
}

async fn check_blocked_upload(router: Router) {
    let sent = Arc::new(AtomicUsize::new(0));
    let outgoing = Request::builder()
        .method("POST")
        .uri("/blocked-upload")
        .header(CONTENT_LENGTH, CHUNKS * CHUNK_SIZE)
        .body(measured_body(sent.clone(), Arc::new(Notify::new())))
        .unwrap();
    let response = timeout(BODY_IDLE_LIMIT + REQUEST_TIMEOUT, router.oneshot(outgoing))
        .await
        .expect("stalled upload must have an idle deadline")
        .unwrap();
    assert_eq!(response.status(), 500);
    assert!(
        sent.load(Ordering::Acquire) < CHUNKS,
        "request body was read eagerly"
    );
    let problem: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(problem["code"], "server.internal");
}

async fn check_framing(
    client: &Client<HttpConnector, Body>,
    public: &str,
    records: &mut mpsc::UnboundedReceiver<(Method, Uri, HeaderMap)>,
) {
    let streaming =
        || Body::from_stream(stream::iter([Ok::<_, Infallible>(Bytes::from("payload"))]));
    for (method, framing, value, body) in [
        (Method::GET, CONTENT_LENGTH, "7", Body::from("payload")),
        (Method::GET, TRANSFER_ENCODING, "chunked", streaming()),
        (Method::HEAD, CONTENT_LENGTH, "7", Body::from("payload")),
        (Method::HEAD, TRANSFER_ENCODING, "chunked", streaming()),
    ] {
        let outgoing = Request::builder()
            .method(method.clone())
            .uri(format!("{public}/frame"))
            .header(framing, value)
            .body(body)
            .unwrap();
        let response = bounded(client.request(outgoing)).await.unwrap();
        let (length, expected) = if method == Method::HEAD {
            ("123", "")
        } else {
            ("7", "payload")
        };
        assert_eq!(response.headers().get(CONTENT_LENGTH).unwrap(), length);
        assert_eq!(
            bounded(to_bytes(Body::new(response.into_body()), 1024))
                .await
                .unwrap(),
            expected
        );
        bounded(records.recv()).await.unwrap();
    }
}

async fn bounded<T>(future: impl Future<Output = T>) -> T {
    timeout(REQUEST_TIMEOUT, future).await.unwrap()
}

async fn assert_forwarded_get(
    client: &Client<HttpConnector, Body>,
    address: SocketAddr,
    path: &str,
    calls: &mut mpsc::UnboundedReceiver<Uri>,
) {
    let outgoing = Request::builder()
        .uri(format!("http://{address}{path}"))
        .body(Body::empty())
        .unwrap();
    let response = bounded(client.request(outgoing)).await.unwrap();
    assert_eq!(response.status(), 200, "{path}");
    assert_eq!(
        bounded(to_bytes(Body::new(response.into_body()), 1024))
            .await
            .unwrap(),
        "web"
    );
    assert_eq!(calls.try_recv().unwrap().to_string(), path);
}

async fn check_native(config: &ServerConfig) {
    for (method, path, status) in [
        ("OPTIONS", "*", "404 Not Found"),
        ("CONNECT", "attacker.invalid:444", "404 Not Found"),
        ("GET", "/healthz", "200 OK"),
        ("POST", "/healthz", "405 Method Not Allowed"),
        ("GET", "/readyz", "200 OK"),
        ("GET", "/api", "404 Not Found"),
        ("GET", "/api/v1/missing", "404 Not Found"),
        ("GET", "/api/missing", "404 Not Found"),
        ("GET", "/previews/x", "404 Not Found"),
        ("PUT", "/api/v1/sign-in", "405 Method Not Allowed"),
        ("GET", "/mcp/missing", "404 Not Found"),
    ] {
        let response = request(config.listen_address, method, path, "").await;
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status}")),
            "{path}: {response}"
        );
    }
    let response = request(config.listen_address, "GET", "/oauth/authorize", "").await;
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(
        response.contains("content-type: text/html; charset=utf-8"),
        "{response}"
    );
    assert!(
        response.ends_with("<p>host authorization</p>"),
        "{response}"
    );
    for address in [
        config.internal_listen_address.unwrap(),
        config.render_listen_address.unwrap(),
    ] {
        let response = request(address, "GET", "/home", "").await;
        assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{response}");
    }
}

struct SuppliedPages;

impl ConsentPages for SuppliedPages {
    fn authorization(&self) -> Response {
        Html("<p>host authorization</p>").into_response()
    }
}

async fn check_transfer_length(fixture: &Fixture, client: &Client<HttpConnector, Body>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = fixture.config.clone();
    config.web_process_url = Some(format!("http://{}", listener.local_addr().unwrap()));
    let upstream = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(bounded(socket.read_u8()).await.unwrap());
        }
        bounded(socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n7\r\npayload\r\n0\r\n\r\n")).await.unwrap();
    });
    let router = Server::builder(config).build().await.unwrap();
    let (public, serving) = serve(router).await;
    let outgoing = Request::builder()
        .uri(format!("{public}/mixed-framing"))
        .body(Body::empty())
        .unwrap();
    let response = bounded(client.request(outgoing)).await.unwrap();
    assert!(!response.headers().contains_key(CONTENT_LENGTH));
    assert_eq!(response.headers()[TRANSFER_ENCODING], "chunked");
    assert_eq!(
        bounded(to_bytes(Body::new(response.into_body()), 1024))
            .await
            .unwrap(),
        "payload"
    );
    bounded(upstream).await.unwrap();
    serving.abort();
}
