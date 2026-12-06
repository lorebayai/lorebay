use std::cmp::Ordering;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use axum::Router;
use axum::body::Body;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use bytes::Bytes;
use futures_util::{StreamExt, stream};
use http_body::Frame;
use http_body_util::StreamBody;
use image::load_from_memory;
use lorebay_renderer::{
    Facts, PreviewKind, PreviewRenderer, RenderError, RenderRequest, RenderStream, RendererClient,
    RenditionKind, SIDECAR_KINDS, read_pack,
};
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, RETRY_AFTER, TE, TRAILER};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, watch};
use tokio::time::timeout;
use url::Url;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::fixtures::{LOCKED_PDF, two_page_pdf};
use crate::helpers::{
    RENDERER_IMAGE, RENDERS_PATH, TEST_CONCURRENCY, TestSidecar, assert_source_failed,
    assert_unrenderable, collect_render, mount_source, pdf_request, post_render, read_problem,
};

#[tokio::test]
async fn render_pdf_streams_a_still_with_its_facts() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    let pdf = two_page_pdf()?;
    let size = pdf.len();
    mount_source(&source, ResponseTemplate::new(200).set_body_bytes(pdf)).await;
    let still_request = pdf_request(&source, size, RenditionKind::Still, STILL_BOUND)?;

    let ungranted = Client::new()
        .get(still_request.source.clone())
        .send()
        .await?;
    assert_eq!(
        ungranted.status(),
        StatusCode::FORBIDDEN,
        "the source requires a grant"
    );
    assert_eq!(
        client.kinds(),
        SIDECAR_KINDS,
        "callers discover the kinds the image offers"
    );
    assert_pack_schema(&app.base).await?;
    assert_invalid_fields_refused(&app.base, still_request.clone()).await?;
    let (still, facts) = collect_render(client.render(&still_request).await?).await?;
    assert!(
        u64::try_from(still.len())? <= STILL_BOUND,
        "the still fits the caller's bound"
    );
    assert_still(&still, facts)?;

    let pages_request = pdf_request(&source, size, RenditionKind::Pages, PAGES_BOUND)?;
    let (pages, facts) = collect_render(client.render(&pages_request).await?).await?;
    assert!(
        u64::try_from(pages.len())? <= PAGES_BOUND,
        "the full-size pages fit the caller's bound"
    );
    assert_pages(&pages, facts, 1600)?;

    // Exclude the full-size pack without depending on its encoder's exact byte count.
    let tight_bound = u64::try_from(pages.len())? - 1;
    let smaller_request = pdf_request(&source, size, RenditionKind::Pages, tight_bound)?;
    let (smaller, facts) = collect_render(client.render(&smaller_request).await?).await?;
    assert!(
        u64::try_from(smaller.len())? <= tight_bound,
        "the resized pages fit the tighter bound"
    );
    assert_pages(&smaller, facts, 1000)?;
    app.stop().await
}

#[tokio::test]
async fn render_refuses_when_grant_is_rejected() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let source = MockServer::start().await;
    let pdf = two_page_pdf()?;
    let mut request = pdf_request(&source, pdf.len(), RenditionKind::Still, STILL_BOUND)?;
    request.grant = "refused-grant".to_owned().into();
    mount_source(&source, ResponseTemplate::new(200).set_body_bytes(pdf)).await;

    let denied = post_render(&Client::new(), &app.base, &request).await?;
    assert_source_failed(denied).await?;
    assert!(
        matches!(
            app.client()?.render(&request).await,
            Err(RenderError::SourceFailed)
        ),
        "the client preserves the source refusal classification"
    );
    app.stop().await
}

#[tokio::test]
async fn render_refuses_locked_pdf() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let source = MockServer::start().await;
    let request = pdf_request(&source, LOCKED_PDF.len(), RenditionKind::Still, STILL_BOUND)?;
    mount_source(
        &source,
        ResponseTemplate::new(200).set_body_bytes(LOCKED_PDF),
    )
    .await;

    let denied = post_render(&Client::new(), &app.base, &request).await?;
    assert_unrenderable(denied, "password_protected").await?;
    app.stop().await
}

#[tokio::test]
async fn render_refuses_pages_beyond_bound() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let source = MockServer::start().await;
    let pdf = two_page_pdf()?;
    // A positive bound smaller than the pack's header also excludes the fallback.
    let request = pdf_request(&source, pdf.len(), RenditionKind::Pages, 1)?;
    mount_source(&source, ResponseTemplate::new(200).set_body_bytes(pdf)).await;

    let denied = post_render(&Client::new(), &app.base, &request).await?;
    assert_unrenderable(denied, "failed").await?;
    app.stop().await
}

#[tokio::test]
async fn render_answers_busy_when_full() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, 1).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    let pdf = two_page_pdf()?;
    let size = pdf.len();
    let source_reached = Arc::new(Notify::new());
    let signal = Arc::clone(&source_reached);
    let delayed = ResponseTemplate::new(200)
        .set_body_bytes(pdf)
        .set_delay(Duration::from_secs(5));
    mount_source(&source, move |_: &Request| {
        signal.notify_one();
        delayed.clone()
    })
    .await;
    let held = pdf_request(&source, size, RenditionKind::Still, STILL_BOUND)?;
    let second = pdf_request(&source, size, RenditionKind::Still, STILL_BOUND)?;
    let raw = pdf_request(&source, size, RenditionKind::Still, STILL_BOUND)?;

    let first = async { collect_render(client.render(&held).await?).await };
    let refusals = async {
        timeout(SOURCE_WITNESS_TIMEOUT, source_reached.notified())
            .await
            .context("the admitted render reached its source")?;
        assert!(
            matches!(client.render(&second).await, Err(RenderError::Busy)),
            "the client exposes exhausted capacity"
        );
        assert_busy_response(&app.base, &raw).await
    };
    tokio::pin!(first);
    tokio::select! {
        first_result = &mut first => {
            first_result?;
            bail!("the admitted render ended before the capacity refusals");
        }
        result = refusals => result?,
    }
    let (still, facts) = first.await?;
    assert_still(&still, facts)?;
    app.stop().await
}

#[tokio::test]
async fn render_fails_when_response_ends_without_facts() -> Result<()> {
    let peer = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(RENDERS_PATH))
        .and(header(TE.as_str(), "trailers"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(INCOMPLETE_RENDITION)
                .insert_header(CONTENT_TYPE.as_str(), "application/octet-stream")
                .insert_header(TRAILER.as_str(), "lorebay-facts"),
        )
        .expect(1)
        .mount(&peer)
        .await;
    let client = RendererClient::new(Url::parse(&peer.uri())?, vec![PreviewKind::Pdf])?;
    let request = pdf_request(
        &peer,
        two_page_pdf()?.len(),
        RenditionKind::Still,
        STILL_BOUND,
    )?;

    assert_incomplete_render(client.render(&request).await?).await;

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = Url::parse(&format!("http://{}", listener.local_addr()?))?;
    let client = RendererClient::new(base, vec![PreviewKind::Pdf])?;
    let app = Router::new().route(RENDERS_PATH, post(|| async { array_facts_response() }));
    let (stopped, shutdown) = watch::channel(false);
    let server = tokio::spawn(lorebay_http::serve(listener, app, shutdown));
    assert_incomplete_render(client.render(&request).await?).await;
    stopped.send_replace(true);
    server.await?
}

fn array_facts_response() -> Response {
    let mut facts = HeaderMap::new();
    facts.insert(FACTS_TRAILER, HeaderValue::from_static(ARRAY_FACTS));
    let frames = stream::iter([
        Ok::<_, Infallible>(Frame::data(Bytes::from_static(INCOMPLETE_RENDITION))),
        Ok(Frame::trailers(facts)),
    ]);
    let headers = [
        (CONTENT_TYPE, "application/octet-stream"),
        (TRAILER, FACTS_TRAILER),
    ];
    (headers, Body::new(StreamBody::new(frames))).into_response()
}

async fn assert_incomplete_render(mut render: RenderStream) {
    let mut received = Vec::new();
    let ending = loop {
        match render.bytes.next().await {
            Some(Ok(chunk)) => received.extend_from_slice(&chunk),
            other => break other,
        }
    };
    assert_eq!(
        received, INCOMPLETE_RENDITION,
        "the successful HTTP status permits streaming the bytes"
    );
    assert!(
        matches!(ending, Some(Err(RenderError::Unrenderable { reason })) if reason == "failed"),
        "the rendition is incomplete without a facts object"
    );
    assert!(
        render.bytes.next().await.is_none(),
        "the failure ends the stream"
    );
    assert!(
        render.facts.await.is_err(),
        "a failed stream produces no facts"
    );
}

fn assert_still(bytes: &[u8], facts: Facts) -> Result<()> {
    let parts = read_pack(bytes)?;
    let names: Vec<_> = parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(names, ["240", "480", "960"], "callers choose a tile size");
    for (part, width) in parts.iter().zip([240, 480, 960]) {
        assert_eq!(
            part.media_type, "image/png",
            "tiles declare the format they serve"
        );
        assert!(
            part.bytes.starts_with(PNG_SIGNATURE),
            "tile bytes carry a PNG header"
        );
        let tile = load_from_memory(part.bytes)?;
        assert_eq!(
            tile.width(),
            width,
            "each tile decodes at its advertised width"
        );
        assert!(
            tile.height() > tile.width(),
            "stills use the document's portrait first page"
        );
        if width == 960 {
            assert_eq!(
                facts,
                Facts {
                    width: Some(tile.width()),
                    height: Some(tile.height()),
                    pages: Some(2),
                    ..Facts::default()
                },
                "facts describe the first page's largest tile and the document's page count"
            );
            let tile = tile.to_rgba8();
            let background = tile.get_pixel(tile.width() / 2, tile.height() / 2);
            assert!(
                background[3] == u8::MAX && background.0[..3].iter().all(|channel| *channel > 224),
                "the unmarked page center has an opaque, light background"
            );
            assert!(
                tile.pixels()
                    .any(|pixel| pixel[3] > 0 && pixel.0[..3].iter().all(|channel| *channel < 64)),
                "the first page's dark lettering is visible"
            );
        }
    }
    Ok(())
}

fn assert_pages(bytes: &[u8], facts: Facts, view_side: u32) -> Result<()> {
    assert_eq!(
        facts,
        Facts {
            pages: Some(2),
            ..Facts::default()
        },
        "page packs describe the document's page count"
    );
    let parts = read_pack(bytes)?;
    let names: Vec<_> = parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(
        names,
        ["1", "1/strip", "2", "2/strip"],
        "each page has a view and a strip image"
    );
    let expected = [
        (view_side, Ordering::Less),
        (160, Ordering::Less),
        (view_side, Ordering::Greater),
        (160, Ordering::Greater),
    ];
    for (part, (side, orientation)) in parts.iter().zip(expected) {
        let image = load_from_memory(part.bytes)?;
        assert_eq!(
            image.width().max(image.height()),
            side,
            "views and strip images use their intended long sides"
        );
        assert_eq!(
            image.width().cmp(&image.height()),
            orientation,
            "each image follows its source page's orientation"
        );
    }
    Ok(())
}

async fn assert_busy_response(base: &Url, request: &RenderRequest) -> Result<()> {
    let response = post_render(&Client::new(), base, request).await?;
    assert_eq!(
        response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok()),
        Some("1"),
        "callers retry after one second"
    );
    let problem = read_problem(
        response,
        StatusCode::SERVICE_UNAVAILABLE,
        "render.busy",
        "Every sandbox is busy. Try again in a second.",
    )
    .await?;
    assert_eq!(
        problem["title"], "Every sandbox is busy",
        "the retry advice belongs in the problem detail"
    );
    Ok(())
}

async fn assert_pack_schema(base: &Url) -> Result<()> {
    let openapi: Value = Client::new()
        .get(base.join("/openapi.json")?)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let responses = &openapi["paths"][RENDERS_PATH]["post"]["responses"];
    let schema = &responses["200"]["content"]["application/octet-stream"]["schema"];
    assert_eq!(
        schema,
        &json!({"type": "string", "format": "binary"}),
        "the advertised media type carries opaque pack bytes"
    );
    assert_eq!(
        responses["500"]["description"], "server.internal",
        "the schema advertises renderer infrastructure failures"
    );
    Ok(())
}

async fn assert_invalid_fields_refused(base: &Url, mut request: RenderRequest) -> Result<()> {
    request.size = 40_000_001;
    request.extension = Some(String::new());
    request.kind = PreviewKind::Archive;
    let response = post_render(&Client::new(), base, &request).await?;
    let problem = read_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
        "Some values in this call aren't valid.",
    )
    .await?;
    let fields: Vec<&str> = problem["errors"]
        .as_array()
        .context("validation lists its fields")?
        .iter()
        .filter_map(|error| error["field"].as_str())
        .collect();
    assert_eq!(
        fields,
        ["size", "extension", "rendition_kind"],
        "callers can correct every invalid field at once"
    );
    Ok(())
}

const ARRAY_FACTS: &str = "W10";
const FACTS_TRAILER: &str = "lorebay-facts";
const INCOMPLETE_RENDITION: &[u8] = b"rendition bytes before facts";
const PAGES_BOUND: u64 = 100_000_000;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const SOURCE_WITNESS_TIMEOUT: Duration = Duration::from_secs(10);
const STILL_BOUND: u64 = 4_000_000;
