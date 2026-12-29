use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::agents::agent_files::helpers::prepare;
use crate::agents::agent_files::records::erase_version;
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, create_password_session_for,
    create_password_session_ok, namespace_space_path, request,
};
use crate::preview_grants::{KEY_1, add_viewer, assert_refused_item, issue_ok, renew_ok};
use crate::previews::{large_image, preview, ready_state, store_inline};

use crate::tasks::helpers::SPACE;

pub(crate) const PREVIEW_BASE: &str = "https://lorebay.test/previews/edge";

pub(crate) const SVG_BYTES: &[u8] =
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="20" height="20" fill="#c00000"/></svg>"##;
pub(crate) const CHROME_152_UA: &str =
    r#""Chromium";v="152", "Google Chrome";v="152", "Not;A,Brand";v="99""#;

#[derive(Default)]
struct HintCase {
    ua: Vec<String>,
    ua_platform: Vec<String>,
}

#[tokio::test]
async fn live_page_refuses_other_paths_and_ended_access() {
    let server = start_bob_preview_server().await;
    let (person, agent, task) = prepare(&server).await;
    assert_sec_fetch_order(&server).await;
    let svg = store_inline(&server, &agent, &task, "logo.svg", SVG_BYTES).await;
    add_viewer(&server, &person, "bob").await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let state = ready_state(&server, &bob, svg["id"].as_str().unwrap()).await;
    let version = state["version_id"].as_str().unwrap();
    let frame_tok = issue_chrome_frame(&server, &bob, version).await;
    let rend_tok =
        issue_ok(&server, &bob, &[(version, "rendition")]).await["items"][0]["grant"]["token"]
            .as_str()
            .unwrap()
            .to_owned();
    assert_path_isolation(&server, &bob, &frame_tok, &rend_tok).await;
    assert_large_svg_404(&server, &agent, &task, &bob).await;
    let remove = request(
        &server,
        &person,
        Method::DELETE,
        &format!("{}/members/bob", namespace_space_path(SPACE)),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(remove.status(), StatusCode::OK);
    assert_ended_frame(&server, &bob, &frame_tok).await;
    add_viewer(&server, &person, "bob").await;
    let case = HintCase::default();
    let back = live_request(
        &server,
        Some(PREVIEW_BASE),
        &frame_tok,
        Some("iframe"),
        &case,
    )
    .await;
    assert_eq!(back.status(), StatusCode::OK);
    erase_version(&server, version).await;
    assert_ended_frame(&server, &bob, &frame_tok).await;
    server.stop().await;
}

#[tokio::test]
async fn live_preview_on_web_origin_refuses_scripts_with_browser_hints() {
    let server = Server::configured(|config| config["previews"]["grant_key"] = json!(KEY_1)).await;
    let (_, agent, task) = prepare(&server).await;
    let svg = store_inline(&server, &agent, &task, "logo.svg", SVG_BYTES).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let preview = ready_state(&server, &browser, svg["id"].as_str().unwrap()).await;
    let version = preview["version_id"].as_str().unwrap();

    let grant = chrome_frame_grant(&server, &browser, version).await;
    assert_eq!(grant["scripts"], "off");
    let hints = HintCase {
        ua: vec![CHROME_152_UA.into()],
        ua_platform: vec![r#""Linux""#.into()],
    };
    let frame = live_request(
        &server,
        None,
        grant["token"].as_str().unwrap(),
        Some("iframe"),
        &hints,
    )
    .await;
    assert_eq!(frame.status(), StatusCode::OK);
    let policy = frame.headers()["content-security-policy"].to_str().unwrap();
    assert!(
        policy
            .split(';')
            .any(|part| part.trim() == "script-src 'none'")
    );
    server.stop().await;
}

pub(crate) async fn start_bob_preview_server() -> Server {
    Server::restart_with_users_configured(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| {
            settings["previews"]["grant_key"] = json!(KEY_1);
            settings["bases"]["previews"] = json!(PREVIEW_BASE);
        },
    )
    .await
}

async fn live_request(
    server: &Server,
    preview_base: Option<&str>,
    token: &str,
    sec_fetch_dest: Option<&str>,
    case: &HintCase,
) -> Response {
    let (url, host) = if preview_base.is_some() {
        (
            format!("{}/previews/edge/previews/{token}/live", server.public_url),
            Some("lorebay.test"),
        )
    } else {
        (format!("{}/previews/{token}/live", server.public_url), None)
    };
    let mut req = server.client.get(url);
    if let Some(host) = host {
        req = req.header("host", host);
    }
    if let Some(dest) = sec_fetch_dest {
        req = req.header("sec-fetch-dest", dest);
    }
    for value in &case.ua {
        req = req.header("sec-ch-ua", value);
    }
    for value in &case.ua_platform {
        req = req.header("sec-ch-ua-platform", value);
    }
    req.send().await.unwrap()
}

async fn issue_chrome_frame(server: &Server, browser: &Value, version: &str) -> String {
    let grant = chrome_frame_grant(server, browser, version).await;
    assert_eq!(grant["scripts"], "on");
    grant["token"].as_str().unwrap().to_owned()
}

async fn chrome_frame_grant(server: &Server, browser: &Value, version: &str) -> Value {
    let response = server
        .internal(
            Method::POST,
            "/v1/namespaces/team/preview-grants",
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({
            "items": [{"version_id": version, "purpose": "frame"}],
            "client_hints": {"ua": CHROME_152_UA, "ua_platform": r#""Linux""#},
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    body["items"][0]["grant"].clone()
}

async fn assert_sec_fetch_order(server: &Server) {
    let empty = HintCase {
        ua: vec![],
        ua_platform: vec![],
    };
    let doc = live_request(
        server,
        Some(PREVIEW_BASE),
        "made-up",
        Some("document"),
        &empty,
    )
    .await;
    assert_problem(doc, StatusCode::NOT_FOUND, "not_found.generic").await;
    let iframe = live_request(
        server,
        Some(PREVIEW_BASE),
        "made-up",
        Some("iframe"),
        &empty,
    )
    .await;
    assert_problem(iframe, StatusCode::FORBIDDEN, "previews.grant_refused").await;
}

async fn assert_path_isolation(server: &Server, bob: &Value, frame_tok: &str, rend_tok: &str) {
    let empty = HintCase {
        ua: vec![],
        ua_platform: vec![],
    };
    let ok = live_request(
        server,
        Some(PREVIEW_BASE),
        frame_tok,
        Some("iframe"),
        &empty,
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);
    let renewed = renew_ok(server, bob, &[frame_tok]).await;
    assert!(renewed["items"][0]["expires_at"].is_string());
    let still_url = format!(
        "{}/previews/edge/previews/{frame_tok}/still/240",
        server.public_url
    );
    let still = server
        .client
        .get(still_url)
        .header("host", "lorebay.test")
        .send()
        .await
        .unwrap();
    assert_problem(still, StatusCode::NOT_FOUND, "not_found.generic").await;
    let wrong_purpose =
        live_request(server, Some(PREVIEW_BASE), rend_tok, Some("iframe"), &empty).await;
    assert_problem(wrong_purpose, StatusCode::NOT_FOUND, "not_found.generic").await;
}

async fn assert_large_svg_404(server: &Server, agent: &Value, task: &Value, bob: &Value) {
    let big = large_image(server, agent, task, ("big.svg", 52_000_000)).await;
    let state: Value = preview(server, bob, big["file"]["id"].as_str().unwrap(), "1")
        .await
        .json()
        .await
        .unwrap();
    let tok = issue_chrome_frame(server, bob, state["version_id"].as_str().unwrap()).await;
    let chrome = HintCase {
        ua: vec![CHROME_152_UA.into()],
        ua_platform: vec![r#""Linux""#.into()],
    };
    let response = live_request(server, Some(PREVIEW_BASE), &tok, Some("iframe"), &chrome).await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
}

async fn assert_ended_frame(server: &Server, bob: &Value, token: &str) {
    let empty = HintCase {
        ua: vec![],
        ua_platform: vec![],
    };
    let response = live_request(server, Some(PREVIEW_BASE), token, Some("iframe"), &empty).await;
    assert_problem(response, StatusCode::FORBIDDEN, "previews.grant_refused").await;
    let renewed = renew_ok(server, bob, &[token]).await;
    assert_refused_item(&renewed["items"][0], "previews.grant_refused");
}
