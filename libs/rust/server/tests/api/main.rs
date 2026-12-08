#![cfg(test)]

mod listeners;
mod migrations;

use std::time::Duration;

use lorebay_server::{Server, ServerCommand};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

use helpers::Fixture;

const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

mod auth_boundary;
mod bases;
mod blob_store;
mod commands;
mod discovery;
mod helpers;
mod org_directory;
mod refusals;
mod release;
mod route_limits;
mod server_settings;
mod web_proxy;
mod writes;

#[tokio::test]
async fn bare_builder_serves_a_working_server() {
    let mut fixture = Fixture::new().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    fixture.config.listen_address = address;
    fixture.config.internal_listen_address = Some("127.0.0.1:0".parse().unwrap());
    fixture.config.render_listen_address = Some("127.0.0.1:0".parse().unwrap());
    let config = fixture.config.clone();
    let builder = Server::builder(config).command(ServerCommand::Serve);
    let serving = tokio::spawn(builder.run());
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
    let mut probe = TcpStream::connect(address).await.unwrap();
    probe
        .write_all(
            format!("GET /readyz HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
    let mut ready = String::new();
    probe.read_to_string(&mut ready).await.unwrap();
    assert!(ready.starts_with("HTTP/1.1 200 OK"), "{ready}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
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
