use std::future::pending;
use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use axum::routing::get;
use lorebay_server::{HostRoute, Listener, Server};
use reqwest::{Client, Response};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use crate::helpers::Fixture;
use crate::listeners::{configure, serve};
use crate::web_proxy;

#[tokio::test]
async fn request_over_number_answers_busy_until_another_ends() {
    let fixture = fixture(4).await;
    let (route, mut entered) = gated_route();
    let (server, (public, internal, _)) =
        serve(Server::builder(fixture.config.clone()).routes(vec![route])).await;
    let public = public.unwrap();
    let mut held = Vec::new();
    let mut gates = Vec::new();
    for (index, address) in [public, internal, public, internal].into_iter().enumerate() {
        let client = format!("198.51.100.{}", index + 1);
        held.push(tokio::spawn(send(address, path(address, public), client)));
        gates.push(entered.recv().await.unwrap());
    }
    let busy = send(public, "/api/v1/admission", "198.51.100.5").await;
    assert_eq!(busy.status(), 503);
    assert_eq!(busy.headers()["retry-after"], "1");
    assert_eq!(
        busy.json::<serde_json::Value>().await.unwrap()["code"],
        "server.timeout"
    );
    assert_eq!(
        send(internal, "/v1/admission", "198.51.100.5")
            .await
            .status(),
        503
    );
    for address in [public, internal] {
        assert_eq!(send(address, "/readyz", "198.51.100.5").await.status(), 200);
    }
    gates.remove(0).send(()).unwrap();
    assert_eq!(held.remove(0).await.unwrap().status(), 200);
    assert_eq!(
        send(public, "/api/v1/admission", "198.51.100.5")
            .await
            .status(),
        200
    );
    for gate in gates {
        gate.send(()).unwrap();
    }
    for request in held {
        assert_eq!(request.await.unwrap().status(), 200);
    }
    server.abort();
    fixture.close().await;
}

#[tokio::test]
async fn client_at_its_share_leaves_room_for_others() {
    let fixture = fixture(8).await;
    let (route, mut entered) = gated_route();
    let (server, (public, _, _)) =
        serve(Server::builder(fixture.config.clone()).routes(vec![route])).await;
    let public = public.unwrap();
    let mut held = Vec::new();
    let mut gates = Vec::new();
    for _ in 0..2 {
        held.push(tokio::spawn(send(
            public,
            "/api/v1/admission?hold",
            "198.51.100.1",
        )));
        gates.push(entered.recv().await.unwrap());
    }
    assert_eq!(
        send(public, "/api/v1/admission", "198.51.100.1")
            .await
            .status(),
        503
    );
    assert_eq!(
        send(public, "/api/v1/admission", "198.51.100.2")
            .await
            .status(),
        200
    );
    assert_eq!(send(public, "/readyz", "198.51.100.1").await.status(), 200);
    for gate in gates {
        gate.send(()).unwrap();
    }
    for request in held {
        assert_eq!(request.await.unwrap().status(), 200);
    }
    server.abort();
    fixture.close().await;
}

#[tokio::test]
async fn connection_over_number_answers_health_alone() {
    let mut fixture = fixture(512).await;
    fixture.config.capacity.connections_at_once = Some(64);
    fixture.config.capacity.advanced.readiness_timeout = Some("30s".into());
    fixture.config.bases.web = Some("https://lorebay.test:8080".into());
    fixture.config.bases.api = Some("https://lorebay.test:8081/api".into());
    let (server, (public, internal, _)) = serve(Server::builder(fixture.config.clone())).await;
    for address in [public.unwrap(), internal] {
        let mut held = Vec::new();
        for _ in 0..60 {
            let mut connection = TcpStream::connect(address).await.unwrap();
            connection
                .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .await
                .unwrap();
            let head = read_head(&mut connection).await;
            assert!(head.starts_with("HTTP/1.1 200"), "{head}");
            held.push(connection);
        }
        let health = reserved(address, "/readyz").await;
        assert!(health.starts_with("HTTP/1.1 200"), "{health}");
        let busy = reserved(address, "/unknown").await;
        assert!(busy.starts_with("HTTP/1.1 503"), "{busy}");
        assert!(
            busy.to_ascii_lowercase().contains("retry-after: 1"),
            "{busy}"
        );
        assert!(busy.contains("server.timeout"), "{busy}");
    }
    server.abort();
    fixture.close().await;
}

#[tokio::test]
async fn open_pages_leave_room_for_requests() {
    let mut fixture = fixture(4).await;
    fixture.config.capacity.advanced.body.idle = Some("30m".into());
    let (entered, mut entry) = mpsc::unbounded_channel();
    let web = Router::new().fallback(move || {
        entered.send(()).unwrap();
        pending::<&'static str>()
    });
    let (origin, upstream) = web_proxy::serve(web).await;
    fixture.config.web_process_url = Some(origin);
    let (server, (public, internal, _)) = serve(Server::builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let mut pages = Vec::new();
    for index in 1..=4 {
        pages.push(tokio::spawn(send(
            public,
            "/home",
            format!("198.51.100.{index}"),
        )));
        entry.recv().await.unwrap();
    }
    for (address, path) in [(public, "/api/v1/discovery"), (internal, "/v1/discovery")] {
        assert_eq!(send(address, path, "198.51.100.5").await.status(), 200);
    }
    for page in pages {
        page.abort();
    }
    upstream.abort();
    server.abort();
    fixture.close().await;
}

async fn fixture(requests: i64) -> Fixture {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.capacity.requests_at_once = Some(requests);
    fixture.config.capacity.request_timeout = Some("10m".into());
    fixture.config.capacity.advanced.body.time = Some("30m".into());
    fixture.config.http.trusted_proxies =
        vec!["127.0.0.1/32".parse().expect("valid proxy network")];
    fixture
}

fn gated_route() -> (HostRoute, mpsc::UnboundedReceiver<oneshot::Sender<()>>) {
    let (entered, receiver) = mpsc::unbounded_channel();
    let route = HostRoute::builder()
        .listener(Listener::Public)
        .path("/v1/admission")
        .router(Router::new().route(
            "/",
            get(move |request: Request| {
                let entered = entered.clone();
                async move {
                    if request.uri().query().is_some() {
                        let (release, wait) = oneshot::channel();
                        entered
                            .send(release)
                            .expect("held request must be released");
                        wait.await.expect("held request must be released");
                    }
                    "ok"
                }
            }),
        ))
        .build();
    (route, receiver)
}

fn path(address: SocketAddr, public: SocketAddr) -> String {
    let prefix = if address == public { "/api" } else { "" };
    format!("{prefix}/v1/admission?hold")
}

async fn send(address: SocketAddr, path: impl AsRef<str>, client: impl AsRef<str>) -> Response {
    Client::builder()
        .no_proxy()
        .build()
        .expect("test server must answer")
        .get(format!("http://{address}{}", path.as_ref()))
        .header("x-forwarded-for", client.as_ref())
        .header("lorebay-client-address", client.as_ref())
        .send()
        .await
        .expect("test server must answer")
}

async fn read_head(connection: &mut TcpStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let byte = connection
            .read_u8()
            .await
            .expect("complete HTTP response head");
        head.push(byte);
    }
    String::from_utf8(head).expect("complete HTTP response head")
}

async fn reserved(address: SocketAddr, path: &str) -> String {
    timeout(Duration::from_secs(120), async {
        loop {
            let mut connection = TcpStream::connect(address)
                .await
                .expect("test listener accepts connections");
            if connection
                .write_all(
                    format!("GET {path} HTTP/1.1\r\nHost: unknown\r\nConnection: close\r\n\r\n")
                        .as_bytes(),
                )
                .await
                .is_err()
            {
                continue;
            }
            let mut response = String::new();
            if connection.read_to_string(&mut response).await.is_ok() && !response.is_empty() {
                return response;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("reserved connection at {address}{path} gave no answer within 120s"))
}
