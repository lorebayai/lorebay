use std::convert::Infallible;
use std::future::pending;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use futures_util::stream;
use ipnet::IpNet;
use lorebay_http::{
    AdmissionCount, ConnectionLimits, HttpLimits, ListenerKind, ProblemSettings, RouteLimits,
    admit_requests, apply_limits, apply_listener, apply_problems, count_open_answers, serve,
};
use lorebay_problem::ExitCodes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::advance;
use tower::ServiceExt;

#[tokio::test]
async fn client_at_its_connection_share_leaves_room_for_others() {
    let router = router(512, 64);
    let mut streams = Vec::new();
    for _ in 0..16 {
        let response = answer(&router, "/stream", "198.51.100.1").await;
        assert_eq!(response.status(), 200);
        streams.push(response);
    }
    assert_eq!(answer(&router, "/ok", "198.51.100.1").await.status(), 503);
    assert_eq!(answer(&router, "/ok", "198.51.100.2").await.status(), 200);
}

#[tokio::test]
async fn open_stream_leaves_room_for_requests() {
    let router = router(4, 64);
    let stream = answer(&router, "/stream", "198.51.100.1").await;
    assert_eq!(stream.status(), 200);
    assert_eq!(answer(&router, "/ok", "198.51.100.1").await.status(), 200);
}

#[tokio::test]
async fn trusted_proxy_address_has_no_share() {
    let (entered, mut entry) = mpsc::unbounded_channel();
    let held = Router::new().route(
        "/held",
        get(move || {
            entered.send(()).unwrap();
            pending::<&'static str>()
        }),
    );
    let router = layers(held.route("/ok", get(|| async { "ok" })), 4, 64);
    let first = tokio::spawn(router.clone().oneshot(call("/held", "127.0.0.1")));
    entry.recv().await.unwrap();
    assert_eq!(answer(&router, "/ok", "127.0.0.1").await.status(), 200);
    first.abort();
}

#[tokio::test]
async fn place_frees_when_client_goes_away() {
    let (entered, mut entry) = mpsc::unbounded_channel();
    let (dropped, observed) = oneshot::channel();
    let guard = Arc::new(Mutex::new(Some(OnDrop(Some(dropped)))));
    let held = Router::new()
        .route(
            "/held",
            get(move || {
                let guard = guard.lock().unwrap().take().unwrap();
                entered.send(()).unwrap();
                async move {
                    let _guard = guard;
                    pending::<&'static str>().await
                }
            }),
        )
        .route("/ok", get(|| async { "ok" }));
    let (address, serving) = start(layers(held, 4, 64), ConnectionLimits::default()).await;
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection
        .write_all(
            b"GET /held HTTP/1.1\r\nHost: localhost\r\nX-Forwarded-For: 198.51.100.1\r\n\r\n",
        )
        .await
        .unwrap();
    entry.recv().await.unwrap();
    drop(connection);
    observed.await.unwrap();
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!("http://{address}/ok"))
        .header("x-forwarded-for", "198.51.100.1")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    serving.abort();
}

#[tokio::test(start_paused = true)]
async fn place_frees_when_body_stops_arriving() {
    let (entered, mut entry) = mpsc::unbounded_channel();
    let mut entered = Some(entered);
    let body = Body::from_stream(stream::poll_fn(move |_| {
        if let Some(entered) = entered.take() {
            entered.send(()).unwrap();
        }
        Poll::<Option<Result<Bytes, Infallible>>>::Pending
    }));
    let app = apply_limits(
        Router::new()
            .route("/body", post(|_: Bytes| async { "ok" }))
            .route("/ok", get(|| async { "ok" })),
        RouteLimits::builder().build(),
    );
    let router = layers(app, 4, 64);
    let mut request = call("/body", "198.51.100.1");
    *request.method_mut() = Method::POST;
    request
        .headers_mut()
        .insert("content-type", "application/json".parse().unwrap());
    *request.body_mut() = body;
    let first = tokio::spawn(router.clone().oneshot(request));
    entry.recv().await.unwrap();
    advance(Duration::from_secs(31)).await;
    assert_eq!(
        first.await.unwrap().unwrap().status(),
        StatusCode::REQUEST_TIMEOUT
    );
    assert_eq!(answer(&router, "/ok", "198.51.100.1").await.status(), 200);
}

#[tokio::test(start_paused = true)]
async fn connection_closes_when_head_stops_arriving() {
    let (address, serving) = start(router(4, 64), ConnectionLimits::default()).await;
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection
        .write_all(b"GET /ok HTTP/1.1\r\nHost:")
        .await
        .unwrap();
    let mut response = Vec::new();
    connection.read_to_end(&mut response).await.unwrap();
    assert!(response.is_empty() || response.starts_with(b"HTTP/1.1 408"));
    serving.abort();
}

fn router(requests: usize, connections: usize) -> Router {
    layers(
        Router::new().route("/ok", get(|| async { "ok" })).route(
            "/stream",
            get(|| async { Body::from_stream(stream::pending::<Result<Bytes, Infallible>>()) }),
        ),
        requests,
        connections,
    )
}

#[expect(
    clippy::expect_used,
    reason = "invalid setup or a failed exchange must fail the scenario"
)]
fn layers(router: Router, requests: usize, connections: usize) -> Router {
    let trusted: Arc<[IpNet]> = Arc::from(["127.0.0.1/32".parse().expect("valid proxy network")]);
    let router = apply_listener(router, ListenerKind::Public, trusted.to_vec());
    let router = admit_requests(
        router,
        AdmissionCount::new(requests, "capacity.requests_at_once"),
        ListenerKind::Public,
        trusted.clone(),
        64,
    );
    let router = count_open_answers(
        router,
        AdmissionCount::new(connections, "capacity.connections_at_once"),
        ListenerKind::Public,
        trusted,
        64,
    );
    apply_problems(
        router,
        ProblemSettings::builder()
            .host("test")
            .exit_codes(ExitCodes::Include)
            .build(),
    )
}

#[expect(
    clippy::expect_used,
    reason = "invalid setup or a failed exchange must fail the scenario"
)]
fn call(path: &str, client: &str) -> Request {
    let mut request = Request::builder()
        .uri(path)
        .header("x-forwarded-for", client)
        .body(Body::empty())
        .expect("valid test request");
    request.extensions_mut().insert(
        "127.0.0.1:1234"
            .parse::<SocketAddr>()
            .expect("valid test request"),
    );
    request
}

#[expect(
    clippy::expect_used,
    reason = "invalid setup or a failed exchange must fail the scenario"
)]
async fn start(router: Router, limits: ConnectionLimits) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("test listener must serve");
    let address = listener.local_addr().expect("test listener must serve");
    let serving = tokio::spawn(async move {
        let (_stop, stopped) = watch::channel(false);
        serve(
            listener,
            router,
            stopped,
            HttpLimits::default().accept_retry,
            limits,
        )
        .await
        .expect("test listener must serve");
    });
    (address, serving)
}

struct OnDrop(Option<oneshot::Sender<()>>);
impl Drop for OnDrop {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

async fn answer(router: &Router, path: &str, client: &str) -> Response {
    router.clone().oneshot(call(path, client)).await.unwrap()
}
