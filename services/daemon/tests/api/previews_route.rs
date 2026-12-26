use std::io::{Cursor, Error};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::BoxFuture;
use image::codecs::png::PngDecoder;
use image::metadata::LoopCount;
use image::{AnimationDecoder, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use lorebay_config::SectionSources;
use lorebay_http::readiness;
use lorebay_server::{Server as Lorebay, ServerConfig, ServerListeners};
use lorebay_storage::{
    GeneratedKey, KeyMaterial, KeyProvider, KeyProviderCapabilities, KeyProviderError,
    LocalKeyFile, TOKEN_SIGNING_CONTEXT, WrappedKey,
};
use reqwest::header::HeaderMap;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::agents::agent_files::helpers::prepare;
use crate::helpers::{
    DEVICE_A, STARTUP_TIMEOUT, Server, assert_problem, create_password_session_ok,
};
use crate::preview_grants::{issue_ok, start_with_bob};
use crate::previews::{inline, ready_state, store_inline};

const PARTS: [(&str, u32); 4] = [
    ("still/240", 240),
    ("still/480", 480),
    ("still/960", 960),
    ("display", 40),
];
const REFUSED: &str = "This preview has ended. Open the file again in Lorebay.";
const SAFETY_HEADERS: [(&str, &str); 3] = [
    ("cache-control", "no-store"),
    ("referrer-policy", "no-referrer"),
    ("x-content-type-options", "nosniff"),
];
const STRICT_POLICY: &str = "sandbox; default-src 'none'";

#[tokio::test]
async fn read_preview_serves_stills_and_display() {
    let server = start_with_bob().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let mut clear = Cursor::new(Vec::new());
    let pixels = RgbaImage::from_pixel(40, 20, Rgba([200, 0, 0, 128]));
    pixels.write_to(&mut clear, ImageFormat::Png).unwrap();
    let turned = include_bytes!("../fixtures/turned.jpg").as_slice();
    for (name, bytes, media_type) in [
        ("turned.jpg", turned, "image/jpeg"),
        ("clear.png", clear.get_ref(), "image/png"),
    ] {
        let file = store_inline(&server, &agent, &task, name, bytes).await;
        let token = ready_grant(&server, &browser, &file).await;
        // Both pictures are shown 40 px wide, the turned one after its quarter turn.
        for (part, width) in PARTS {
            let response = get_rendition(&server, &token, part).await;
            assert_eq!(response.status(), StatusCode::OK, "{name} {part}");
            let headers = response.headers().clone();
            assert_safety_headers(&headers);
            assert_eq!(headers["content-type"], media_type, "{name} {part}");
            let body = response.bytes().await.unwrap();
            assert_eq!(headers["content-length"], body.len().to_string());
            let picture = image::load_from_memory(&body).unwrap().to_rgb8();
            assert_eq!(picture.width(), width, "{name} {part}");
            let [top, bottom] =
                [1, 3].map(|q| picture.get_pixel(width / 2, picture.height() * q / 4));
            assert!(name != "turned.jpg" || (top[0] > top[2] && bottom[2] > bottom[0]));
        }
        let url = format!("{}/previews/{token}/display", server.public_url);
        let whole = get_rendition(&server, &token, "display").await;
        let whole = whole.bytes().await.unwrap();
        for (method, sent) in [(Method::HEAD, 0), (Method::GET, whole.len())] {
            let request = server
                .client
                .request(method, &url)
                .header("range", "bytes=0-3");
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert!(!response.headers().contains_key("accept-ranges"));
            assert_eq!(
                response.headers()["content-length"],
                whole.len().to_string()
            );
            assert_eq!(response.bytes().await.unwrap().len(), sent);
        }
        let response = get_rendition(&server, &token, "still/100").await;
        assert_safety_headers(response.headers());
        let body = assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
        assert!(body.get("exit_code").is_none());
    }
    server.stop().await;
}

#[tokio::test]
async fn read_preview_keeps_animation() {
    let server = start_with_bob().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let gif = include_bytes!("../fixtures/moving.gif");
    // The NETSCAPE2.0 loop block is the 19 bytes from offset 25, its repeat count at offset 41.
    let mut twice = gif.to_vec();
    twice[41] = 2;
    let once = [&gif[..25], &gif[44..]].concat();
    let webp = include_bytes!("../fixtures/moving.webp").to_vec();
    // A play count of 0 repeats forever.
    for (name, bytes, frames, plays) in [
        ("moving.gif", gif.to_vec(), 3, Some(0)),
        ("twice.gif", twice, 3, Some(3)),
        ("once.gif", once, 3, Some(1)),
        ("moving.webp", webp, 2, None),
    ] {
        let file = store_inline(&server, &agent, &task, name, &bytes).await;
        let token = ready_grant(&server, &browser, &file).await;
        let body = get_rendition(&server, &token, "display").await;
        let body = body.bytes().await.unwrap();
        let decoder = PngDecoder::new(Cursor::new(&body[..]))
            .unwrap()
            .apng()
            .unwrap();
        if let Some(plays) = plays {
            let played = match decoder.loop_count() {
                LoopCount::Finite(times) => times.get(),
                LoopCount::Infinite => 0,
            };
            assert_eq!(played, plays, "{name}");
        }
        let shown = decoder.into_frames().collect_frames().unwrap();
        assert_eq!(shown.len(), frames, "{name}");
        for frame in &shown {
            let (millis, per) = frame.delay().numer_denom_ms();
            assert_eq!(millis, 200 * per, "{name}");
        }
        let still = get_rendition(&server, &token, "still/960").await;
        let still = image::load_from_memory(&still.bytes().await.unwrap()).unwrap();
        let first = still.to_rgb8().get_pixel(480, 240).0;
        if name == "moving.webp" {
            assert!(first[1] > 150 && first[0] < 100, "green: {first:?}");
            let second = shown[1].buffer().get_pixel(30, 15);
            assert!(
                second[0] > 150 && second[1] > 150 && second[2] < 100,
                "{second:?}"
            );
        } else {
            assert!(first[0] > 150 && first[2] < 100, "red: {first:?}");
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn read_preview_draws_svg_text_and_loads_no_linked_file() {
    let server = start_with_bob().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let linked = TempDir::new().unwrap();
    let badge = linked.path().join("badge.png");
    RgbImage::from_pixel(60, 60, Rgb([0, 192, 0]))
        .save(&badge)
        .unwrap();
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60">
<rect width="60" height="60" fill="#c00000"/>
<text x="64" y="20" font-size="12">Logo</text>
<text x="64" y="50" font-size="12">&#x4E2D;&#x6587;</text>
<image x="0" y="0" width="60" height="60" href="{}"/>
</svg>"##,
        badge.display()
    );
    let file = store_inline(&server, &agent, &task, "logo.svg", svg.as_bytes()).await;
    let token = ready_grant(&server, &browser, &file).await;
    let body = get_rendition(&server, &token, "still/960").await;
    let body = body.bytes().await.unwrap();
    // The still is eight times the drawing's size.
    let picture = image::load_from_memory(&body).unwrap().to_rgba8();
    let square = picture.get_pixel(240, 240).0;
    assert!(square[0] > 150 && square[1] < 50, "{square:?}");
    for (script, top) in [("Latin", 80), ("Chinese", 320)] {
        let ink = (512..704)
            .flat_map(|x| (top..top + 88).map(move |y| (x, y)))
            .filter(|&(x, y)| picture.get_pixel(x, y)[3] > 128)
            .count();
        assert!(ink > 200, "{script}: {ink}");
    }
    server.stop().await;
}

#[tokio::test]
async fn read_preview_draws_text_stills() {
    let server = start_with_bob().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let code = b"```\na\nb\nc\n```\n";
    let file = store_inline(&server, &agent, &task, "code.md", code).await;
    let token = ready_grant(&server, &browser, &file).await;
    let mut largest = None;
    for (part, width) in &PARTS[..3] {
        let response = get_rendition(&server, &token, part).await;
        assert_eq!(response.headers()["content-type"], "image/png", "{part}");
        let picture = image::load_from_memory(&response.bytes().await.unwrap()).unwrap();
        assert_eq!((picture.width(), picture.height()), (*width, width * 3 / 4));
        largest = Some(picture.to_luma8());
    }
    let inked: Vec<bool> = largest
        .unwrap()
        .rows()
        .map(|mut row| row.any(|pixel| pixel[0] < 128))
        .collect();
    let lines = inked.windows(2).filter(|pair| !pair[0] && pair[1]).count();
    assert_eq!(lines, 3);
    for name in ["hidden.md", "hidden.txt"] {
        let file = store_inline(&server, &agent, &task, name, b"<!-- secret -->").await;
        let token = ready_grant(&server, &browser, &file).await;
        let body = get_rendition(&server, &token, "still/960").await;
        let picture = image::load_from_memory(&body.bytes().await.unwrap()).unwrap();
        let blank = picture.to_rgb8().pixels().all(|pixel| pixel.0 == [255; 3]);
        assert!(blank, "{name}");
    }
    server.stop().await;
}

#[tokio::test]
async fn read_preview_refuses_changed_tokens_and_ended_sessions() {
    let server = start_with_bob().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = inline(&server, &agent, &task, "photo.png").await;
    let token = ready_grant(&server, &browser, &file).await;
    let response = get_rendition(&server, &token, "display").await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut raw = URL_SAFE_NO_PAD.decode(&token).unwrap();
    let id_only = URL_SAFE_NO_PAD.encode(&raw[..16]);
    raw[16] ^= 1;
    let changed = URL_SAFE_NO_PAD.encode(&raw);
    for sent in [&changed, &id_only, "not-a-token", "%ff", &token] {
        if sent == token {
            let signed_out = server
                .internal(Method::DELETE, "/v1/sign-in", "127.0.0.1")
                .bearer_auth(browser["access_token"].as_str().unwrap())
                .send()
                .await
                .unwrap();
            assert_eq!(signed_out.status(), StatusCode::OK);
        }
        let response = get_rendition(&server, sent, "display").await;
        let repeated = |value: &[u8]| String::from_utf8_lossy(value).contains(sent);
        assert!(
            !response
                .headers()
                .values()
                .any(|value| repeated(value.as_bytes()))
        );
        let body = assert_problem(response, StatusCode::FORBIDDEN, "previews.grant_refused").await;
        assert_eq!(body["detail"], REFUSED);
        assert!(body.get("exit_code").is_none() && !repeated(body.to_string().as_bytes()));
    }
    server.stop().await;
}

#[tokio::test]
async fn read_preview_answers_503_when_keys_are_throttled() {
    let server = start_with_bob().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = inline(&server, &agent, &task, "photo.png").await;
    let preview = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
    let client = server.client.clone();
    let directory = server.stop_gracefully().await;
    let ([public, internal], shutdown, serving) = serve_throttled(directory.path()).await;
    // A grant lasts 60 s, so it is issued only after the slow start.
    let items = json!([{"version_id": preview["version_id"], "purpose": "rendition"}]);
    let request = client
        .post(format!(
            "http://{internal}/v1/namespaces/team/preview-grants"
        ))
        .header("Lorebay-Client-Address", "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({ "items": items }));
    let issued: Value = request.send().await.unwrap().json().await.unwrap();
    let token = issued["items"][0]["grant"]["token"].as_str().unwrap();
    let url = format!("http://{public}/previews/{token}/display");
    let response = client.get(url).send().await.unwrap();
    assert_eq!(response.headers()["retry-after"], "1");
    assert_safety_headers(response.headers());
    let (status, code) = (StatusCode::SERVICE_UNAVAILABLE, "storage.keys_unavailable");
    let body = assert_problem(response, status, code).await;
    let detail = "Couldn't open this file. Try again in a moment.";
    assert_eq!(body["detail"], detail);
    assert!(body.get("exit_code").is_none());
    shutdown.send(()).unwrap();
    serving.await.unwrap().unwrap();
}

/// Serves the stopped server's data with throttled keys until ready, on its public and internal
/// addresses.
async fn serve_throttled(
    directory: &Path,
) -> (
    [SocketAddr; 2],
    oneshot::Sender<()>,
    JoinHandle<anyhow::Result<()>>,
) {
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(directory.join("server.json")))
        .build();
    let mut config = ServerConfig::load(&sources).unwrap();
    // The builder then takes the accounts from the database and needs no account map.
    config.users_file = None;
    config.server_admins.clear();
    let keys = ThrottledKeys(LocalKeyFile::new(Some(config.data_directory.join("keys"))));
    let bind = async || TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (public, internal) = (bind().await, bind().await);
    let addresses = [&public, &internal].map(|listener| listener.local_addr().unwrap());
    let listeners = ServerListeners::builder()
        .public(public)
        .internal(internal)
        .render(bind().await)
        .build();
    let (shutdown, stopped) = oneshot::channel::<()>();
    let mut serving = tokio::spawn(
        Lorebay::builder(config)
            .key_provider(Arc::new(keys))
            .serve(listeners, async move { stopped.await.unwrap() }),
    );
    let ready = async {
        while readiness(addresses[0], Duration::from_secs(3))
            .await
            .is_err()
        {
            sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        ended = &mut serving => panic!("server ended before it was ready: {ended:?}"),
        waited = timeout(STARTUP_TIMEOUT, ready) => waited.unwrap(),
    }
    (addresses, shutdown, serving)
}

/// Throttles every unwrap but the token signing key's, which starting the server needs.
struct ThrottledKeys(LocalKeyFile);

impl KeyProvider for ThrottledKeys {
    fn capabilities(&self) -> KeyProviderCapabilities {
        self.0.capabilities()
    }

    fn generate<'a>(
        &'a self,
        context: &'a str,
    ) -> BoxFuture<'a, Result<GeneratedKey, KeyProviderError>> {
        self.0.generate(context)
    }

    fn unwrap<'a>(
        &'a self,
        context: &'a str,
        wrapped: &'a WrappedKey,
    ) -> BoxFuture<'a, Result<KeyMaterial, KeyProviderError>> {
        if context == TOKEN_SIGNING_CONTEXT {
            return self.0.unwrap(context, wrapped);
        }
        let throttled = KeyProviderError::Throttled(Error::other("provider throttled").into());
        Box::pin(async { Err(throttled) })
    }

    fn wrap<'a>(
        &'a self,
        context: &'a str,
        key: &'a KeyMaterial,
    ) -> BoxFuture<'a, Result<WrappedKey, KeyProviderError>> {
        self.0.wrap(context, key)
    }
}

/// The headers of a preview under the web base, which adds a second sandbox policy.
pub(crate) fn assert_safety_headers(headers: &HeaderMap) {
    for (header, value) in SAFETY_HEADERS {
        assert_eq!(headers[header], value);
    }
    let policies: Vec<_> = headers.get_all("content-security-policy").iter().collect();
    assert_eq!(policies, [STRICT_POLICY, "sandbox"]);
}

pub(crate) async fn get_rendition(server: &Server, token: &str, part: &str) -> Response {
    let url = format!("{}/previews/{token}/{part}", server.public_url);
    server.client.get(url).send().await.unwrap()
}

/// Waits for the file's renditions and grants them to the browser's session, answering the token.
pub(crate) async fn ready_grant(server: &Server, browser: &Value, file: &Value) -> String {
    let preview = ready_state(server, browser, file["id"].as_str().unwrap()).await;
    let version = preview["version_id"].as_str().unwrap();
    let issued = issue_ok(server, browser, &[(version, "rendition")]).await;
    let token = &issued["items"][0]["grant"]["token"];
    token.as_str().unwrap().to_owned()
}
