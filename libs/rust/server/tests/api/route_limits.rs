use std::net::SocketAddr;
use std::time::Duration;

use anyhow::Result;
use axum::Router;
use axum::body::Bytes;
use axum::routing::{get, post};
use lorebay_http::{BodyWhole, HttpLimits, RouteLimits};
use lorebay_server::{HostRoute, Listener, Server};
use lorebay_types::Surface;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::REQUEST_TIMEOUT;

use crate::helpers::Fixture;
use crate::listeners::{configure, request, serve};

#[tokio::test]
async fn host_groups_keep_independent_size_and_media_limits() {
    let default_limit = HttpLimits::default().body_limit;
    let large = format!("\"{}\"", "x".repeat(default_limit));
    for listener in [Listener::Public, Listener::Internal] {
        let mut fixture = Fixture::new().await;
        let routes = vec![
            host(listener, "/docs/default", None, None),
            host(
                listener,
                "/docs/small",
                None,
                Some(RouteLimits::builder().body_limit(1_usize).build()),
            ),
            host(
                listener,
                "/docs/large",
                Some(Surface("web_api")),
                Some(
                    RouteLimits::builder()
                        .body_limit(2 * default_limit)
                        .body_whole(BodyWhole::Unbounded)
                        .build(),
                ),
            ),
            host(
                listener,
                "/docs/text",
                Some(Surface("web_api")),
                Some(
                    RouteLimits::builder()
                        .media_types(vec!["text/plain"])
                        .build(),
                ),
            ),
        ];
        let (serving, address) = start(&mut fixture, listener, routes).await;
        for (group, media, body, status) in [
            ("default", "application/json", "{}", 200),
            ("small", "application/json", "{}", 413),
            ("default", "application/json", large.as_str(), 413),
            ("large", "application/json", large.as_str(), 200),
            ("default", "text/plain", "text", 415),
            ("text", "text/plain", "text", 200),
        ] {
            let response = probe(address, &format!("/docs/{group}/echo"), media, body).await;
            assert!(
                response.starts_with(&format!("HTTP/1.1 {status} ")),
                "{response}"
            );
            let (_, response_body) = response.split_once("\r\n\r\n").unwrap();
            match status {
                200 => assert_eq!(response_body, body.len().to_string()),
                413 => assert!(response_body.contains("validation.payload_too_large")),
                415 => assert!(response_body.contains("validation.unsupported_media_type")),
                _ => panic!("unexpected case"),
            }
        }
        serving.abort();
        let _ = serving.await;
        fixture.close().await;
    }
}

#[tokio::test]
async fn host_groups_keep_independent_handler_timeouts() {
    for listener in [Listener::Public, Listener::Internal] {
        let mut fixture = Fixture::new().await;
        let routes = vec![
            host(listener, "/docs/default", None, None),
            host(
                listener,
                "/docs/short",
                Some(Surface("web_api")),
                Some(
                    RouteLimits::builder()
                        .timeout(Duration::from_millis(20))
                        .build(),
                ),
            ),
        ];
        let (serving, address) = start(&mut fixture, listener, routes).await;
        let response = request(address, "GET", "/docs/short/slow", "").await;
        assert!(
            response.starts_with("HTTP/1.1 503 Service Unavailable\r\n"),
            "{response}"
        );
        assert!(response.contains("server.timeout"), "{response}");
        let response = request(address, "GET", "/docs/default/slow", "").await;
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(response.ends_with("finished"), "{response}");
        serving.abort();
        let _ = serving.await;
        fixture.close().await;
    }
}

#[tokio::test]
async fn oauth_posts_refuse_large_or_mistyped_bodies_with_oauth_errors() {
    let mut fixture = Fixture::new().await;
    fixture.config.identity.registration_body_limit_bytes = Some(HttpLimits::default().body_limit);
    let (serving, address) = start(&mut fixture, Listener::Public, Vec::new()).await;
    let large = "x".repeat(HttpLimits::default().body_limit + 1);
    let form = "application/x-www-form-urlencoded";
    for (endpoint, accepted, code) in [
        ("register", "application/json", "invalid_client_metadata"),
        ("device", form, "invalid_request"),
        ("token", form, "invalid_request"),
    ] {
        for (media, body, status) in [(accepted, large.as_str(), 413), ("text/plain", "x", 415)] {
            let response = probe(address, &format!("/api/oauth/{endpoint}"), media, body).await;
            assert!(
                response.starts_with(&format!("HTTP/1.1 {status} ")),
                "{response}"
            );
            let (_, response_body) = response.split_once("\r\n\r\n").unwrap();
            let response_body: Value = serde_json::from_str(response_body).unwrap();
            assert_eq!(response_body["error"], code, "{response}");
        }
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn oauth_token_and_device_follow_capacity_body_limit() {
    let mut fixture = Fixture::new().await;
    fixture.config.capacity.advanced.body.limit = Some("64KiB".into());
    let (serving, address) = start(&mut fixture, Listener::Public, Vec::new()).await;
    let accepted = "x".repeat(64_001);
    let too_large = "x".repeat(65_537);
    let form = "application/x-www-form-urlencoded";
    for endpoint in ["device", "token"] {
        for (body, status) in [(accepted.as_str(), 400), (too_large.as_str(), 413)] {
            let response = probe(address, &format!("/api/oauth/{endpoint}"), form, body).await;
            assert!(
                response.starts_with(&format!("HTTP/1.1 {status} ")),
                "{response}"
            );
            let (_, response_body) = response.split_once("\r\n\r\n").unwrap();
            let response_body: Value = serde_json::from_str(response_body).unwrap();
            assert_eq!(response_body["error"], "invalid_request", "{response}");
        }
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

fn host(
    listener: Listener,
    path: &'static str,
    surface: Option<Surface>,
    limits: Option<RouteLimits>,
) -> HostRoute {
    let mut route = HostRoute::builder()
        .listener(listener)
        .path(path)
        .surface(surface)
        .router(
            Router::new()
                .route(
                    "/echo",
                    post(|body: Bytes| async move { body.len().to_string() }),
                )
                .route(
                    "/slow",
                    get(|| async {
                        sleep(Duration::from_millis(200)).await;
                        "finished"
                    }),
                ),
        )
        .build();
    if let Some(limits) = limits {
        route.limits = limits;
    }
    route
}

async fn start(
    fixture: &mut Fixture,
    listener: Listener,
    routes: Vec<HostRoute>,
) -> (JoinHandle<Result<()>>, SocketAddr) {
    configure(&mut fixture.config);
    let builder = Server::builder(fixture.config.clone()).routes(routes);
    let (serving, (public, internal, _)) = serve(builder).await;
    let address = match listener {
        Listener::Public => public.unwrap(),
        Listener::Internal => internal,
    };
    let response = request(address, "GET", "/readyz", "").await;
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
    (serving, address)
}

async fn probe(address: SocketAddr, path: &str, media: &str, body: &str) -> String {
    timeout(REQUEST_TIMEOUT, async {
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream.write_all(format!(
            "POST {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: {media}\r\nContent-Length: {}\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n", body.len()
        ).as_bytes()).await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(stream.read_u8().await.unwrap());
        }
        if head.starts_with(b"HTTP/1.1 100 Continue\r\n") {
            stream.write_all(body.as_bytes()).await.unwrap();
            head.clear();
        }
        stream.read_to_end(&mut head).await.unwrap();
        String::from_utf8(head).unwrap()
    }).await.unwrap()
}
