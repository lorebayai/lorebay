use reqwest::header::HeaderMap;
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
use crate::previews::{large_image, preview, ready_state, rendition_state, store_inline};
use crate::previews_renderer::{Call, Renderer, STILL, pack, refusal, rendered};
use crate::tasks::helpers::SPACE;

pub(crate) const PREVIEW_BASE: &str = "https://lorebay.test/previews/edge";
pub(crate) const PAGE_HTML: &[u8] = b"<!doctype html><script>window.x=1</script><p>Page</p>";
const SCRIPTLESS_HTML: &[u8] = b"<p>Page</p>";
pub(crate) const SVG_BYTES: &[u8] =
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="20" height="20" fill="#c00000"/></svg>"##;
pub(crate) const CHROME_152_UA: &str =
    r#""Chromium";v="152", "Google Chrome";v="152", "Not;A,Brand";v="99""#;

#[derive(Default)]
struct HintCase {
    name: &'static str,
    ua: Vec<String>,
    ua_platform: Vec<String>,
    scripts: bool,
}

#[tokio::test]
async fn live_page_runs_scripts_only_in_sealed_browsers() {
    let (mut renderer, server) = start_with_renderer(Some(PREVIEW_BASE)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let (page_v, svg_v) = seed_page_and_svg(&mut renderer, &server, &agent, &task, &browser).await;
    for case in hint_cases() {
        assert_mode_row(
            &server,
            &browser,
            (&page_v, &svg_v),
            &case,
            Some(PREVIEW_BASE),
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn live_page_keeps_scripts_off_under_the_web_base() {
    let (mut renderer, server) = start_with_renderer(None).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let (page_v, svg_v) = seed_page_and_svg(&mut renderer, &server, &agent, &task, &browser).await;
    for case in hint_cases() {
        assert_mode_row(&server, &browser, (&page_v, &svg_v), &case, None).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn page_stays_ready_when_scriptless_fails() {
    let (mut renderer, server) = start_with_renderer(Some(PREVIEW_BASE)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "page.html", PAGE_HTML).await;
    let id = file["id"].as_str().unwrap();
    let held = answer_still_hold_scriptless(&mut renderer).await;
    let body = ready_state(&server, &browser, id).await;
    assert_eq!(body["state"], "ready");
    assert_eq!(body["renditions"][1]["state"], "preparing");
    let token = issue_chrome_frame(&server, &browser, body["version_id"].as_str().unwrap()).await;
    assert_live_ready_vs_unready(&server, &token).await;
    held.answer(refusal(
        StatusCode::UNPROCESSABLE_ENTITY,
        "render.unrenderable",
        None,
    ));
    for _ in 0..2 {
        renderer.call().await.answer(refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "render.unrenderable",
            None,
        ));
    }
    let failed = rendition_state(&server, &browser, id, ("scriptless", "failed")).await;
    assert_eq!(failed["state"], "ready");
    assert_eq!(failed["renditions"][1]["reason"], "failed");
    assert_live_ready_vs_unready(&server, &token).await;
    server.stop().await;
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

pub(crate) async fn start_with_renderer(preview_base: Option<&str>) -> (Renderer, Server) {
    let renderer = Renderer::start().await;
    let server = Server::configured(|settings| {
        renderer.configure(settings);
        settings["release"]["rich_previews"] = json!(true);
        if let Some(base) = preview_base {
            settings["bases"]["previews"] = json!(base);
        }
    })
    .await;
    (renderer, server)
}

pub(crate) async fn start_bob_preview_server() -> Server {
    Server::restart_with_users_configured(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| {
            settings["release"]["rich_previews"] = json!(true);
            settings["previews"]["grant_key"] = json!(KEY_1);
            settings["bases"]["previews"] = json!(PREVIEW_BASE);
        },
    )
    .await
}

async fn seed_page_and_svg(
    renderer: &mut Renderer,
    server: &Server,
    agent: &Value,
    task: &Value,
    browser: &Value,
) -> (String, String) {
    let page = store_inline(server, agent, task, "page.html", PAGE_HTML).await;
    let svg = store_inline(server, agent, task, "logo.svg", SVG_BYTES).await;
    for _ in 0..2 {
        let call = renderer.call().await;
        let packed = if call.request["rendition_kind"] == "still" {
            pack("image/png", STILL)
        } else {
            pack(
                "text/html; charset=utf-8",
                &[("scriptless", SCRIPTLESS_HTML)],
            )
        };
        call.answer(rendered(packed, json!({})));
    }
    let page_id = page["id"].as_str().unwrap();
    let svg_id = svg["id"].as_str().unwrap();
    ready_state(server, browser, page_id).await;
    let page_ready = rendition_state(server, browser, page_id, ("scriptless", "ready")).await;
    let svg_ready = ready_state(server, browser, svg_id).await;
    (
        page_ready["version_id"].as_str().unwrap().to_owned(),
        svg_ready["version_id"].as_str().unwrap().to_owned(),
    )
}

pub(crate) async fn answer_still_hold_scriptless(renderer: &mut Renderer) -> Call {
    let mut held = None;
    for _ in 0..2 {
        let call = renderer.call().await;
        if call.request["rendition_kind"] == "still" {
            call.answer(rendered(pack("image/png", STILL), json!({})));
        } else {
            held = Some(call);
        }
    }
    held.unwrap()
}

fn hint_cases() -> Vec<HintCase> {
    let mut cases = Vec::new();
    for (brand, platform) in [
        ("Google Chrome", "Windows"),
        ("Google Chrome", "macOS"),
        ("Google Chrome", "Linux"),
        ("Google Chrome", "Chrome OS"),
        ("Google Chrome", "Android"),
        ("Microsoft Edge", "Windows"),
        ("Android WebView", "Android"),
    ] {
        cases.push(HintCase {
            name: brand,
            ua: vec![format!(
                r#""Chromium";v="152", "{brand}";v="152", "Not;A,Brand";v="99""#
            )],
            ua_platform: vec![format!(r#""{platform}""#)],
            scripts: true,
        });
    }
    cases.push(HintCase {
        name: "split sec-ch-ua",
        ua: vec![
            r#""Chromium";v="152", "Not;A,Brand";v="99""#.into(),
            r#""Google Chrome";v="152""#.into(),
        ],
        ua_platform: vec![r#""Windows""#.into()],
        scripts: true,
    });
    cases.extend(off_hint_cases());
    cases
}

fn off_hint_cases() -> Vec<HintCase> {
    [
        (
            "chrome 151",
            vec![r#""Chromium";v="151", "Google Chrome";v="151", "Not;A,Brand";v="99""#],
            vec![r#""Linux""#],
        ),
        ("chrome ios", vec![CHROME_152_UA], vec![r#""iOS""#]),
        (
            "edge macos",
            vec![r#""Chromium";v="152", "Microsoft Edge";v="152", "Not;A,Brand";v="99""#],
            vec![r#""macOS""#],
        ),
        (
            "brave 152",
            vec![r#""Chromium";v="152", "Brave";v="152", "Not;A,Brand";v="99""#],
            vec![r#""Linux""#],
        ),
        ("neither hint", vec![], vec![]),
        ("no platform", vec![CHROME_152_UA], vec![]),
        (
            "bad list",
            vec![r#""Chromium;v=152, "Not;A,Brand";v="99""#],
            vec![r#""Linux""#],
        ),
        ("unquoted platform", vec![CHROME_152_UA], vec!["Linux"]),
        (
            "plus v",
            vec![r#""Chromium";v="+152", "Google Chrome";v="152", "Not;A,Brand";v="99""#],
            vec![r#""Linux""#],
        ),
        (
            "two full ua",
            vec![CHROME_152_UA, CHROME_152_UA],
            vec![r#""Linux""#],
        ),
        (
            "two platforms",
            vec![CHROME_152_UA],
            vec![r#""Linux""#, r#""Linux""#],
        ),
        (
            "duplicate chromium",
            vec![r#""Chromium";v="151", "Chromium";v="152", "Google Chrome";v="152", "Not;A,Brand";v="99""#],
            vec![r#""Linux""#],
        ),
        (
            "inner list",
            vec![r#"("Chromium");v="152", "Google Chrome";v="152", "Not;A,Brand";v="99""#],
            vec![r#""Linux""#],
        ),
    ]
    .into_iter()
    .map(|(name, ua, ua_platform)| HintCase {
        name,
        ua: ua.into_iter().map(str::to_owned).collect(),
        ua_platform: ua_platform.into_iter().map(str::to_owned).collect(),
        scripts: false,
    })
    .collect()
}

async fn assert_mode_row(
    server: &Server,
    browser: &Value,
    (page_v, svg_v): (&str, &str),
    case: &HintCase,
    preview_base: Option<&str>,
) {
    let expect_on = preview_base.is_some() && case.scripts;
    let ua = (!case.ua.is_empty()).then(|| case.ua.join(", "));
    let ua_platform = (!case.ua_platform.is_empty()).then(|| case.ua_platform.join(", "));
    let issued = server
        .internal(
            Method::POST,
            "/v1/namespaces/team/preview-grants",
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({
            "items": [
                {"version_id": page_v, "purpose": "frame"},
                {"version_id": svg_v, "purpose": "frame"},
            ],
            "client_hints": {"ua": ua, "ua_platform": ua_platform},
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(issued.status(), StatusCode::OK, "{}", case.name);
    let body: Value = issued.json().await.unwrap();
    let expected_scripts = if expect_on { "on" } else { "off" };
    for (idx, kind) in [(0, "page"), (1, "svg")] {
        let grant = &body["items"][idx]["grant"];
        assert_eq!(grant["scripts"], expected_scripts, "{}", case.name);
        let token = grant["token"].as_str().unwrap();
        let response = live_request(server, preview_base, token, Some("iframe"), case).await;
        assert_live_response(server, preview_base, response, (case.name, expect_on, kind)).await;
    }
}

async fn assert_live_response(
    server: &Server,
    preview_base: Option<&str>,
    response: Response,
    (name, expect_on, kind): (&str, bool, &str),
) {
    assert_eq!(response.status(), StatusCode::OK, "{name}");
    let headers = response.headers().clone();
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["connection-allowlist"], "()");
    assert_eq!(headers["x-dns-prefetch-control"], "off");
    assert_eq!(headers["vary"], "Sec-CH-UA, Sec-CH-UA-Platform");
    assert_live_csp(server, preview_base, &headers, expect_on, name);
    let body = response.bytes().await.unwrap();
    match (expect_on, kind) {
        (true, "page") => {
            assert_eq!(headers["content-type"], "text/html", "{name}");
            assert_eq!(body.as_ref(), PAGE_HTML, "{name}");
        }
        (false, "page") => {
            assert_eq!(
                headers["content-type"], "text/html; charset=utf-8",
                "{name}"
            );
            assert_eq!(body.as_ref(), SCRIPTLESS_HTML, "{name}");
        }
        (true, _) => {
            assert_eq!(headers["content-type"], "image/svg+xml", "{name}");
            assert_eq!(body.as_ref(), SVG_BYTES, "{name}");
        }
        (false, _) => {
            assert_eq!(headers["content-type"], "image/jpeg", "{name}");
            assert!(image::load_from_memory(&body).is_ok(), "{name}");
        }
    }
}

fn assert_live_csp(
    server: &Server,
    preview_base: Option<&str>,
    headers: &HeaderMap,
    expect_on: bool,
    name: &str,
) {
    let ancestors = if preview_base.is_some() {
        format!("{} https://lorebay.test", server.public_url)
    } else {
        server.public_url.clone()
    };
    let (sandbox, script_src) = if expect_on {
        ("sandbox allow-scripts", "'unsafe-inline' 'unsafe-eval'")
    } else {
        ("sandbox", "'none'")
    };
    let expected = format!(
        "{sandbox}; default-src 'none'; script-src {script_src}; style-src 'unsafe-inline'; \
         img-src data: blob:; media-src data: blob:; font-src data:; form-action 'none'; \
         base-uri 'none'; webrtc 'block'; frame-ancestors {ancestors}"
    );
    let policies: Vec<_> = headers.get_all("content-security-policy").iter().collect();
    if preview_base.is_some() {
        assert_eq!(policies, [expected.as_str()], "{name}");
    } else {
        assert_eq!(policies, [expected.as_str(), "sandbox"], "{name}");
    }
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
    let grant = &body["items"][0]["grant"];
    assert_eq!(grant["scripts"], "on");
    grant["token"].as_str().unwrap().to_owned()
}

async fn assert_live_ready_vs_unready(server: &Server, token: &str) {
    let on = HintCase {
        name: "chrome 152",
        ua: vec![CHROME_152_UA.into()],
        ua_platform: vec![r#""Linux""#.into()],
        scripts: true,
    };
    let ok = live_request(server, Some(PREVIEW_BASE), token, Some("iframe"), &on).await;
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(ok.bytes().await.unwrap().as_ref(), PAGE_HTML);
    let off = HintCase {
        name: "none",
        ua: vec![],
        ua_platform: vec![],
        scripts: false,
    };
    let missing = live_request(server, Some(PREVIEW_BASE), token, Some("iframe"), &off).await;
    assert_problem(missing, StatusCode::NOT_FOUND, "not_found.generic").await;
}

async fn assert_sec_fetch_order(server: &Server) {
    let empty = HintCase {
        name: "none",
        ua: vec![],
        ua_platform: vec![],
        scripts: false,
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
        name: "none",
        ua: vec![],
        ua_platform: vec![],
        scripts: false,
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
    let big = large_image(server, agent, task, "big.svg").await;
    let state: Value = preview(server, bob, big["file"]["id"].as_str().unwrap(), "1")
        .await
        .json()
        .await
        .unwrap();
    let tok = issue_chrome_frame(server, bob, state["version_id"].as_str().unwrap()).await;
    let chrome = HintCase {
        name: "chrome 152",
        ua: vec![CHROME_152_UA.into()],
        ua_platform: vec![r#""Linux""#.into()],
        scripts: true,
    };
    let response = live_request(server, Some(PREVIEW_BASE), &tok, Some("iframe"), &chrome).await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
}

async fn assert_ended_frame(server: &Server, bob: &Value, token: &str) {
    let empty = HintCase {
        name: "none",
        ua: vec![],
        ua_platform: vec![],
        scripts: false,
    };
    let response = live_request(server, Some(PREVIEW_BASE), token, Some("iframe"), &empty).await;
    assert_problem(response, StatusCode::FORBIDDEN, "previews.grant_refused").await;
    let renewed = renew_ok(server, bob, &[token]).await;
    assert_refused_item(&renewed["items"][0], "previews.grant_refused");
}
