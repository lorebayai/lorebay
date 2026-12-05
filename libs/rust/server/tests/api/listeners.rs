use std::net::{SocketAddr, TcpListener as PortReservation};

use lorebay_jobs::ProcessRole;
use lorebay_server::{Server, ServerConfig};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

use crate::helpers::Fixture;
use crate::{CONNECT_RETRY_DELAY, REQUEST_TIMEOUT};

#[tokio::test]
async fn health_answers_on_both_listeners() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let config = fixture.config.clone();
    let serving = tokio::spawn(Server::builder(config.clone()).run());
    for address in [
        config.listen_address,
        config.internal_listen_address.unwrap(),
    ] {
        for path in ["/healthz", "/readyz"] {
            let response = request(address, "GET", path, "").await;
            assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        }
        let response = request(
            address,
            "POST",
            "/api/v1/sign-in",
            r#"{"username":"unknown","password":"incorrect"}"#,
        )
        .await;
        assert!(
            response.starts_with("HTTP/1.1 401 Unauthorized"),
            "{response}"
        );
        assert!(response.contains("auth.unauthorized"), "{response}");
    }
    let response = request(config.render_listen_address.unwrap(), "GET", "/readyz", "").await;
    assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{response}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn work_only_process_opens_render_and_internal_health() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.roles = serde_json::from_value(json!(["work"])).unwrap();
    let config = fixture.config.clone();
    let serving = tokio::spawn(Server::builder(config.clone()).run());
    let response = request(
        config.internal_listen_address.unwrap(),
        "GET",
        "/readyz",
        "",
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(TcpStream::connect(config.listen_address).await.is_err());
    let response = request(
        config.render_listen_address.unwrap(),
        "GET",
        "/api/v1/sign-in",
        "",
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{response}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn serve_only_process_opens_no_render_listener() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.roles = serde_json::from_value(json!(["serve"])).unwrap();
    let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
    fixture.config.render_listen_address = Some(occupied.local_addr().unwrap());
    let config = fixture.config.clone();
    let serving = tokio::spawn(Server::builder(config.clone()).run());
    let response = request(config.listen_address, "GET", "/readyz", "").await;
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    drop(occupied);
    assert!(
        TcpStream::connect(config.render_listen_address.unwrap())
            .await
            .is_err()
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn bind_failure_names_the_listener_key() {
    let mut fixture = Fixture::new().await;
    let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
    for key in [
        "listen_address",
        "internal_listen_address",
        "render_listen_address",
    ] {
        configure(&mut fixture.config);
        let address = occupied.local_addr().unwrap();
        match key {
            "listen_address" => fixture.config.listen_address = address,
            "internal_listen_address" => fixture.config.internal_listen_address = Some(address),
            _ => fixture.config.render_listen_address = Some(address),
        }
        let error = Server::builder(fixture.config.clone())
            .run()
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains(key), "{error:#}");
        assert!(!fixture.directory.path().join("signing.key").exists());
    }
    fixture.close().await;
}

#[tokio::test]
async fn missing_listener_address_refuses_startup_naming_it() {
    let mut fixture = Fixture::new().await;
    let data = fixture.directory.path().join("not-created");
    fixture.config.data_directory = data.clone();
    for (roles, key) in [
        (vec![ProcessRole::Serve], "internal_listen_address"),
        (vec![ProcessRole::Work], "render_listen_address"),
        (vec![ProcessRole::Work], "internal_listen_address"),
        (
            vec![ProcessRole::Serve, ProcessRole::Work],
            "render_listen_address",
        ),
    ] {
        configure(&mut fixture.config);
        fixture.config.roles = roles;
        match key {
            "internal_listen_address" => fixture.config.internal_listen_address = None,
            _ => fixture.config.render_listen_address = None,
        }
        let error = Server::builder(fixture.config.clone())
            .run()
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains(key), "{error:#}");
        assert!(!data.exists(), "startup must refuse before opening stores");
        assert!(PortReservation::bind(fixture.config.listen_address).is_ok());
    }
    configure(&mut fixture.config);
    fixture.config.roles = vec![ProcessRole::Serve];
    fixture.config.render_listen_address = None;
    let address = fixture.config.listen_address;
    let serving = tokio::spawn(Server::builder(fixture.config.clone()).run());
    assert!(
        request(address, "GET", "/readyz", "")
            .await
            .starts_with("HTTP/1.1 200 OK")
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

fn configure(config: &mut ServerConfig) {
    let reservations = [(); 3].map(|()| PortReservation::bind("127.0.0.1:0").unwrap());
    let [public, internal, render] = reservations.map(|listener| listener.local_addr().unwrap());
    config.listen_address = public;
    config.internal_listen_address = Some(internal);
    config.render_listen_address = Some(render);
}

async fn request(address: SocketAddr, method: &str, path: &str, body: &str) -> String {
    timeout(REQUEST_TIMEOUT, async {
        let mut connection = loop {
            if let Ok(connection) = TcpStream::connect(address).await {
                break connection;
            }
            sleep(CONNECT_RETRY_DELAY).await;
        };
        connection.write_all(format!(
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len(),
        ).as_bytes()).await.unwrap();
        let mut response = String::new();
        connection.read_to_string(&mut response).await.unwrap();
        response
    }).await.unwrap()
}
