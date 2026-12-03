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

pub async fn upload(server: &Server, registered: &Value, bytes: &'static str) -> Response {
    let mut request = server
        .client
        .put(file_url(server, registered["upload_url"].as_str().unwrap()))
        .body(bytes);
    for (name, value) in registered["headers"].as_object().unwrap() {
        request = request.header(name, value.as_str().unwrap());
    }
    request
        .send()
        .await
        .map_err(|_| "upload request failed")
        .unwrap()
}

pub async fn upload_ok(server: &Server, registered: &Value, bytes: &'static str) {
    let response = upload(server, registered, bytes).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert!(response.bytes().await.unwrap().is_empty());
}

pub async fn raw_upload(server: &Server, url: &str, extra: &str) -> TcpStream {
    let url = Url::parse(url).unwrap();
    let mut stream = TcpStream::connect(server.address).await.unwrap();
    let path = format!("{}?{}", url.path(), url.query().unwrap());
    let headers = format!(
        "PUT {path} HTTP/1.1\r\nHost: {}\r\nIf-None-Match: *\r\nExpect: 100-continue\r\n{extra}\r\n",
        server.address
    );
    stream.write_all(headers.as_bytes()).await.unwrap();
    stream
}

pub async fn read_headers(stream: &mut TcpStream) -> String {
    timeout(TEST_TIMEOUT, async {
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            let byte = stream.read_u8().await.unwrap();
            bytes.push(byte);
        }
        String::from_utf8(bytes).unwrap()
    })
    .await
    .unwrap()
}

pub async fn held_upload(server: &Server, registered: &Value) -> TcpStream {
    let mut stream = raw_upload(
        server,
        registered["upload_url"].as_str().unwrap(),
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
