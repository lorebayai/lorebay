use std::cmp::Ordering;
use std::convert::Infallible;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use bytes::Bytes;
use futures_util::future::ready;
use futures_util::{StreamExt, stream};
use http_body::Frame;
use http_body_util::StreamBody;
use image::load_from_memory;
use lorebay_http::HttpLimits;
use lorebay_renderer::{
    Facts, FileKind, HiddenRun, PAGE_TEXT_PART, PageText, PreviewKind, PreviewRenderer,
    RenderError, RenderRequest, RenderStream, RendererClient, RenditionKind, SIDECAR_KINDS,
    read_pack,
};
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, RETRY_AFTER, TE, TRAILER};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, watch};
use tokio::task::yield_now;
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
    let page_text = assert_pages(&pages, facts, 1600)?;
    assert!(page_text.is_some(), "full-size pages include text");

    // A bound just below the pack with text drops the optional text before shrinking images.
    let no_text_bound = u64::try_from(pages.len())? - 1;
    let no_text_request = pdf_request(&source, size, RenditionKind::Pages, no_text_bound)?;
    let (no_text, facts) = collect_render(client.render(&no_text_request).await?).await?;
    assert!(
        u64::try_from(no_text.len())? <= no_text_bound,
        "the textless pages fit the tighter bound"
    );
    assert!(
        assert_pages(&no_text, facts, 1600)?.is_none(),
        "text is omitted before shrinking page images"
    );

    // Exclude the image-only full-size pack without depending on its encoder's exact byte count.
    let tight_bound = u64::try_from(no_text.len())? - 1;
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
async fn render_pdf_pages_give_each_page_text() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    let pdf = include_bytes!("../fixtures/cjk.pdf");
    let request = pdf_request(&source, pdf.len(), RenditionKind::Pages, PAGES_BOUND)?;
    mount_source(
        &source,
        ResponseTemplate::new(200).set_body_bytes(pdf.as_slice()),
    )
    .await;

    let (bytes, facts) = collect_render(client.render(&request).await?).await?;
    assert_eq!(facts.pages, Some(5));
    let parts = read_pack(&bytes)?;
    let text_part = parts
        .iter()
        .find(|part| part.name == PAGE_TEXT_PART)
        .context("pages pack includes the text part")?;
    let pages: Vec<PageText> = serde_json::from_slice(text_part.bytes)?;
    assert_eq!(pages.len(), 5);
    assert_eq!(pages[0].text.trim(), "炎");
    assert!(!pages[0].unread);
    assert_eq!(pages[1].text.trim(), "あいう");
    assert!(!pages[1].unread);
    assert_eq!(pages[2].text.trim(), "가각간");
    assert!(!pages[2].unread);
    assert!(pages[3].unread, "{:?}", pages[3]);
    assert!(!pages[3].visibility_verified);
    assert!(pages[3].text.contains("Page four"), "{:?}", pages[3]);
    assert!(pages[3].hidden_runs.is_empty(), "{:?}", pages[3]);
    assert_eq!(pages[4].text.trim(), "Clean page");
    assert!(!pages[4].unread);
    assert!(pages[4].visibility_verified, "{:?}", pages[4]);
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
    let client = RendererClient::new(base, vec![PreviewKind::Office, PreviewKind::Pdf])?;
    let app = Router::new().route(
        RENDERS_PATH,
        post(|Json(request): Json<RenderRequest>| async move {
            if request.rendition_kind == RenditionKind::Extract {
                cut_extract_response()
            } else {
                array_facts_response()
            }
        }),
    );
    let (stopped, shutdown) = watch::channel(false);
    let server = tokio::spawn(lorebay_http::serve(
        listener,
        app,
        shutdown,
        HttpLimits::default().accept_retry,
        lorebay_http::ConnectionLimits::default(),
    ));
    assert_incomplete_render(client.render(&request).await?).await;

    // An extract needs no trailer, so a body cut by an error must still fail rather than end as complete.
    let mut extract = request;
    extract.kind = PreviewKind::Office;
    extract.file_kind = FileKind::Document;
    extract.rendition_kind = RenditionKind::Extract;
    assert_incomplete_render(client.render(&extract).await?).await;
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

fn cut_extract_response() -> Response {
    let data = Ok(Frame::data(Bytes::from_static(INCOMPLETE_RENDITION)));
    // Yielding once lets the server flush the data before the error aborts the response.
    let cut = async {
        yield_now().await;
        Err(io::Error::other("the sandbox stopped mid-answer"))
    };
    let frames = stream::once(ready(data)).chain(stream::once(cut));
    let headers = [(CONTENT_TYPE, "application/json")];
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
        "an answer missing its facts, or cut short, fails as incomplete"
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

fn assert_pages(bytes: &[u8], facts: Facts, view_side: u32) -> Result<Option<Vec<PageText>>> {
    assert_eq!(
        facts,
        Facts {
            pages: Some(2),
            ..Facts::default()
        },
        "page packs describe the document's page count"
    );
    let parts = read_pack(bytes)?;
    let (images, optional): (Vec<_>, Vec<_>) =
        parts.iter().partition(|part| part.name != PAGE_TEXT_PART);
    let names: Vec<_> = images.iter().map(|part| part.name.as_str()).collect();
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
    for (part, (side, orientation)) in images.iter().zip(expected) {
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
    match optional.as_slice() {
        [] => Ok(None),
        [text] => {
            assert_eq!(text.media_type, "application/json");
            Ok(Some(serde_json::from_slice(text.bytes)?))
        }
        _ => bail!("expected at most one text part"),
    }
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
        responses["200"]["content"]["application/json"]["schema"],
        json!({"$ref": "#/components/schemas/Extract"}),
        "the same response advertises an extract's JSON"
    );
    let extract = &openapi["components"]["schemas"]["Extract"];
    assert!(
        extract.is_object(),
        "the document defines the extract's schema it refers to"
    );
    let required = extract["required"]
        .as_array()
        .context("the extract's schema lists its required fields")?;
    assert!(
        ["text_sha256", "places"]
            .iter()
            .all(|field| required.contains(&json!(field))),
        "an extract always carries its hash and its places, null or not"
    );
    assert_eq!(
        responses["500"]["description"], "server.internal",
        "the schema advertises renderer infrastructure failures"
    );
    Ok(())
}

async fn assert_invalid_fields_refused(base: &Url, request: RenderRequest) -> Result<()> {
    let mut invalid = request.clone();
    invalid.size = 40_000_001;
    invalid.text_sha256 = Some(UPPERCASE_SHA256.to_owned());
    invalid.extension = Some(String::new());
    invalid.kind = PreviewKind::Archive;
    assert_eq!(
        refused_fields(base, &invalid, SEVERAL_FIELDS).await?,
        ["text_sha256", "extension", "rendition_kind"],
        "callers can correct every invalid field at once, a hash in lowercase hex among them"
    );

    let mut text = request.clone();
    text.kind = PreviewKind::Office;
    text.file_kind = FileKind::Document;
    text.rendition_kind = RenditionKind::Text;
    text.hidden_runs = vec![HiddenRun::builder().start(0_u64).end(1_u64).build()];
    assert_eq!(
        refused_fields(base, &text, RUNS_WITHOUT_HASH).await?,
        ["text_sha256"],
        "a text render's hidden runs need the hash of the extract they came from"
    );

    text.hidden_runs = vec![HiddenRun::builder().start(1_u64).end(1_u64).build()];
    assert_eq!(
        refused_fields(base, &text, SEVERAL_FIELDS).await?,
        ["hidden_runs", "text_sha256"],
        "a text render's invalid runs still need their hash, so callers can correct both at once"
    );

    let mut extract = request;
    extract.kind = PreviewKind::Office;
    extract.file_kind = FileKind::Document;
    extract.rendition_kind = RenditionKind::Extract;
    extract.hidden_runs = vec![HiddenRun::builder().start(0_u64).end(1_u64).build()];
    assert_eq!(
        refused_fields(base, &extract, EXTRACT_RUNS).await?,
        ["hidden_runs"],
        "an extract takes no hidden runs, so it is not asked for their hash"
    );

    extract.hidden_runs = vec![HiddenRun::builder().start(1_u64).end(1_u64).build()];
    extract.text_sha256 = Some(LOWERCASE_SHA256.to_owned());
    assert_eq!(
        refused_fields(base, &extract, INVALID_RUNS).await?,
        ["hidden_runs"],
        "an extract's invalid runs name the field once"
    );

    extract.hidden_runs = Vec::new();
    extract.text_sha256 = LOWERCASE_SHA256.get(1..).map(str::to_owned);
    assert_eq!(
        refused_fields(base, &extract, MALFORMED_HASH).await?,
        ["text_sha256"],
        "a hash has all 64 hex digits"
    );

    extract.text_sha256 = Some(LOWERCASE_SHA256.to_owned());
    extract.size = EXTRACT_SOURCE_LIMIT + 1;
    let response = post_render(&Client::new(), base, &extract).await?;
    assert_unrenderable(response, "source_too_large").await?;

    extract.size = EXTRACT_SOURCE_LIMIT;
    // The source serves the PDF's bytes, not 100,000,000 of them, so a request that passes validation stops there.
    let response = post_render(&Client::new(), base, &extract).await?;
    assert_source_failed(response).await
}

/// Posts `request` and answers the fields its validation refusal names.
async fn refused_fields(base: &Url, request: &RenderRequest, detail: &str) -> Result<Vec<String>> {
    let response = post_render(&Client::new(), base, request).await?;
    let problem = read_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
        detail,
    )
    .await?;
    Ok(problem["errors"]
        .as_array()
        .context("validation lists its fields")?
        .iter()
        .filter_map(|error| error["field"].as_str().map(str::to_owned))
        .collect())
}

const ARRAY_FACTS: &str = "W10";
const EXTRACT_RUNS: &str = "An extract takes no hidden runs.";
const EXTRACT_SOURCE_LIMIT: u64 = 100_000_000;
const FACTS_TRAILER: &str = "lorebay-facts";
const INCOMPLETE_RENDITION: &[u8] = b"rendition bytes before facts";
const INVALID_RUNS: &str = "Use at most 10,000 hidden runs, each starting before it ends.";
const LOWERCASE_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const MALFORMED_HASH: &str = "Use the extract's text_sha256: 64 lowercase hex digits.";
const PAGES_BOUND: u64 = 100_000_000;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const RUNS_WITHOUT_HASH: &str = "Send the extract's text_sha256 with its hidden runs.";
const SEVERAL_FIELDS: &str = "Some values in this call aren't valid.";
const SOURCE_WITNESS_TIMEOUT: Duration = Duration::from_secs(10);
const STILL_BOUND: u64 = 4_000_000;
const UPPERCASE_SHA256: &str = "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855";
