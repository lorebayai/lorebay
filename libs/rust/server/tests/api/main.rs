#![cfg(test)]

mod migrations;

use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use lorebay_auth::AuthState;
use lorebay_server::{Config, HostRoute, Listener, Server, ServerConfig};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};
use tower::ServiceExt;

const BODY_LIMIT: usize = 1024;
const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::test]
async fn builder_builds_from_empty_config() {
    let host_router = Router::new().route(
        "/status",
        get(|State(_auth): State<AuthState>| async { "ready" }),
    );
    let host_route = HostRoute::builder()
        .listener(Listener::Public)
        .path("/host")
        .router(host_router)
        .build();

    let directory = TempDir::new().unwrap();
    let config = ServerConfig::builder()
        .data_directory(directory.path())
        .build();
    let router = Server::builder(config)
        .routes(vec![host_route])
        .build()
        .await
        .unwrap();
    let response = router
        .oneshot(Request::get("/host/status").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), BODY_LIMIT).await.unwrap();
    assert_eq!(&body[..], b"ready");
}

#[tokio::test]
async fn password_sign_in_rejects_unknown_user_over_public_listener() {
    let directory = TempDir::new().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let config = ServerConfig::builder()
        .data_directory(directory.path())
        .server(Config::builder().bind(address).build())
        .build();
    let serving = tokio::spawn(Server::builder(config).run());
    let response = timeout(REQUEST_TIMEOUT, async {
        let body = r#"{"username":"unknown","password":"incorrect"}"#;
        let request = format!(
            "POST /api/v1/sign-in HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let mut connection = loop {
            if let Ok(connection) = TcpStream::connect(address).await {
                break connection;
            }
            sleep(CONNECT_RETRY_DELAY).await;
        };
        connection.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        connection.read_to_string(&mut response).await.unwrap();
        response
    })
    .await;
    serving.abort();
    let _ = serving.await;
    let response = response.unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(
        headers.starts_with("HTTP/1.1 401 Unauthorized\r\n"),
        "{response}"
    );
    assert!(headers.contains("content-type: application/problem+json\r\n"));
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap(),
        json!({
            "type": "about:blank",
            "title": "Unauthorized",
            "status": 401,
            "code": "auth.unauthorized",
            "errors": []
        })
    );
}
