use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use image::{ImageFormat, Rgba, RgbaImage};
use reqwest::header::HeaderMap;
use reqwest::{Method, Response, StatusCode};
use serde_json::Value;

use crate::agents::agent_files::helpers::prepare;
use crate::helpers::{DEVICE_A, Server, assert_problem, create_password_session_ok};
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

/// Serves the stopped server's data with throttled keys until ready, on its public and internal
/// addresses.
/// Throttles every unwrap but the token signing key's, which starting the server needs.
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
