use reqwest::{Response, StatusCode};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use url::Url;

use super::{Server, TEST_TIMEOUT};

pub fn file_url(server: &Server, url: &str) -> Url {
    let mut url = Url::parse(url).unwrap();
    url.set_port(Some(server.address.port())).unwrap();
    url
}

pub async fn upload(
    server: &Server,
    agent: &Value,
    store: &Value,
    bytes: &'static str,
) -> Response {
    server
        .client
        .post(format!("{}&offset=0", store["upload"].as_str().unwrap()))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .unwrap()
}

pub async fn upload_ok(server: &Server, agent: &Value, store: &Value, bytes: &'static str) {
    let response = upload(server, agent, store, bytes).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap()["received"],
        bytes.len()
    );
}

pub async fn raw_upload(server: &Server, agent: &Value, url: &str, extra: &str) -> TcpStream {
    let url = Url::parse(url).unwrap();
    let mut stream = TcpStream::connect(server.address).await.unwrap();
    let path = format!("{}?{}&offset=0", url.path(), url.query().unwrap());
    let token = agent["access_token"].as_str().unwrap();
    let headers = format!(
        "POST {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/octet-stream\r\nExpect: 100-continue\r\n{extra}\r\n",
        server.address
    );
    stream.write_all(headers.as_bytes()).await.unwrap();
    stream
}

pub async fn read_headers(stream: &mut TcpStream) -> String {
    timeout(TEST_TIMEOUT, async {
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            bytes.push(stream.read_u8().await.unwrap());
        }
        String::from_utf8(bytes).unwrap()
    })
    .await
    .unwrap()
}

pub async fn held_upload(server: &Server, agent: &Value, store: &Value) -> TcpStream {
    let mut stream = raw_upload(
        server,
        agent,
        store["upload"].as_str().unwrap(),
        "Content-Length: 4\r\n",
    )
    .await;
    assert!(
        read_headers(&mut stream)
            .await
            .starts_with("HTTP/1.1 100 Continue")
    );
    stream
}
