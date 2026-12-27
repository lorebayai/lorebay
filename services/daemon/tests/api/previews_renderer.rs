use std::convert::Infallible;
use std::future::ready;

use axum::body::Body;
use axum::extract::State;
use axum::http::header::TRAILER;
use axum::http::{HeaderMap, StatusCode as Answer};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use futures_util::stream;
use http_body_util::BodyExt;
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use uuid::Uuid;

use crate::agents::agent_files::helpers::prepare;
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem,
    create_password_session_ok,
};
use crate::preview_grants::KEY_1;
use crate::previews::{
    assert_preview_namespaces, internal_get, preview, preview_path, preview_text, ready_state,
    store_inline, upload_large_parts,
};
use crate::previews_office::{extract_json, text_render_response};
use crate::previews_route::{get_rendition, ready_grant};

const PDF: &[u8] = include_bytes!("../../../../libs/rust/core/tests/fixtures/empty.pdf");
const HTML: &[u8] = b"<p>Page</p>";
pub(crate) const STILL: &[(&str, &[u8])] = &[("240", b"a"), ("480", b"b"), ("960", b"c")];
pub(crate) const PAGES: &[(&str, &[u8])] = &[("1", b"page one"), ("2", b"page two")];
const JPEG: &str = "image/jpeg";
pub(crate) const JSON: &str = "application/json";
pub(crate) const PNG: &str = "image/png";
const DOWN_WARNING: &str = "the preview renderer is down; its files wait";

#[tokio::test]
async fn render_preview_reads_ready_when_renderer_offers_pdf() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let discovery: Value = server.get("/v1/discovery").await.json().await.unwrap();
    assert_eq!(
        discovery["capabilities"]["preview_kinds"],
        json!(["pdf", "office", "page", "media", "archive"])
    );
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "report.pdf", PDF).await;
    for _ in 0..2 {
        answer_pdf_call(&server, renderer.call().await).await;
    }
    let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "ready");
    assert_eq!(
        body["renditions"],
        json!([
            {"kind":"still","state":"ready","reason":null,"parts":3},
            {"kind":"pages","state":"ready","reason":null,"parts":2},
        ])
    );
    assert_eq!(body["facts"]["pages"], 2);
    server.stop().await;
}

#[tokio::test]
async fn read_preview_page_serves_page_and_strip() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "report.pdf", PDF).await;
    // At two index entries a page, a 600-page pack's index is longer than one 64 KiB frame.
    let pages: Vec<(String, String)> = (1..=600)
        .flat_map(|n| {
            [
                (n.to_string(), format!("page {n}")),
                (format!("{n}/strip"), format!("strip {n}")),
            ]
        })
        .collect();
    let parts: Vec<(&str, &[u8])> = pages
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_bytes()))
        .collect();
    for _ in 0..2 {
        let call = renderer.call().await;
        let still = call.request["rendition_kind"] == "still";
        let packed = if still {
            pack(PNG, STILL)
        } else {
            pack(JPEG, &parts)
        };
        call.answer(rendered(packed, json!({"pages":600})));
    }
    let token = ready_grant(&server, &browser, &file).await;
    for (part, bytes) in [
        ("pages/1", "page 1"),
        ("pages/1/strip", "strip 1"),
        ("pages/600", "page 600"),
        ("pages/600/strip", "strip 600"),
    ] {
        let response = get_rendition(&server, &token, part).await;
        assert_eq!(response.status(), StatusCode::OK, "{part}");
        assert_eq!(response.headers()["content-type"], JPEG, "{part}");
        assert_eq!(
            response.headers()["content-length"],
            bytes.len().to_string()
        );
        assert_eq!(response.text().await.unwrap(), bytes, "{part}");
    }
    for part in ["pages/601", "pages/0", "pages/01", "sprite"] {
        let response = get_rendition(&server, &token, part).await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    server.stop().await;
}

#[tokio::test]
async fn read_preview_sprite_serves_sheet() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "clip.mp4", b"ok").await;
    for _ in 0..3 {
        let call = renderer.call().await;
        match call.request["rendition_kind"].as_str().unwrap() {
            "still" => call.answer(rendered(pack(PNG, STILL), json!({}))),
            "sprite" => call.answer(rendered(
                pack(JPEG, &[("sprite", b"sheet")]),
                json!({"frame_interval_ms":1000}),
            )),
            _ => call.answer(rendered(Vec::new(), json!({"plays_from_source":true}))),
        }
    }
    let token = ready_grant(&server, &browser, &file).await;
    let response = get_rendition(&server, &token, "sprite").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], JPEG);
    assert_eq!(response.headers()["content-length"], "5");
    assert_eq!(response.text().await.unwrap(), "sheet");
    server.stop().await;
}

#[tokio::test]
async fn get_file_preview_listing_reads_archive_entries() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (person, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "bundle.zip", b"PK").await;
    let id = file["id"].as_str().unwrap();
    let path = format!("{}/listing", preview_path(id, "1"));
    let call = renderer.call().await;
    let response = internal_get(&server, &browser, &path).await;
    let problem = assert_problem(response, StatusCode::CONFLICT, "previews.not_ready").await;
    assert_eq!(problem["state"], "preparing");
    let listing = json!({
        "entries_total": 3,
        "entries": [
            {"path":"docs/","size":0,"kind":"folder"},
            {"path":"docs/a.txt","size":5,"kind":"file"},
        ],
        "cut": {"shown":2,"total":3,"unit":"rows"},
    });
    let part = serde_json::to_vec(&listing).unwrap();
    let packed = pack(JSON, &[("listing", &part)]);
    call.answer(rendered(packed, json!({"entries":3})));
    let preview = ready_state(&server, &browser, id).await;
    for version in ["1", preview["version_id"].as_str().unwrap()] {
        let path = format!("{}/listing", preview_path(id, version));
        let response = internal_get(&server, &browser, &path).await;
        assert_eq!(response.status(), StatusCode::OK, "{version}");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert!(!response.headers().contains_key("etag"));
        assert_eq!(response.json::<Value>().await.unwrap(), listing);
    }
    for caller in [&person, &agent] {
        let response = internal_get(&server, caller, &path).await;
        assert_problem(response, StatusCode::FORBIDDEN, "caller.browser_only").await;
    }
    assert_preview_namespaces(&server, &browser, &person, &path).await;
    server.stop().await;
}

#[tokio::test]
async fn backfill_makes_missing_previews_when_renderer_is_added() {
    let mut renderer = Renderer::start().await;
    let server = Server::start().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let archive = store_inline(&server, &agent, &task, "archive.zip", b"PK").await;
    let document = store_inline(&server, &agent, &task, "notes.docx", b"PK").await;
    let ids = [&document, &archive].map(|file| file["id"].as_str().unwrap().to_owned());
    for id in &ids {
        let body = ready_state(&server, &browser, id).await;
        assert_eq!(body["reason"], "no_preview");
    }
    // Uploads are applied in order, so this one reading ready puts the consumer past both.
    let done = store_inline(&server, &agent, &task, "done.txt", b"ok").await;
    let body = ready_state(&server, &browser, done["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "ready");
    let directory = server.stop_gracefully().await;
    let server =
        Server::restart_configured(directory, |settings| renderer.configure(settings)).await;
    // A text job for the unscanned document would be the third pending one, ahead of the archive's.
    let calls = [
        renderer.call().await,
        renderer.call().await,
        renderer.call().await,
    ];
    let mut sent = calls.each_ref().map(|call| {
        let request = &call.request;
        format!("{} {}", request["file_kind"], request["rendition_kind"])
    });
    sent.sort_unstable();
    let expected = [
        r#""archive" "listing""#,
        r#""document" "pages""#,
        r#""document" "still""#,
    ];
    assert_eq!(sent, expected);
    for call in calls {
        let (mime, parts): (_, &[_]) = match call.request["rendition_kind"].as_str().unwrap() {
            "pages" => (PNG, PAGES),
            "listing" => (JSON, &[("listing", b"{}")]),
            _ => (PNG, STILL),
        };
        call.answer(rendered(pack(mime, parts), json!({"pages":2})));
    }
    let body = ready_state(&server, &browser, &ids[0]).await;
    assert_eq!(
        body["renditions"],
        json!([
            {"kind":"still","state":"ready","reason":null,"parts":3},
            {"kind":"pages","state":"ready","reason":null,"parts":2},
        ])
    );
    let body = ready_state(&server, &browser, &ids[1]).await;
    assert_eq!(body["state"], "ready");
    server.stop().await;
}

#[tokio::test]
async fn render_preview_reads_ready_for_presentation_when_largest_preview_is_raised() {
    let mut renderer = Renderer::start().await;
    let server = Server::configured(|settings| {
        renderer.configure(settings);
        settings["files"]["largest_preview"] = json!("60MB");
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let deck = upload_large_parts(&server, &agent, &task, ("deck.pptx", 50_000_000)).await;
    let finishing = tokio::spawn(
        server
            .client
            .post(format!(
                "{}&sent=50000000",
                deck["upload"].as_str().unwrap()
            ))
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .send(),
    );
    let extract = renderer.call().await;
    assert_eq!(
        (&extract.request["rendition_kind"], &extract.request["size"]),
        (&json!("extract"), &json!(50_000_000))
    );
    extract.answer(extract_json("Large presentation", json!([]), Some(vec![0])));
    assert_eq!(
        finishing.await.unwrap().unwrap().status(),
        StatusCode::CREATED
    );

    for _ in 0..3 {
        let call = renderer.call().await;
        assert_eq!(call.request["size"], 50_000_000);
        match call.request["rendition_kind"].as_str().unwrap() {
            "pages" => call.answer(rendered(pack(PNG, PAGES), json!({"pages":2}))),
            "text" => call.answer(text_render_response("Large presentation", 0)),
            _ => call.answer(rendered(pack(PNG, STILL), json!({"pages":2}))),
        }
    }

    let body = ready_state(&server, &browser, deck["file"]["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "ready", "{body}");
    server.stop().await;
}

#[tokio::test]
async fn render_preview_reads_password_protected_when_archive_is_locked() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "locked.zip", b"PK").await;
    for _ in 0..3 {
        let call = renderer.call().await;
        assert_eq!(
            [&call.request["kind"], &call.request["rendition_kind"]],
            [&json!("archive"), &json!("listing")]
        );
        call.answer(refusal(
            Answer::UNPROCESSABLE_ENTITY,
            "render.unrenderable",
            Some("password_protected"),
        ));
    }
    let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "failed");
    assert_eq!(body["reason"], "password_protected");
    assert_eq!(body["detail"], "preview failed");
    assert_eq!(
        body["renditions"],
        json!([{"kind":"listing","state":"failed","reason":"password_protected","parts":0}])
    );
    let path = preview_path(file["id"].as_str().unwrap(), "1");
    let response = internal_get(&server, &browser, &format!("{path}/listing")).await;
    let problem = assert_problem(response, StatusCode::CONFLICT, "previews.not_ready").await;
    assert_eq!(problem["state"], "failed");
    assert_eq!(problem["reason"], "password_protected");
    server.stop().await;
}

#[tokio::test]
async fn render_preview_reads_no_preview_when_source_passes_renderer_limit() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "archive.zip", b"PK").await;
    renderer.call().await.answer(refusal(
        Answer::UNPROCESSABLE_ENTITY,
        "render.unrenderable",
        Some("source_too_large"),
    ));
    let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "failed");
    assert_eq!(body["reason"], "no_preview");
    assert_eq!(body["detail"], "too large to preview");
    assert!(renderer.calls.try_recv().is_err(), "a second try");
    server.stop().await;
}

#[tokio::test]
async fn render_preview_reads_ready_when_renderer_was_busy() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "archive.zip", b"PK").await;
    for _ in 0..4 {
        let call = renderer.call().await;
        call.answer(refusal(Answer::SERVICE_UNAVAILABLE, "render.busy", None));
    }
    renderer
        .call()
        .await
        .answer(rendered(pack(JSON, &[("listing", b"{}")]), json!({})));
    let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "ready");
    server.stop().await;
}

#[tokio::test]
async fn plain_preview_reads_ready_while_files_wait_for_renderer() {
    let mut renderer = Renderer::start().await;
    let mut server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    for number in 0..8 {
        let name = format!("{number}.html");
        store_inline(&server, &agent, &task, &name, HTML).await;
    }
    // All four places are taken before an answer, so no pause starts early.
    let mut calls = Vec::new();
    for _ in 0..4 {
        calls.push(renderer.call().await);
    }
    for call in calls {
        let page = Html("<html>Service Unavailable</html>");
        call.answer((Answer::SERVICE_UNAVAILABLE, page).into_response());
    }
    let notes = store_inline(&server, &agent, &task, "notes.txt", b"ok").await;
    let body = ready_state(&server, &browser, notes["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "ready");
    let warning = server.wait_for_worker_event(DOWN_WARNING).await;
    assert_eq!(warning["key"], "previews.renderer_url");
    assert!(renderer.calls.try_recv().is_err(), "a fifth try");
    let later = server.worker_events_so_far();
    assert!(
        later.iter().all(|event| event["message"] != DOWN_WARNING),
        "{later:?}"
    );
    server.stop().await;
}

#[tokio::test]
async fn render_preview_reads_failed_when_call_breaks_off() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = Server::configured(|settings| {
        settings["previews"]["renderer_url"] = json!(url);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "archive.zip", b"PK").await;
    for _ in 0..3 {
        let accepted = timeout(TEST_TIMEOUT, listener.accept()).await;
        let (mut socket, _) = accepted.unwrap().unwrap();
        // Part of the request, so the call breaks off after it connected.
        socket.read_exact(&mut [0; 16]).await.unwrap();
    }
    // A fourth try would find the renderer down and leave the file preparing.
    drop(listener);
    let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "failed");
    assert_eq!(body["reason"], "failed");
    server.stop().await;
}

#[tokio::test]
async fn read_render_source_refuses_grant_of_ended_attempt() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, "archive.zip", b"PK").await;
    let first = renderer.call().await;
    let (ended_source, ended) = (first.source().to_owned(), first.grant().to_owned());
    first.answer(refusal(
        Answer::UNPROCESSABLE_ENTITY,
        "render.unrenderable",
        None,
    ));
    let second = renderer.call().await;
    let (source, grant) = (second.source().to_owned(), second.grant().to_owned());
    let (sources, _) = source.rsplit_once('/').unwrap();
    let wrong = "0".repeat(64);
    let unknown = format!("{sources}/{}", Uuid::now_v7());
    let malformed = format!("{sources}/not-an-attempt");
    for (address, bearer) in [
        (&ended_source, Some(&ended)),
        (&source, Some(&ended)),
        (&source, Some(&wrong)),
        (&source, None),
        (&unknown, Some(&grant)),
        (&malformed, Some(&grant)),
    ] {
        assert_refused(&server, address, bearer.map(String::as_str)).await;
    }
    let response = read(&server, &source, Some(&grant)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.bytes().await.unwrap(), b"PK".as_slice());
    second.answer(rendered(pack(JSON, &[("listing", b"{}")]), json!({})));
    let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "ready");
    assert_refused(&server, &source, Some(&grant)).await;
    server.stop().await;
}

#[tokio::test]
async fn render_preview_reads_failed_when_rendition_is_too_long_or_short() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    // A listing stops at 8 MB.
    let long = pack(JSON, &[("listing", &vec![0; 8_000_000])]);
    let mut short = pack(JSON, &[("listing", b"{}")]);
    short.pop();
    let cases = [
        ("long.zip", long),
        ("short.tar", short),
        // No bytes, and no facts saying the source plays.
        ("empty.mp3", Vec::new()),
    ];
    // The files go up together, so their attempts run at once.
    let mut files = Vec::new();
    for (name, _) in &cases {
        files.push(store_inline(&server, &agent, &task, name, b"PK").await);
    }
    // One attempt for the listing past its bound, three for each of the others.
    for _ in 0..7 {
        let call = renderer.call().await;
        let sent = &call.request["extension"];
        let (_, bytes) = cases
            .iter()
            .find(|(name, _)| name.rsplit_once('.').unwrap().1 == sent)
            .unwrap();
        let bytes = bytes.clone();
        call.answer(rendered(bytes, json!({})));
    }
    for ((name, _), file) in cases.iter().zip(files) {
        let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
        assert_eq!(body["state"], "failed", "{name}");
        assert_eq!(body["reason"], "failed", "{name}");
        assert_eq!(body["detail"], "preview failed", "{name}");
    }
    server.stop().await;
}

#[tokio::test]
async fn office_preview_leaves_out_text_when_unscanned() {
    let mut renderer = Renderer::start().await;
    let server = Server::start().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let document = store_inline(&server, &agent, &task, "notes.docx", b"PK").await;
    let sheet = store_inline(&server, &agent, &task, "figures.xlsx", b"PK").await;
    let id = document["id"].as_str().unwrap();
    let sheet_id = sheet["id"].as_str().unwrap();
    for file_id in [id, sheet_id] {
        assert_eq!(
            ready_state(&server, &browser, file_id).await["reason"],
            "no_preview"
        );
    }
    let directory = server.stop_gracefully().await;
    let server =
        Server::restart_configured(directory, |settings| renderer.configure(settings)).await;
    for _ in 0..2 {
        let call = renderer.call().await;
        let parts = if call.request["rendition_kind"] == "still" {
            STILL
        } else {
            PAGES
        };
        call.answer(rendered(pack(PNG, parts), json!({"pages":2})));
    }
    let body = ready_state(&server, &browser, id).await;
    assert_eq!(
        body["renditions"],
        json!([
            {"kind":"still","state":"ready","reason":null,"parts":3},
            {"kind":"pages","state":"ready","reason":null,"parts":2},
        ])
    );
    let response = preview_text(&server, &browser, id, "1").await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    let response = preview(&server, &browser, sheet_id, "1").await;
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["reason"], "no_preview");
    server.stop().await;
}

/// A renderer sidecar the test drives, one call at a time.
pub(crate) struct Renderer {
    url: String,
    calls: mpsc::UnboundedReceiver<Call>,
}

pub(crate) struct Call {
    pub(crate) request: Value,
    reply: oneshot::Sender<Response>,
}

impl Renderer {
    pub(crate) async fn start() -> Self {
        let (sender, calls) = mpsc::unbounded_channel();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let routes = Router::new()
            .route("/v1/renders", post(renders))
            .with_state(sender);
        tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        Self { url, calls }
    }

    /// A `lorebayd` that renders with this double, with a second account.
    pub(crate) async fn lorebayd(&self) -> Server {
        let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
        Server::configured_with_users(&users, |settings| self.configure(settings)).await
    }

    pub(crate) fn configure(&self, settings: &mut Value) {
        settings["previews"]["renderer_url"] = json!(self.url);
        settings["previews"]["grant_key"] = json!(KEY_1);
    }

    pub(crate) async fn call(&mut self) -> Call {
        timeout(TEST_TIMEOUT, self.calls.recv())
            .await
            .unwrap()
            .unwrap()
    }
}

impl Call {
    pub(crate) fn source(&self) -> &str {
        self.request["source"].as_str().unwrap()
    }

    pub(crate) fn grant(&self) -> &str {
        self.request["grant"].as_str().unwrap()
    }

    pub(crate) fn answer(self, response: Response) {
        self.reply.send(response).unwrap();
    }
}

async fn renders(
    State(calls): State<mpsc::UnboundedSender<Call>>,
    Json(request): Json<Value>,
) -> Response {
    let (reply, answered) = oneshot::channel();
    calls.send(Call { request, reply }).unwrap();
    answered.await.unwrap()
}

/// Checks what one of a PDF's two calls sends, reads its source and answers it.
async fn answer_pdf_call(server: &Server, call: Call) {
    let request = &call.request;
    let attempt = Uuid::parse_str(request["attempt_id"].as_str().unwrap()).unwrap();
    let still = request["rendition_kind"] == "still";
    let (rendition, bound, parts) = if still {
        ("still", 4_000_000, STILL)
    } else {
        ("pages", 100_000_000, PAGES)
    };
    let source = format!(
        "http://{}/render-sources/{attempt}",
        server.listener_addresses[2]
    );
    for (key, value) in [
        ("kind", json!("pdf")),
        ("file_kind", json!("pdf")),
        ("extension", json!("pdf")),
        ("size", json!(PDF.len())),
        ("rendition_kind", json!(rendition)),
        ("bound", json!(bound)),
        ("hidden_runs", json!([])),
        ("source", json!(source)),
    ] {
        assert_eq!(request[key], value, "{key}");
    }
    let response = read(server, call.source(), Some(call.grant())).await;
    assert_eq!(response.status(), StatusCode::OK);
    for (header, value) in [
        ("content-type", "application/octet-stream"),
        ("content-length", &PDF.len().to_string()),
        ("cache-control", "no-store"),
    ] {
        assert_eq!(response.headers()[header], value, "{header}");
    }
    assert_eq!(response.bytes().await.unwrap(), PDF);
    call.answer(rendered(pack(PNG, parts), json!({"pages":2})));
}

pub(crate) async fn read(server: &Server, source: &str, grant: Option<&str>) -> reqwest::Response {
    let request = server.client.get(source);
    let request = match grant {
        Some(grant) => request.bearer_auth(grant),
        None => request,
    };
    request.send().await.unwrap()
}

pub(crate) async fn assert_refused(server: &Server, source: &str, grant: Option<&str>) {
    let response = read(server, source, grant).await;
    let problem = assert_problem(response, StatusCode::FORBIDDEN, "render.grant_refused").await;
    assert_eq!(
        problem["detail"],
        "This render attempt can't read its source."
    );
    assert!(problem.get("exit_code").is_none(), "{problem}");
}

/// A rendition's pack of `parts`, in the documented form.
pub(crate) fn pack(media_type: &str, parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut offset = 0;
    let index: Vec<Value> = parts
        .iter()
        .map(|(name, bytes)| {
            let part = json!({"name":name,"type":media_type,"offset":offset,"length":bytes.len()});
            offset += bytes.len();
            part
        })
        .collect();
    let index = serde_json::to_vec(&json!({ "parts": index })).unwrap();
    let mut pack = b"LBRN".to_vec();
    pack.extend(u32::try_from(index.len()).unwrap().to_be_bytes());
    pack.extend(index);
    pack.extend(parts.iter().flat_map(|(_, bytes)| *bytes));
    pack
}

/// A finished render: the pack in chunks, then the facts trailer.
pub(crate) fn rendered(pack: Vec<u8>, facts: Value) -> Response {
    let mut trailers = HeaderMap::new();
    let facts = BASE64_URL_SAFE_NO_PAD.encode(facts.to_string());
    trailers.insert("lorebay-facts", facts.parse().unwrap());
    let chunks: Vec<_> = pack.chunks(65_536).map(<[u8]>::to_vec).collect();
    let body = Body::from_stream(stream::iter(chunks.into_iter().map(Ok::<_, Infallible>)))
        .with_trailers(ready(Some(Ok(trailers))));
    ([(TRAILER, "lorebay-facts")], Body::new(body)).into_response()
}

pub(crate) fn refusal(status: Answer, code: &str, reason: Option<&str>) -> Response {
    (status, Json(json!({"code":code,"reason":reason}))).into_response()
}
