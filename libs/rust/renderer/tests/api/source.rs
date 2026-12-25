use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use lorebay_config::SizeText;
use lorebay_renderer::{
    FileKind, LimitsConfig, PreviewKind, PreviewRenderer, REASON_SOURCE_TOO_LARGE, RenderError,
    RenderRequest, RendererClient, RenditionKind, SIDECAR_KINDS, SandboxConfig, SidecarConfig,
};
use reqwest::header::RETRY_AFTER;
use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};
use tokio::io::{self, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::fixtures::two_page_pdf;
use crate::helpers::{
    RENDERER_IMAGE, TestSidecar, assert_source_failed, assert_unrenderable, mount_engine_ready,
    mount_source, pdf_request, post_render, read_problem,
};

#[tokio::test]
async fn render_releases_unacknowledged_sandbox_capacity() -> Result<()> {
    let engine = MockServer::start().await;
    mount_engine_ready(&engine).await;
    let create_arrived = mount_create_failures(&engine).await;
    let source = MockServer::start().await;
    mount_source(&source, ResponseTemplate::new(200).set_body_string("pdf")).await;
    let app = TestSidecar::with_sandbox(
        SandboxConfig::builder()
            .docker_host(engine.uri())
            .max_concurrent(1)
            .build(),
    )
    .await?;
    let http = Client::builder().timeout(WITNESS_TIMEOUT).build()?;
    for _ in 0..2 {
        let request = pdf_request(&source, 3, RenditionKind::Still, 1024)?;
        let response = post_render(&http, &app.base, &request).await?;
        assert_unavailable(response).await?;
    }
    let request = pdf_request(&source, 3, RenditionKind::Still, 1024)?;
    let base = app.base.clone();
    let shutdown = async {
        create_arrived.notified().await;
        app.stop().await
    };
    let (response, ()) = timeout(WITNESS_TIMEOUT, async {
        tokio::try_join!(post_render(&http, &base, &request), shutdown)
    })
    .await
    .context("shutdown finishes while the Engine still owes a create reply")??;
    assert_eq!(
        response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok()),
        Some("1"),
        "a draining renderer gives the same retry advice as capacity pressure"
    );
    read_problem(
        response,
        StatusCode::SERVICE_UNAVAILABLE,
        "render.busy",
        "Every sandbox is busy. Try again in a second.",
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn render_fails_to_connect_when_peer_stays_silent() -> Result<()> {
    // The backlog completes each TCP connection, and nothing answers the TLS handshake.
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = Url::parse(&format!("https://{}", listener.local_addr()?))?;
    let client = RendererClient::new(base, SIDECAR_KINDS.to_vec())?;
    let source = MockServer::start().await;
    let request = pdf_request(&source, 3, RenditionKind::Still, 1024)?;
    let answer = timeout(CONNECT_WITNESS, client.render(&request))
        .await
        .context("the client gives up on a peer that opens no connection")?;
    let error = answer.err().context("a silent peer renders nothing")?;
    assert!(
        matches!(&error, RenderError::Transport(cause) if cause.is_connect()),
        "{error:?}"
    );
    Ok(())
}

#[tokio::test]
async fn render_refuses_as_unavailable_when_docker_hangs() -> Result<()> {
    let engine = MockServer::start().await;
    mount_engine_ready(&engine).await;
    Mock::given(method("POST"))
        .and(path_regex("/containers/create$"))
        .respond_with(ResponseTemplate::new(201).set_delay(HANG_WITNESS * 2))
        .mount(&engine)
        .await;
    let source = MockServer::start().await;
    mount_source(&source, ResponseTemplate::new(200).set_body_string("pdf")).await;
    let app = TestSidecar::with_sandbox(SandboxConfig::builder().docker_host(engine.uri()).build())
        .await?;
    let http = Client::builder().timeout(HANG_WITNESS).build()?;
    let request = pdf_request(&source, 3, RenditionKind::Still, 1024)?;
    let response = post_render(&http, &app.base, &request).await?;
    assert_unavailable(response).await?;
    app.stop().await
}

#[tokio::test]
async fn render_refuses_source_over_its_limit_before_any_sandbox() -> Result<()> {
    let engine = MockServer::start().await;
    mount_engine_ready(&engine).await;
    let source = MockServer::start().await;
    let config = SidecarConfig::builder()
        .sandbox(SandboxConfig::builder().docker_host(engine.uri()).build())
        .limits(
            LimitsConfig::builder()
                .largest_source(SizeText::from("1MB"))
                .build(),
        )
        .build();
    let app = TestSidecar::configured(config).await?;
    let request = pdf_request(&source, 1_000_001, RenditionKind::Still, 1024)?;
    let response = post_render(&Client::new(), &app.base, &request).await?;
    // The engine would refuse a create and the source a read, so only the size check can answer this.
    assert_unrenderable(response, REASON_SOURCE_TOO_LARGE).await?;
    app.stop().await
}

async fn assert_unavailable(response: Response) -> Result<()> {
    assert_eq!(
        response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok()),
        Some("60"),
        "a renderer that is down asks for a minute"
    );
    read_problem(
        response,
        StatusCode::SERVICE_UNAVAILABLE,
        "render.unavailable",
        "The renderer can't start a sandbox. Try again in a minute.",
    )
    .await?;
    Ok(())
}

async fn mount_create_failures(engine: &MockServer) -> Arc<Notify> {
    Mock::given(method("POST"))
        .and(path_regex("/containers/create$"))
        .respond_with(ResponseTemplate::new(500).set_body_json(json!({"message": "create failed"})))
        .with_priority(1)
        .up_to_n_times(2)
        .mount(engine)
        .await;
    let create_arrived = Arc::new(Notify::new());
    let witness = Arc::clone(&create_arrived);
    Mock::given(method("POST"))
        .and(path_regex("/containers/create$"))
        .respond_with(move |_: &Request| {
            witness.notify_one();
            ResponseTemplate::new(201).set_delay(WITNESS_TIMEOUT * 2)
        })
        .with_priority(2)
        .mount(engine)
        .await;
    create_arrived
}

#[tokio::test]
async fn render_refuses_extra_source_bytes_after_converter_head() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let peer = Url::parse(&format!("http://{}", listener.local_addr()?))?;
    let exchange = Arc::new(Exchange {
        pdf: two_page_pdf()?,
        head_written: Notify::new(),
        release_suffix: Notify::new(),
    });
    let mut tasks = JoinSet::new();
    tasks.spawn(serve_peers(listener, Arc::clone(&exchange)));
    let app = TestSidecar::with_sandbox(
        SandboxConfig::builder()
            .image(RENDERER_IMAGE)
            .docker_host(peer.as_str())
            .build(),
    )
    .await?;
    let request = RenderRequest::builder()
        .attempt_id(Uuid::now_v7())
        .kind(PreviewKind::Pdf)
        .file_kind(FileKind::Pdf)
        .rendition_kind(RenditionKind::Still)
        .size(u64::try_from(exchange.pdf.len())?)
        .bound(1024_u64)
        .source(peer.join("/source")?)
        .grant("test-grant".to_owned())
        .build();
    let http = Client::builder().timeout(WITNESS_TIMEOUT).build()?;
    let base = app.base.clone();
    let response = post_render(&http, &base, &request);
    tokio::pin!(response);
    tokio::select! {
        biased;
        () = exchange.head_written.notified() => {}
        result = &mut response => bail!("renderer answered before the peer wrote a head: {}", result?.status()),
        result = tasks.join_next() => bail!("the configured peers stopped early: {result:?}"),
        () = sleep(WITNESS_TIMEOUT) => bail!("the Engine peer did not receive the declared source bytes"),
    }

    // Keep the chunked source open after the converter head to catch premature HTTP success.
    let early = timeout(OPEN_SOURCE_WINDOW, &mut response).await.ok();
    exchange.release_suffix.notify_one();
    let response = match early {
        Some(result) => result?,
        None => response.await?,
    };
    app.stop().await?;
    assert_eq!(
        response.status(),
        StatusCode::BAD_GATEWAY,
        "the source byte count takes precedence over a rendition head"
    );
    assert_source_failed(response).await
}

const WITNESS_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_WITNESS: Duration = Duration::from_secs(10);
// Past the job's 50 seconds, so the client's own limit never stands in for the answer.
const HANG_WITNESS: Duration = Duration::from_secs(60);
const OPEN_SOURCE_WINDOW: Duration = Duration::from_secs(2);
const HEAD_AND_BYTE: &[u8] = b"{\"length\":1,\"facts\":{}}\ny";

struct Exchange {
    pdf: Vec<u8>,
    head_written: Notify,
    release_suffix: Notify,
}

async fn serve_peers(listener: TcpListener, exchange: Arc<Exchange>) -> Result<()> {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (socket, _) = accepted?;
                connections.spawn(answer(socket, Arc::clone(&exchange)));
            }
            Some(result) = connections.join_next() => result??,
        }
    }
}

async fn answer(socket: TcpStream, exchange: Arc<Exchange>) -> Result<()> {
    let mut socket = BufReader::new(socket);
    let (method, path) = read_request(&mut socket).await?;
    let route = path.split('?').next().context("missing request path")?;
    let (status, body) = match (method.as_str(), route) {
        ("GET", "/source") => return send_source(socket.get_mut(), &exchange).await,
        ("POST", route) if route.ends_with("/attach") => {
            return attach(&mut socket, &exchange).await;
        }
        ("GET", route) if route.ends_with("/containers/json") => ("200 OK", "[]"),
        ("GET", route) if route.ends_with("/_ping") => ("200 OK", "OK"),
        ("GET", route) if route.contains("/images/") && route.ends_with("/json") => {
            ("200 OK", "{}")
        }
        ("POST", route) if route.ends_with("/containers/create") => {
            ("201 Created", r#"{"Id":"source-eof","Warnings":[]}"#)
        }
        ("POST", route) if route.ends_with("/start") => ("204 No Content", ""),
        ("POST", route) if route.ends_with("/wait") => ("200 OK", r#"{"StatusCode":0}"#),
        ("DELETE", route) if route.ends_with("/containers/source-eof") => ("204 No Content", ""),
        _ => bail!("unexpected route at configured peer: {method} {route}"),
    };
    socket
        .write_all(
            format!(
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await?;
    Ok(())
}

async fn read_request(socket: &mut BufReader<TcpStream>) -> Result<(String, String)> {
    let mut request = String::new();
    socket.read_line(&mut request).await?;
    let mut parts = request.split_whitespace();
    let method = parts.next().context("missing HTTP method")?.to_owned();
    let path = parts.next().context("missing HTTP path")?.to_owned();
    let mut length = 0;
    loop {
        request.clear();
        let count = socket.read_line(&mut request).await?;
        if count == 0 || request == "\r\n" {
            break;
        }
        if let Some((name, value)) = request.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>()?;
        }
    }
    socket.read_exact(&mut vec![0; length]).await?;
    Ok((method, path))
}

async fn send_source(socket: &mut TcpStream, exchange: &Exchange) -> Result<()> {
    socket
        .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n")
        .await?;
    socket
        .write_all(format!("{:x}\r\n", exchange.pdf.len()).as_bytes())
        .await?;
    socket.write_all(&exchange.pdf).await?;
    socket.write_all(b"\r\n").await?;
    exchange.release_suffix.notified().await;
    socket.write_all(b"1\r\nx\r\n0\r\n\r\n").await?;
    Ok(())
}

async fn attach(socket: &mut BufReader<TcpStream>, exchange: &Exchange) -> Result<()> {
    socket
        .write_all(
            b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: tcp\r\n\r\n",
        )
        .await?;
    let mut line = String::new();
    socket.read_line(&mut line).await?;
    let job: Value = serde_json::from_str(&line)?;
    let size = u64::try_from(exchange.pdf.len())?;
    assert_eq!(
        job["size"], size,
        "the converter reads the requested byte count"
    );
    let mut source = vec![0; exchange.pdf.len()];
    socket.read_exact(&mut source).await?;
    assert!(
        source == exchange.pdf,
        "the converter received the complete PDF prefix"
    );
    // Docker's attached stdout prefixes each frame with the channel and a big-endian size.
    let mut header = [1, 0, 0, 0, 0, 0, 0, 0];
    header[4..].copy_from_slice(&u32::try_from(HEAD_AND_BYTE.len())?.to_be_bytes());
    socket.write_all(&header).await?;
    socket.write_all(HEAD_AND_BYTE).await?;
    exchange.head_written.notify_one();
    io::copy(socket, &mut io::sink()).await?;
    Ok(())
}
