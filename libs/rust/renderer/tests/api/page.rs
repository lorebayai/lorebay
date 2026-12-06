use std::time::Duration;

use anyhow::{Context, Result, bail};
use bytes::BytesMut;
use image::{Rgb, load_from_memory};
use lorebay_renderer::{Facts, FileKind, PreviewKind, RenditionKind, SIDECAR_KINDS, read_pack};
use reqwest::Client;
use tokio::time::{Instant, sleep};
use wiremock::MockServer;

use crate::helpers::{
    RENDERER_IMAGE, RunningFixture, TEST_CONCURRENCY, Target, TestSidecar, assert_unrenderable,
    image_output_on, pack_part, post_render, render_request, render_target, serve_source,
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
async fn render_page_reaches_no_network() -> Result<()> {
    let witness = RunningFixture::start(BRIDGE_NETWORK, &witness_script()).await?;
    let reached = reach_witness(&witness).await;
    // The witness goes before any assertion can panic, so a failing run leaves no container behind.
    witness.remove().await?;
    let (pack, sandboxed, controlled) = reached?;

    assert_page_still(&pack)?;
    assert!(
        sandboxed.is_empty(),
        "a page rendered in its sandbox reaches no network"
    );
    assert!(
        !controlled.is_empty(),
        "the same page on a network reaches the witness, so the sandbox's silence is its own"
    );
    Ok(())
}

#[tokio::test]
async fn render_page_fails_still_when_script_never_yields() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let source = MockServer::start().await;
    serve_source(&source, BUSY_ROUTE, BUSY_PAGE.to_vec()).await;
    let still = page_target(BUSY_ROUTE, RenditionKind::Still);
    let request = render_request(
        &source,
        still,
        BUSY_PAGE.len(),
        still.rendition_kind.bound_limit(),
    )?;

    let began = Instant::now();
    let response = post_render(&Client::new(), &app.base, &request).await?;
    let elapsed = began.elapsed();

    assert_unrenderable(response, "failed").await?;
    assert!(
        (CHROMIUM_LIMIT..CALL_LIMIT).contains(&elapsed),
        "Chromium's 15-second limit, not an early error, ends the job, and the call ends within 30 seconds"
    );
    app.stop().await
}

/// Renders the reaching page's still in its sandbox, then runs the control on the bridge network; answers the still and
/// the witness's record after each.
async fn reach_witness(witness: &RunningFixture) -> Result<(BytesMut, Vec<u8>, Vec<u8>)> {
    wait_until_listening(witness).await?;
    let origin = format!(
        "http://{}:{WITNESS_PORT}",
        witness.address(BRIDGE_NETWORK).await?
    );
    let page = reaching_page(&origin);
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    serve_source(&source, REACHING_ROUTE, page.clone().into_bytes()).await;

    let still = page_target(REACHING_ROUTE, RenditionKind::Still);
    let (pack, _) = render_target(&client, &source, still, page.len()).await?;
    let (sandboxed, _) = witness.output().await?;

    let control = format!("cat > page.html && timeout 20 {CHROMIUM_COMMAND} >/dev/null 2>&1; true");
    image_output_on(BRIDGE_NETWORK, &control, page.as_bytes()).await?;
    let (controlled, _) = witness.output().await?;
    app.stop().await?;
    Ok((pack, sandboxed, controlled))
}

async fn wait_until_listening(witness: &RunningFixture) -> Result<()> {
    let began = Instant::now();
    while began.elapsed() < WITNESS_START_LIMIT {
        let (_, stderr) = witness.output().await?;
        if stderr.starts_with(WITNESS_LISTENING.as_bytes()) {
            return Ok(());
        }
        sleep(WITNESS_POLL).await;
    }
    bail!("the witness did not start listening")
}

fn witness_script() -> String {
    format!(
        "exec perl -MIO::Socket::INET -e '{WITNESS_PROGRAM}' {WITNESS_PORT} {WITNESS_LISTENING}"
    )
}

fn page_target(route: &'static str, rendition_kind: RenditionKind) -> Target {
    Target::builder()
        .route(route)
        .kind(PreviewKind::Page)
        .file_kind(FileKind::Page)
        .rendition_kind(rendition_kind)
        .build()
}

/// A page on the hello page's background that asks `origin` for something in each way a page can load: an image, a
/// stylesheet, a script, a fetch and a frame.
fn reaching_page(origin: &str) -> String {
    format!(
        "<!doctype html><body style=\"background:#123\">\
         <img src=\"{origin}/img\"><link rel=stylesheet href=\"{origin}/css\">\
         <script src=\"{origin}/js\"></script><script>fetch(\"{origin}/fetch\")</script>\
         <iframe src=\"{origin}/frame\"></iframe><h1>Reaching</h1>"
    )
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

// Docker's default network, which a sandbox whose isolation broke would join; the witness and the control sit on it
// too, so every attempt stays container to container, whatever a firewall does between containers and the host.
const BRIDGE_NETWORK: &str = "bridge";
const BUSY_PAGE: &[u8] = b"<!doctype html><h1>Busy</h1><script>while(true){}</script>";
const BUSY_ROUTE: &str = "/render-sources/busy-page";
// The longest a call may hold a sandbox for a page whose script never yields.
const CALL_LIMIT: Duration = Duration::from_secs(30);
// The converter's command, which the library keeps to itself.
const CHROMIUM_COMMAND: &str = "/usr/lib/chromium/chromium-headless-shell --headless --no-sandbox \
    --no-zygote --disable-gpu --disable-dev-shm-usage --disable-crash-reporter --disable-breakpad --no-first-run \
    --mute-audio --hide-scrollbars --user-data-dir=/scratch/chromium --window-size=1280,800 --timeout=5000 \
    --screenshot=/scratch/page.png file:///scratch/page.html";
// The converter's limit on Chromium, which the library keeps to itself.
const CHROMIUM_LIMIT: Duration = Duration::from_secs(15);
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
const REACHING_ROUTE: &str = "/render-sources/reaching-page";
const SCRIPTLESS_PART: &str = "scriptless";
const STILL_PARTS: [&str; 3] = ["240", "480", "960"];
const STILL_SIZES: [(u32, u32); 3] = [(240, 150), (480, 300), (960, 600)];
const WITNESS_LISTENING: &str = "listening";
const WITNESS_POLL: Duration = Duration::from_millis(100);
const WITNESS_PORT: u16 = 8080;
// Records each connection's peer on stdout, then answers its request in a child, so an idle connection holds up no
// other and the control's page finishes loading.
const WITNESS_PROGRAM: &str = r#"
my ($port, $listening) = @ARGV;
$| = 1;
$SIG{CHLD} = "IGNORE";
my $server = IO::Socket::INET->new(LocalPort => $port, Listen => 64, ReuseAddr => 1) or die "listen: $!";
print STDERR "$listening\n";
while (my $client = $server->accept) {
    print $client->peerhost, "\n";
    next if fork;
    while (my $line = <$client>) { last if $line =~ /^\r?\n$/ }
    print $client "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    exit;
}
"#;
// A witness that never listens fails the scenario, since a refused connection would hide a sandbox's reach.
const WITNESS_START_LIMIT: Duration = Duration::from_secs(10);
