use axum::body::Body;
use axum::http::StatusCode as Answer;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use base64::{Engine, prelude::BASE64_STANDARD};
use lorebay_types::sha256_hex;
use reqwest::{Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::accounts::account_stop::cli_login_in;
use crate::agents::agent_files::helpers::{prepare, registration};
use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, call,
    create_password_session_for, create_password_session_ok, list_page, namespace_space_path,
    request, request_body,
};
use crate::previews::{preview, preview_text, ready_state, rendition_state};
use crate::previews_renderer::{
    Call, JSON, PAGES, PNG, Renderer, STILL, assert_refused, pack, read, refusal, rendered,
};
use crate::tasks::helpers::SPACE;

pub(crate) fn extract_json(text: &str, hidden_runs: Value, places: Option<Vec<usize>>) -> Response {
    let payload = json!({
        "text": text,
        "text_sha256": sha256_hex(text),
        "hidden_runs": hidden_runs,
        "places": places,
    });
    (
        Answer::OK,
        [(CONTENT_TYPE, "application/json")],
        Body::from(serde_json::to_vec(&payload).unwrap()),
    )
        .into_response()
}

pub(crate) fn text_render_response(text: &str, hidden_runs: usize) -> Response {
    let part = serde_json::to_vec(&json!({
        "form": "lines",
        "language": null,
        "lines": [{"number": 1, "spans": [{"text": text, "marks": []}]}],
        "hidden_runs": hidden_runs,
        "cut": null,
    }))
    .unwrap();
    rendered(pack(JSON, &[("text", &part)]), json!({}))
}

fn table_render_response(cell: &str) -> Response {
    let part = serde_json::to_vec(&json!({
        "form": "table",
        "sheets": [{
            "name": "Sheet1",
            "rows_total": 1,
            "columns_total": 1,
            "rows": [[cell]],
        }],
        "cut": null,
        "hidden_runs": 0,
    }))
    .unwrap();
    rendered(pack(JSON, &[("text", &part)]), json!({"rows": 1, "columns": 1, "sheets": 1}))
}

async fn next_extract_call(renderer: &mut Renderer) -> Call {
    loop {
        let call = renderer.call().await;
        match call.request["rendition_kind"].as_str().unwrap() {
            "extract" => return call,
            "still" => call.answer(rendered(pack(PNG, STILL), json!({"pages": 1}))),
            "pages" => call.answer(rendered(pack(PNG, PAGES), json!({"pages": 1}))),
            _ => call.answer(text_render_response("Draft", 0)),
        }
    }
}

fn inline_body(name: &str, bytes: &[u8]) -> Value {
    json!({
        "name": name,
        "size": bytes.len(),
        "description": "Office file",
        "content": BASE64_STANDARD.encode(bytes),
        "encoding": "base64",
    })
}

fn agent_upload_req(server: &Server, agent: &Value, task: &Value, body: Value) -> RequestBuilder {
    let path = format!(
        "{}/tasks/{}/upload",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    server
        .client
        .post(format!("{}{path}", server.api_base()))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&body)
}

async fn person_upload_req(
    server: &Server,
    session: &Value,
    task: &Value,
    body: Value,
) -> RequestBuilder {
    let path = format!(
        "/v1/namespaces/{}/spaces/{}/tasks/{}/upload",
        server.team_id().await,
        server.space_id(),
        task["task_id"].as_str().unwrap()
    );
    server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap())
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&body)
}

async fn send_inline_clean(
    server: &Server,
    (agent, task): (&Value, &Value),
    (name, bytes): (&str, &[u8]),
    renderer: &mut Renderer,
    extract: Response,
) -> Value {
    let upload = tokio::spawn(agent_upload_req(server, agent, task, inline_body(name, bytes)).send());
    let call = renderer.call().await;
    assert_eq!(call.request["rendition_kind"], "extract");
    call.answer(extract);
    let response = upload.await.unwrap().unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

async fn short_wait_server(renderer: &Renderer) -> Server {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    Server::configured_with_users(&users, |settings| {
        renderer.configure(settings);
        settings["capacity"]["request_timeout"] = json!("2s");
    })
    .await
}

#[tokio::test]
async fn office_scan_reads_source_commits_and_delivers_text_renders() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let raw = b"PK-docx";
    let upload = tokio::spawn(agent_upload_req(&server, &agent, &task, inline_body("notes.docx", raw)).send());
    let extract_call = renderer.call().await;
    assert_eq!([&extract_call.request["kind"], &extract_call.request["file_kind"], &extract_call.request["extension"], &extract_call.request["rendition_kind"], &extract_call.request["size"]],
        [&json!("office"), &json!("document"), &json!("docx"), &json!("extract"), &json!(raw.len())]);
    assert!(extract_call.source().starts_with(&format!("http://{}/render-sources/stores/", server.listener_addresses[2])));
    let src = read(&server, extract_call.source(), Some(extract_call.grant())).await;
    assert_eq!((src.status(), src.headers()["content-type"].to_str().unwrap(), src.headers()["cache-control"].to_str().unwrap()),
        (StatusCode::OK, "application/octet-stream", "no-store"));
    assert_eq!(src.bytes().await.unwrap(), raw.as_slice());
    assert_refused(&server, extract_call.source(), None).await;
    let hidden = json!([{"start": 12, "end": 18, "kind": "hidden_style"}]);
    extract_call.answer(extract_json("Visible textSecret", hidden, Some(vec![0])));
    let saved: Value = upload.await.unwrap().unwrap().json().await.unwrap();
    assert_eq!(saved["scanned"], true);
    let read_file = call(&server, &agent, "get_file", json!({"file_id": saved["id"]})).await;
    assert_eq!((&read_file["text"], &read_file["hidden_runs"]), (&json!("Visible text"), &json!(1)));
    answer_document_renders(&mut renderer, &json!([{"start": 12, "end": 18}])).await;
    let ready = ready_state(&server, &browser, saved["id"].as_str().unwrap()).await;
    assert_eq!(ready["state"], "ready");
    let text = preview_text(&server, &browser, saved["id"].as_str().unwrap(), "1").await.json::<Value>().await.unwrap();
    assert_eq!((&text["lines"][0]["spans"][0]["text"], &text["hidden_runs"]), (&json!("Visible text"), &json!(1)));
    server.stop().await;
}

async fn answer_document_renders(renderer: &mut Renderer, expected_hidden: &Value) {
    for _ in 0..3 {
        let call = renderer.call().await;
        match call.request["rendition_kind"].as_str().unwrap() {
            "still" => call.answer(rendered(pack(PNG, STILL), json!({"pages": 1}))),
            "pages" => call.answer(rendered(pack(PNG, PAGES), json!({"pages": 1}))),
            _ => {
                assert_eq!(&call.request["hidden_runs"], expected_hidden);
                call.answer(text_render_response("Visible text", 1));
            }
        }
    }
}

#[tokio::test]
async fn office_scan_runs_when_release_previews_is_false() {
    let mut renderer = Renderer::start().await;
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |settings| {
        renderer.configure(settings);
        settings["release"]["previews"] = json!(false);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let saved = send_inline_clean(
        &server,
        (&agent, &task),
        ("notes.docx", b"PK"),
        &mut renderer,
        extract_json("Scanned with previews off", json!([]), Some(vec![0])),
    )
    .await;
    assert_eq!(saved["scanned"], true);
    let read_file = call(&server, &agent, "get_file", json!({"file_id": saved["id"]})).await;
    assert_eq!(read_file["text"], "Scanned with previews off");
    assert_problem(
        preview(&server, &browser, saved["id"].as_str().unwrap(), "1").await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn office_multipart_repeats_in_progress_until_extract_settles() {
    let mut renderer = Renderer::start().await;
    let server = short_wait_server(&renderer).await;
    let (_, agent, task) = prepare(&server).await;
    let start = registration(&server, &agent, SPACE, task["task_id"].as_str().unwrap(),
        json!({"name": "big.docx", "size": 4, "description": "Multipart"})).await;
    assert_eq!(start.status(), StatusCode::CREATED);
    let store: Value = start.json().await.unwrap();
    assert_eq!(store["state"], "open");
    let up = server.client.post(format!("{}&offset=0", store["upload"].as_str().unwrap()))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("content-type", "application/octet-stream").body(b"PK34".to_vec()).send().await.unwrap();
    assert_eq!(up.status(), StatusCode::OK);
    let key = Uuid::now_v7().to_string();
    let complete_url = format!("{}&sent=4", store["upload"].as_str().unwrap());
    let first = tokio::spawn(server.client.post(complete_url.clone()).bearer_auth(agent["access_token"].as_str().unwrap()).header("Idempotency-Key", &key).send());
    let call = renderer.call().await;
    let resp1 = first.await.unwrap().unwrap();
    assert_eq!((resp1.status(), resp1.headers()["retry-after"].to_str().unwrap()), (StatusCode::SERVICE_UNAVAILABLE, "1"));
    assert_eq!(resp1.json::<Value>().await.unwrap()["code"], "idempotency.in_progress");
    call.answer(extract_json("Multipart clean", json!([]), Some(vec![0])));
    let resp2 = server.client.post(complete_url).bearer_auth(agent["access_token"].as_str().unwrap()).header("Idempotency-Key", &key).send().await.unwrap();
    assert_eq!(resp2.status(), StatusCode::CREATED);
    assert_eq!(resp2.json::<Value>().await.unwrap()["scanned"], true);
    server.stop().await;
}

enum ExtractReply<'a> {
    Error(&'a str, Option<&'a str>),
    Json(Response),
}

async fn expect_inline_refusal(
    server: &Server,
    (agent, task): (&Value, &Value),
    (name, bytes): (&str, &[u8]),
    renderer: &mut Renderer,
    (reply, expected_code, detail_part, tries): (ExtractReply<'_>, &str, &str, usize),
) {
    let upload = tokio::spawn(agent_upload_req(server, agent, task, inline_body(name, bytes)).send());
    let mut once = Some(reply);
    for _ in 0..tries {
        let call = renderer.call().await;
        match once.take() {
            Some(ExtractReply::Json(response)) => {
                call.answer(response);
                break;
            }
            Some(ExtractReply::Error(code, reason)) => {
                call.answer(refusal(Answer::UNPROCESSABLE_ENTITY, code, reason));
                once = Some(ExtractReply::Error(code, reason));
            }
            None => break,
        }
    }
    let problem = assert_problem(upload.await.unwrap().unwrap(), StatusCode::UNPROCESSABLE_ENTITY, expected_code).await;
    assert!(problem["detail"].as_str().unwrap().contains(detail_part), "{problem}");
}

#[tokio::test]
async fn office_refuses_secret_in_extracted_hidden_rtf_and_unfinished_errors() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    expect_inline_refusal(&server, (&agent, &task), ("sec.docx", b"PK"), &mut renderer,
        (ExtractReply::Json(extract_json("Page 1\npassword=secret12", json!([]), Some(vec![0, 7]))), "file.secret_found", "page 2", 1)).await;
    expect_inline_refusal(&server, (&agent, &task), ("hid.docx", b"PK"), &mut renderer,
        (ExtractReply::Json(extract_json("Clean password=secret12", json!([{"start":6,"end":23,"kind":"hidden_style"}]), Some(vec![0]))), "file.secret_found", "page 1", 1)).await;
    expect_inline_refusal(&server, (&agent, &task), ("raw.rtf", b"clean\npassword=secret12"), &mut renderer,
        (ExtractReply::Json(extract_json("Clean text", json!([]), Some(vec![0]))), "file.secret_found", "line 2", 1)).await;
    expect_inline_refusal(&server, (&agent, &task), ("lock.docx", b"PK"), &mut renderer,
        (ExtractReply::Error("render.unrenderable", Some("password_protected")), "file.scan_unfinished", "encrypted", 3)).await;
    expect_inline_refusal(&server, (&agent, &task), ("huge.docx", b"PK"), &mut renderer,
        (ExtractReply::Error("render.unrenderable", Some("source_too_large")), "file.scan_unfinished", "huge.docx", 1)).await;
    server.stop().await;
}

#[tokio::test]
async fn office_text_rendition_caps_hidden_runs_over_10k_without_blocking_pages() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let runs: Vec<Value> = (0..10_001)
        .map(|i| json!({"start": i * 2, "end": i * 2 + 1, "kind": "hidden_style"}))
        .collect();
    let text = "ab".repeat(10_001);
    let saved = send_inline_clean(&server, (&agent, &task), ("many.docx", b"PK"), &mut renderer,
        extract_json(&text, Value::Array(runs), Some(vec![0]))).await;
    let read = call(&server, &agent, "get_file", json!({"file_id": saved["id"]})).await;
    assert_eq!(read["hidden_runs"], 10_001);
    for _ in 0..2 {
        let call = renderer.call().await;
        match call.request["rendition_kind"].as_str().unwrap() {
            "still" => call.answer(rendered(pack(PNG, STILL), json!({"pages": 1}))),
            "pages" => call.answer(rendered(pack(PNG, PAGES), json!({"pages": 1}))),
            other => panic!("unexpected rendition: {other}"),
        }
    }
    let file_id = saved["id"].as_str().unwrap();
    rendition_state(&server, &browser, file_id, ("still", "ready")).await;
    let body = rendition_state(&server, &browser, file_id, ("pages", "ready")).await;
    assert_eq!(
        body["renditions"],
        json!([
            {"kind":"still","state":"ready","reason":null,"parts":3},
            {"kind":"pages","state":"ready","reason":null,"parts":2},
            {"kind":"text","state":"failed","reason":"failed","parts":0},
        ])
    );
    server.stop().await;
}

#[tokio::test]
async fn office_scan_and_render_cover_slides_and_spreadsheet_formats() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let slides = send_inline_clean(&server, (&agent, &task), ("deck.pptx", b"PK"), &mut renderer,
        extract_json("Slide one", json!([]), Some(vec![0]))).await;
    for _ in 0..3 {
        let c = renderer.call().await;
        assert_eq!(c.request["file_kind"], "slides");
        match c.request["rendition_kind"].as_str().unwrap() {
            "still" => c.answer(rendered(pack(PNG, STILL), json!({"pages": 1}))),
            "pages" => c.answer(rendered(pack(PNG, PAGES), json!({"pages": 1}))),
            _ => c.answer(text_render_response("Slide one", 0)),
        }
    }
    assert_eq!(ready_state(&server, &browser, slides["id"].as_str().unwrap()).await["state"], "ready");
    let sheet = send_inline_clean(&server, (&agent, &task), ("sheet.xlsx", b"PK"), &mut renderer,
        extract_json("Cell A1", json!([]), Some(vec![0]))).await;
    let c = renderer.call().await;
    assert_eq!((&c.request["file_kind"], &c.request["rendition_kind"]), (&json!("spreadsheet"), &json!("text")));
    c.answer(table_render_response("Cell A1"));
    assert_eq!(ready_state(&server, &browser, sheet["id"].as_str().unwrap()).await["state"], "ready");
    let txt = preview_text(&server, &browser, sheet["id"].as_str().unwrap(), "1").await.json::<Value>().await.unwrap();
    assert_eq!(txt["sheets"][0]["rows"][0][0], "Cell A1");
    server.stop().await;
}

#[tokio::test]
async fn person_browser_and_cli_office_uploads_settle_draft_final_and_secret() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let cli = cli_login_in(&server, &browser, "team").await;
    let web_req = person_upload_req(&server, &browser, &task, inline_body("web.docx", b"PK")).await;
    let web_up = tokio::spawn(web_req.send());
    next_extract_call(&mut renderer).await.answer(extract_json("Web draft", json!([]), Some(vec![0])));
    let web_resp = web_up.await.unwrap().unwrap();
    assert_eq!(web_resp.status(), StatusCode::CREATED);
    let web_saved: Value = web_resp.json().await.unwrap();
    assert_eq!(web_saved["state"], "draft", "{web_saved}");
    let cli_url = format!("{}{}/tasks/{}/upload", server.api_base(), namespace_space_path(SPACE), task["task_id"].as_str().unwrap());
    let cli_up = tokio::spawn(server.client.post(cli_url).bearer_auth(cli["access_token"].as_str().unwrap())
        .header("Idempotency-Key", Uuid::now_v7().to_string()).json(&inline_body("cli.docx", b"PK")).send());
    next_extract_call(&mut renderer).await.answer(extract_json("Cli draft", json!([]), Some(vec![0])));
    let cli_resp = cli_up.await.unwrap().unwrap();
    assert_eq!(cli_resp.status(), StatusCode::CREATED);
    let cli_saved: Value = cli_resp.json().await.unwrap();
    assert_eq!(cli_saved["state"], "draft", "{cli_saved}");
    let bad_req = person_upload_req(&server, &browser, &task, inline_body("bad.docx", b"PK")).await;
    let bad_up = tokio::spawn(bad_req.send());
    next_extract_call(&mut renderer).await.answer(extract_json("password=secret12", json!([]), Some(vec![0])));
    assert_problem(bad_up.await.unwrap().unwrap(), StatusCode::UNPROCESSABLE_ENTITY, "file.secret_found").await;
    assert_eq!(call(&server, &agent, "get_file", json!({"file_id": cli_saved["id"]})).await["text"], "Cli draft");
    let finish_path = format!("{}/tasks/{}/finish", namespace_space_path(SPACE), task["task_id"].as_str().unwrap());
    let done = request(&server, &agent, Method::POST, &finish_path, json!({"state":"done","result":{"headline":"Done"}})).await;
    assert_eq!(done.status(), StatusCode::OK);
    for id in [&web_saved["id"], &cli_saved["id"]] {
        assert_eq!(call(&server, &agent, "get_file", json!({"file_id": id})).await["state"], "final");
    }
    server.stop().await;
}

#[tokio::test]
async fn render_store_source_checks_live_attempt_and_post_commit() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let upload = tokio::spawn(agent_upload_req(&server, &agent, &task, inline_body("notes.docx", b"PK")).send());
    let call = renderer.call().await;
    let source = call.source().to_owned();
    let grant = call.grant().to_owned();
    assert_eq!(read(&server, &source, Some(&grant)).await.status(), StatusCode::OK);
    assert_refused(&server, &source, Some("wrong")).await;
    call.answer(extract_json("Committed", json!([]), Some(vec![0])));
    assert_eq!(upload.await.unwrap().unwrap().status(), StatusCode::CREATED);
    assert_refused(&server, &source, Some(&grant)).await;
    server.stop().await;
}

#[tokio::test]
async fn person_sign_out_mid_scan_aborts_office_upload_cleanly() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let req = person_upload_req(&server, &browser, &task, inline_body("out.docx", b"PK")).await;
    let upload = tokio::spawn(req.send());
    let call = renderer.call().await;
    let sign_out = server.internal(Method::DELETE, "/v1/sign-in", "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap()).send().await.unwrap();
    assert_eq!(sign_out.status(), StatusCode::OK);
    call.answer(extract_json("Clean after sign out", json!([]), Some(vec![0])));
    assert_eq!(upload.await.unwrap().unwrap().status(), StatusCode::UNAUTHORIZED);
    let files = list_page(&server, &agent, &format!("{}/files", namespace_space_path(SPACE)), &[]).await;
    assert_eq!(files["items"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn person_demoted_to_viewer_mid_scan_aborts_office_upload() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (owner, agent, task) = prepare(&server).await;
    let members = format!("{}/members", namespace_space_path(SPACE));
    assert_eq!(request(&server, &owner, Method::POST, &members, json!({"person": "bob", "role": "contributor"})).await.status(), StatusCode::CREATED);
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let req = person_upload_req(&server, &bob, &task, inline_body("demote.docx", b"PK")).await;
    let upload = tokio::spawn(req.send());
    let call = renderer.call().await;
    let demote = request(&server, &owner, Method::PATCH, &format!("{members}/bob"), json!({"role": "viewer", "confirm": true})).await;
    assert_eq!(demote.status(), StatusCode::OK);
    call.answer(extract_json("Clean after demotion", json!([]), Some(vec![0])));
    assert_problem(upload.await.unwrap().unwrap(), StatusCode::FORBIDDEN, "access.role_not_allowed").await;
    let files = list_page(&server, &agent, &format!("{}/files", namespace_space_path(SPACE)), &[]).await;
    assert_eq!(files["items"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn person_office_upload_name_taken_mid_scan_refuses_cleanly() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let req = person_upload_req(&server, &browser, &task, inline_body("taken.docx", b"PK")).await;
    let person_up = tokio::spawn(req.send());
    let person_call = renderer.call().await;
    let agent_up = tokio::spawn(agent_upload_req(&server, &agent, &task, inline_body("taken.docx", b"PK")).send());
    let agent_call = renderer.call().await;
    agent_call.answer(extract_json("Agent first", json!([]), Some(vec![0])));
    assert_eq!(agent_up.await.unwrap().unwrap().status(), StatusCode::CREATED);
    person_call.answer(extract_json("Person second", json!([]), Some(vec![0])));
    assert_problem(person_up.await.unwrap().unwrap(), StatusCode::CONFLICT, "file.store_name_taken").await;
    server.stop().await;
}

#[tokio::test]
async fn mcp_upload_file_returns_in_progress_and_retries_without_reuploading_part() {
    let mut renderer = Renderer::start().await;
    let server = short_wait_server(&renderer).await;
    let (_, agent, task) = prepare(&server).await;
    let k1 = Uuid::now_v7().to_string();
    let args = json!({"task_id": task["task_id"], "name": "mcp.docx", "description": "Office MCP", "size": 2, "content": BASE64_STANDARD.encode(b"PK"), "encoding": "base64", "idempotency_key": k1});
    let url = format!("http://{}{}", server.address, server.mcp_path().await);
    let mut body = request_body("tools/call", NEWEST_VERSION);
    body["params"]["name"] = json!("upload_file");
    body["params"]["arguments"] = args;
    let first = tokio::spawn(server.client.post(&url).bearer_auth(agent["access_token"].as_str().unwrap())
        .header("accept", "application/json, text/event-stream").header("mcp-protocol-version", NEWEST_VERSION)
        .header("mcp-method", "tools/call").header("mcp-name", "upload_file").json(&body).send());
    let call = renderer.call().await;
    let res1: Value = first.await.unwrap().unwrap().json().await.unwrap();
    assert_eq!(res1["result"]["structuredContent"]["code"], "idempotency.in_progress");
    let second = tokio::spawn(server.client.post(&url).bearer_auth(agent["access_token"].as_str().unwrap())
        .header("accept", "application/json, text/event-stream").header("mcp-protocol-version", NEWEST_VERSION)
        .header("mcp-method", "tools/call").header("mcp-name", "upload_file").json(&body).send());
    call.answer(extract_json("MCP retried cleanly", json!([]), Some(vec![0])));
    let res2: Value = second.await.unwrap().unwrap().json().await.unwrap();
    assert_eq!(res2["result"]["isError"], false);
    assert_eq!(res2["result"]["structuredContent"]["scanned"], true);
    server.stop().await;
}
