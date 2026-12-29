use anyhow::{Context, Result};
use image::{Rgb, load_from_memory};
use lorebay_config::DurationText;
use lorebay_renderer::{
    Facts, FileKind, LimitsConfig, PreviewKind, RenditionKind, SIDECAR_KINDS, SidecarConfig,
    read_pack,
};
use reqwest::Client;
use wiremock::MockServer;

use crate::helpers::{
    RENDERER_IMAGE, TEST_CONCURRENCY, Target, TestSidecar, assert_unrenderable, pack_part,
    post_render, render_request, render_target, serve_source,
};

#[tokio::test]
async fn render_page_makes_still_and_scriptless() -> Result<()> {
    assert!(
        SIDECAR_KINDS.contains(&PreviewKind::Page),
        "the image offers page renditions"
    );
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    serve_source(&source, HELLO_ROUTE, HELLO_PAGE.to_vec()).await;

    let still = page_target(HELLO_ROUTE, RenditionKind::Still);
    let (pack, facts) = render_target(&client, &source, still, HELLO_PAGE.len()).await?;
    assert_page_still(&pack)?;
    assert_eq!(
        facts,
        Facts::builder().width(960_u32).height(600_u32).build(),
        "the facts give the largest still's size: the 1,280 × 800 window, 960 px wide"
    );

    let scriptless = page_target(HELLO_ROUTE, RenditionKind::Scriptless);
    let (pack, _) = render_target(&client, &source, scriptless, HELLO_PAGE.len()).await?;
    let (_, html) = pack_part(&pack, SCRIPTLESS_PART)?;
    assert!(
        String::from_utf8(html)?.contains(HELLO_HEADING),
        "the scriptless copy keeps the page's content"
    );
    app.stop().await
}

#[tokio::test]
async fn render_page_strips_active_content_from_scriptless() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    serve_source(&source, HOSTILE_ROUTE, HOSTILE_PAGE.to_vec()).await;
    let target = page_target(HOSTILE_ROUTE, RenditionKind::Scriptless);

    let (pack, facts) = render_target(&client, &source, target, HOSTILE_PAGE.len()).await?;

    let names: Vec<_> = read_pack(&pack)?
        .into_iter()
        .map(|part| part.name)
        .collect();
    assert_eq!(
        names,
        [SCRIPTLESS_PART],
        "a scriptless copy is one part named after its kind"
    );
    let (media_type, bytes) = pack_part(&pack, SCRIPTLESS_PART)?;
    assert_eq!(
        media_type, HTML_UTF8,
        "the copy is HTML in UTF-8, whatever the source's encoding"
    );
    let html = String::from_utf8(bytes)?;
    for (kept, rationale) in KEPT {
        assert!(html.contains(kept), "{rationale}");
    }
    let lowered = html.to_lowercase();
    for (dropped, rationale) in DROPPED {
        assert!(!lowered.contains(dropped), "{rationale}");
    }
    assert_eq!(facts, Facts::default(), "a scriptless copy has no facts");
    app.stop().await
}

#[tokio::test]
async fn render_page_refuses_script_that_outlasts_page_time() -> Result<()> {
    let limits = LimitsConfig::builder().page_time(DurationText::from("1s"));
    let config = SidecarConfig::builder()
        .sandbox(TestSidecar::sandbox(RENDERER_IMAGE, TEST_CONCURRENCY).await?)
        .limits(limits.build())
        .build();
    let app = TestSidecar::configured(config).await?;
    let source = MockServer::start().await;
    serve_source(&source, BUSY_ROUTE, BUSY_PAGE.to_vec()).await;
    let target = page_target(BUSY_ROUTE, RenditionKind::Still);
    let bound = target.rendition_kind.bound_limit();
    let request = render_request(&source, target, BUSY_PAGE.len(), bound)?;

    let response = post_render(&Client::new(), &app.base, &request).await?;

    assert_unrenderable(response, "failed").await?;
    app.stop().await
}

fn page_target(route: &'static str, rendition_kind: RenditionKind) -> Target {
    Target::builder()
        .route(route)
        .kind(PreviewKind::Page)
        .file_kind(FileKind::Page)
        .rendition_kind(rendition_kind)
        .build()
}

/// Asserts the still's three PNG parts, each the whole window at its width over the page's own background.
fn assert_page_still(pack: &[u8]) -> Result<()> {
    let parts = read_pack(pack)?;
    let names: Vec<_> = parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(names, STILL_PARTS, "callers choose a still size");
    for (part, size) in parts.iter().zip(STILL_SIZES) {
        assert_eq!(
            part.media_type, PNG,
            "a page's still is a PNG, which keeps text and flat color sharp"
        );
        let image = load_from_memory(part.bytes)?.to_rgb8();
        assert_eq!(
            image.dimensions(),
            size,
            "each still shows the whole 1,280 × 800 window at its advertised width"
        );
        let corner = image
            .get_pixel_checked(0, size.1.saturating_sub(1))
            .context("each still has a bottom-left corner")?;
        assert_eq!(
            corner, &PAGE_BACKGROUND,
            "the still shows the page itself, not an error page or a blank window"
        );
    }
    Ok(())
}

// The script ends, so a converter that let it run past `page_time` would still give its screenshot.
const BUSY_PAGE: &[u8] =
    b"<!doctype html><script>const end = Date.now() + 3000; while (Date.now() < end) {}</script>";
const BUSY_ROUTE: &str = "/render-sources/busy-page";
const DROPPED: [(&str, &str); 8] = [
    ("<script", "no script runs, inline or external"),
    ("<link", "no link loads a stylesheet or any other resource"),
    ("<base", "no base element moves the page's links elsewhere"),
    ("http-equiv", "no meta refresh navigates away"),
    ("<noscript", "no noscript element is left to show or hide"),
    ("srcdoc", "no frame gets a document of its own"),
    ("target=", "no link opens outside the copy's frame"),
    ("ping=", "no link pings a tracker when followed"),
];
const HELLO_HEADING: &str = "<h1 style=\"color:#fff\">Hello page</h1>";
const HELLO_PAGE: &[u8] =
    b"<!doctype html><body style=\"background:#123\"><h1 style=\"color:#fff\">Hello page</h1>";
const HELLO_ROUTE: &str = "/render-sources/hello-page";
const HOSTILE_PAGE: &[u8] = b"<!DOCTYPE html><html><head>\
    <meta charset=\"windows-1252\">\
    <meta http-equiv=\"refresh\" content=\"0;url=http://203.0.113.9/\">\
    <base href=\"http://203.0.113.9/\">\
    <link rel=stylesheet href=\"http://203.0.113.9/s.css\">\
    <script>document.title = 'ran'</script>\
    <script src=\"http://203.0.113.9/s.js\"></script>\
    </head><body>\
    <noscript><script>a()</script><link rel=stylesheet href=//e><p>Shown without scripts</p></noscript>\
    <iframe srcdoc=\"<script>a()</script>\"></iframe>\
    <a href=\"http://203.0.113.9/\" target=\"_blank\" ping=\"http://203.0.113.9/ping\">Away</a>\
    <template><script></script><p>Inert</p></template>\
    <p>Caf\xe9</p></body></html>";
const HOSTILE_ROUTE: &str = "/render-sources/hostile-page";
const HTML_UTF8: &str = "text/html; charset=utf-8";
const KEPT: [(&str, &str); 4] = [
    (
        "\u{e9}",
        "the copy reads a windows-1252 page's bytes as the characters they encode",
    ),
    (
        "<p>Shown without scripts</p>",
        "noscript content shows in its place, as in a browser without scripts",
    ),
    (
        "<template><p>Inert</p></template>",
        "template contents stay, cleaned, where a browser parses them back into the template",
    ),
    (
        "<meta charset=\"utf-8\">",
        "the copy's own label names the encoding it is written in",
    ),
];
// `#123`, the background of the hello and reaching pages.
const PAGE_BACKGROUND: Rgb<u8> = Rgb([0x11, 0x22, 0x33]);
const PNG: &str = "image/png";
const SCRIPTLESS_PART: &str = "scriptless";
const STILL_PARTS: [&str; 3] = ["240", "480", "960"];
const STILL_SIZES: [(u32, u32); 3] = [(240, 150), (480, 300), (960, 600)];
