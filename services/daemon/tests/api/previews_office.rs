use axum::body::Body;
use axum::http::StatusCode as Answer;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use base64::{Engine, prelude::BASE64_STANDARD};
use lorebay_types::sha256_hex;
use reqwest::{Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use tokio::time::{Duration, sleep, timeout};
use uuid::Uuid;

use crate::accounts::account_stop::cli_login_in;
use crate::agents::agent_files::helpers::{prepare, registration};
use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, STARTUP_TIMEOUT, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME,
    assert_problem, call, create_password_session_for, create_password_session_ok, list_page,
    namespace_space_path, request, request_body,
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
    rendered(
        pack(JSON, &[("text", &part)]),
        json!({"rows": 1, "columns": 1, "sheets": 1}),
    )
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

fn agent_upload_req(
    server: &Server,
    (agent, task): (&Value, &Value),
    key: &str,
    body: Value,
) -> RequestBuilder {
    let path = format!(
        "{}/tasks/{}/upload",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    server
        .client
        .post(format!("{}{path}", server.api_base()))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("Idempotency-Key", key)
        .json(&body)
}

async fn person_upload_req(
    server: &Server,
    (session, task): (&Value, &Value),
    key: &str,
    body: Value,
    internal: bool,
) -> RequestBuilder {
    let path = if internal {
        format!(
            "/v1/namespaces/{}/spaces/{}/tasks/{}/upload",
            server.team_id().await,
            server.space_id(),
            task["task_id"].as_str().unwrap()
        )
    } else {
        format!(
            "{}/tasks/{}/upload",
            namespace_space_path(SPACE),
            task["task_id"].as_str().unwrap()
        )
    };
    let req = if internal {
        server.internal(Method::POST, &path, "127.0.0.1")
    } else {
        server.client.post(format!("{}{path}", server.api_base()))
    };
    req.bearer_auth(session["access_token"].as_str().unwrap())
        .header("Idempotency-Key", key)
        .json(&body)
}

async fn send_inline_clean(
    server: &Server,
    (agent, task): (&Value, &Value),
    (name, bytes): (&str, &[u8]),
    renderer: &mut Renderer,
    extract: Response,
) -> Value {
    let key = Uuid::now_v7().to_string();
    let req = agent_upload_req(server, (agent, task), &key, inline_body(name, bytes));
    let upload = tokio::spawn(req.send());
    let call = renderer.call().await;
    assert_eq!(call.request["rendition_kind"], "extract");
    call.answer(extract);
    let response = upload.await.unwrap().unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

async fn report_until_settled<F>(mut make_req: F) -> reqwest::Response
where
    F: FnMut() -> RequestBuilder,
{
    timeout(STARTUP_TIMEOUT, async {
        loop {
            let resp = make_req().send().await.unwrap();
            if resp.status() != StatusCode::SERVICE_UNAVAILABLE {
                return resp;
            }
            let body: Value = resp.json().await.unwrap();
            let code = body["code"].as_str().unwrap_or_default();
            assert!(
                matches!(code, "idempotency.in_progress" | "server.timeout"),
                "{body}"
            );
        }
    })
    .await
    .expect("Office Web API upload did not settle before the overall deadline")
}

async fn mcp_until_settled(server: &Server, agent: &Value, args: Value) -> Value {
    let url = format!("http://{}{}", server.address, server.mcp_path().await);
    let mut body = request_body("tools/call", NEWEST_VERSION);
    body["params"]["name"] = json!("upload_file");
    body["params"]["arguments"] = args;
    timeout(STARTUP_TIMEOUT, async {
        loop {
            let resp = server
                .client
                .post(&url)
                .bearer_auth(agent["access_token"].as_str().unwrap())
                .header("accept", "application/json, text/event-stream")
                .header("mcp-protocol-version", NEWEST_VERSION)
                .header("mcp-method", "tools/call")
                .header("mcp-name", "upload_file")
                .json(&body)
                .send()
                .await
                .unwrap();
            if resp.status() == StatusCode::SERVICE_UNAVAILABLE {
                let err: Value = resp.json().await.unwrap();
                assert_eq!(err["code"], "server.timeout");
                continue;
            }
            let value: Value = resp.json().await.unwrap();
            if value["result"]["isError"] == true
                && value["result"]["structuredContent"]["code"] == "idempotency.in_progress"
            {
                continue;
            }
            return value;
        }
    })
    .await
    .expect("Office MCP upload did not settle before the overall deadline")
}

async fn wait_grant_revoked(server: &Server, source: &str, grant: &str) {
    timeout(TEST_TIMEOUT, async {
        loop {
            let resp = read(server, source, Some(grant)).await;
            if resp.status() == StatusCode::FORBIDDEN {
                let problem =
                    assert_problem(resp, StatusCode::FORBIDDEN, "render.grant_refused").await;
                assert!(problem.get("exit_code").is_none(), "{problem}");
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn upload_file_commits_office_file_after_extract() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let raw = b"PK-docx";
    let key = Uuid::now_v7().to_string();
    let req = agent_upload_req(
        &server,
        (&agent, &task),
        &key,
        inline_body("notes.docx", raw),
    );
    let upload = tokio::spawn(req.send());
    let extract_call = renderer.call().await;
    assert_extract_request_and_source(&server, &extract_call, raw).await;
    let hidden = json!([
        {"start": 7, "end": 12, "kind": "background_color"},
        {"start": 12, "end": 18, "kind": "hidden_style"},
    ]);
    extract_call.answer(extract_json("VisibleBgTxtSecret", hidden, Some(vec![0])));
    let saved: Value = upload.await.unwrap().unwrap().json().await.unwrap();
    assert_eq!(saved["scanned"], true);
    let read_file = call(&server, &agent, "get_file", json!({"file_id": saved["id"]})).await;
    assert_eq!(
        (&read_file["text"], &read_file["hidden_runs"]),
        (&json!("Visible"), &json!(2))
    );
    answer_document_renders(&mut renderer, &json!([{"start": 7, "end": 18}])).await;
    assert_eq!(
        ready_state(&server, &browser, saved["id"].as_str().unwrap()).await["state"],
        "ready"
    );
    let text = preview_text(&server, &browser, saved["id"].as_str().unwrap(), "1")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        (&text["lines"][0]["spans"][0]["text"], &text["hidden_runs"]),
        (&json!("Visible"), &json!(2))
    );
    server.stop().await;
}

async fn assert_extract_request_and_source(server: &Server, call: &Call, raw: &[u8]) {
    assert_eq!(
        [
            &call.request["kind"],
            &call.request["file_kind"],
            &call.request["extension"],
            &call.request["rendition_kind"],
            &call.request["size"]
        ],
        [
            &json!("office"),
            &json!("document"),
            &json!("docx"),
            &json!("extract"),
            &json!(raw.len())
        ]
    );
    assert!(call.source().starts_with(&format!(
        "http://{}/render-sources/stores/",
        server.listener_addresses[2]
    )));
    let src = read(server, call.source(), Some(call.grant())).await;
    assert_eq!(
        (
            src.status(),
            src.headers()["content-type"].to_str().unwrap(),
            src.headers()["cache-control"].to_str().unwrap()
        ),
        (StatusCode::OK, "application/octet-stream", "no-store")
    );
    assert_eq!(src.bytes().await.unwrap(), raw);
    assert_refused(server, call.source(), None).await;
}

async fn answer_document_renders(renderer: &mut Renderer, expected_hidden: &Value) {
    for _ in 0..3 {
        let call = renderer.call().await;
        match call.request["rendition_kind"].as_str().unwrap() {
            "still" => call.answer(rendered(pack(PNG, STILL), json!({"pages": 1}))),
            "pages" => call.answer(rendered(pack(PNG, PAGES), json!({"pages": 1}))),
            _ => {
                assert_eq!(&call.request["hidden_runs"], expected_hidden);
                call.answer(text_render_response("Visible", 2));
            }
        }
    }
}

#[tokio::test]
async fn upload_file_scans_office_file_when_previews_are_off() {
    let mut renderer = Renderer::start().await;
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |settings| {
        renderer.configure(settings);
        settings["release"]["previews"] = json!(false);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let key = Uuid::now_v7().to_string();
    let req = agent_upload_req(
        &server,
        (&agent, &task),
        &key,
        inline_body("notes.docx", b"PK"),
    );
    let upload = tokio::spawn(req.send());
    let extract_call = renderer.call().await;
    let src = read(&server, extract_call.source(), Some(extract_call.grant())).await;
    assert_eq!(src.status(), StatusCode::OK);
    assert_eq!(src.bytes().await.unwrap(), b"PK".as_slice());
    extract_call.answer(extract_json(
        "Scanned with previews off",
        json!([]),
        Some(vec![0]),
    ));
    let saved: Value = upload.await.unwrap().unwrap().json().await.unwrap();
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
async fn upload_file_refuses_office_file_when_text_holds_secret() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    for (name, raw, text, runs, places, place_word) in secret_cases() {
        let extract = extract_json(text, runs, places);
        assert_secret_refusal_case(
            &server,
            (&agent, &task),
            &mut renderer,
            (name, raw, place_word),
            extract,
        )
        .await;
    }
    let files_path = format!("{}/files", namespace_space_path(SPACE));
    assert_eq!(
        list_page(&server, &agent, &files_path, &[]).await["items"],
        json!([])
    );
    server.stop().await;
}

type SecretCase = (
    &'static str,
    &'static [u8],
    &'static str,
    Value,
    Option<Vec<usize>>,
    &'static str,
);

fn secret_cases() -> [SecretCase; 5] {
    [
        (
            "sec.docx",
            b"PK",
            "Page 1\npassword=secret12",
            json!([]),
            Some(vec![0, 7]),
            "page 2",
        ),
        (
            "no_places.docx",
            b"PK",
            "line1\npassword=secret12",
            json!([]),
            None,
            "line 2",
        ),
        (
            "before.docx",
            b"PK",
            "password=secret12\nPage 1",
            json!([]),
            Some(vec![18]),
            "line 1",
        ),
        (
            "hid.docx",
            b"PK",
            "Clean password=secret12",
            json!([{"start":6,"end":23,"kind":"hidden_style"}]),
            Some(vec![0]),
            "page 1",
        ),
        (
            "raw.rtf",
            b"clean\npassword=secret12",
            "Clean text",
            json!([]),
            Some(vec![0]),
            "line 2",
        ),
    ]
}

async fn assert_secret_refusal_case(
    server: &Server,
    agent_task: (&Value, &Value),
    renderer: &mut Renderer,
    (name, raw, place_word): (&str, &[u8], &str),
    extract: Response,
) {
    let key = Uuid::now_v7().to_string();
    let upload =
        tokio::spawn(agent_upload_req(server, agent_task, &key, inline_body(name, raw)).send());
    renderer.call().await.answer(extract);
    let problem = assert_problem(
        upload.await.unwrap().unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "file.secret_found",
    )
    .await;
    let detail = problem["detail"].as_str().unwrap();
    assert!(
        detail.contains(place_word) && !detail.contains("secret12"),
        "{problem}"
    );
    let repeat = agent_upload_req(server, agent_task, &key, inline_body(name, raw))
        .send()
        .await
        .unwrap();
    assert_problem(
        repeat,
        StatusCode::UNPROCESSABLE_ENTITY,
        "file.secret_found",
    )
    .await;
}

#[tokio::test]
async fn upload_file_settles_office_file_after_failed_attempts() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let mut uploads: Vec<_> = ["fail.doc", "lock.docx", "huge.odt", "busy.fodt"]
        .into_iter()
        .map(|name| {
            let key = Uuid::now_v7().to_string();
            tokio::spawn(
                agent_upload_req(&server, (&agent, &task), &key, inline_body(name, b"PK")).send(),
            )
        })
        .collect();
    let counts = drive_failure_attempts(&mut renderer).await;
    assert_eq!(counts, [3, 3, 3, 5]);
    for (i, expected_part) in [(0, "fail.doc"), (1, "encrypted"), (2, "huge.odt")] {
        let p = assert_problem(
            uploads.remove(0).await.unwrap().unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "file.scan_unfinished",
        )
        .await;
        assert!(
            p["detail"].as_str().unwrap().contains(expected_part),
            "{i}: {p}"
        );
    }
    let ok: Value = uploads
        .remove(0)
        .await
        .unwrap()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ok["scanned"], true);
    server.stop().await;
}

async fn drive_failure_attempts(renderer: &mut Renderer) -> [usize; 4] {
    let mut counts = [0_usize; 4];
    while counts[0] < 3 || counts[1] < 3 || counts[2] < 3 || counts[3] < 5 {
        let call = renderer.call().await;
        match call.request["extension"].as_str().unwrap() {
            "doc" => {
                counts[0] += 1;
                call.answer(refusal(
                    Answer::INTERNAL_SERVER_ERROR,
                    "render.unrenderable",
                    None,
                ));
            }
            "docx" => {
                counts[1] += 1;
                call.answer(refusal(
                    Answer::UNPROCESSABLE_ENTITY,
                    "render.unrenderable",
                    Some("password_protected"),
                ));
            }
            "odt" => {
                counts[2] += 1;
                call.answer(refusal(
                    Answer::UNPROCESSABLE_ENTITY,
                    "render.unrenderable",
                    Some("source_too_large"),
                ));
            }
            "fodt" => {
                counts[3] += 1;
                if counts[3] <= 4 {
                    call.answer(refusal(Answer::SERVICE_UNAVAILABLE, "render.busy", None));
                } else {
                    call.answer(extract_json(
                        "Clean after 4 busies",
                        json!([]),
                        Some(vec![0]),
                    ));
                }
            }
            other => assert_eq!(other, "doc"),
        }
    }
    counts
}

#[tokio::test]
async fn upload_file_keeps_one_version_when_office_call_is_repeated() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    repeat_streamed_office(&server, &agent, &task, &mut renderer).await;
    repeat_inline_web_office(&server, &agent, &task, &mut renderer).await;
    repeat_inline_mcp_office(&server, &agent, &task, &mut renderer).await;
    let task_view = call(
        &server,
        &agent,
        "get_task",
        json!({"task_id": task["task_id"]}),
    )
    .await;
    let files = task_view["files"].as_array().unwrap();
    assert_eq!(files.len(), 3, "{task_view}");
    for item in files {
        assert_eq!(item["version"], 1);
    }
    server.stop().await;
}

async fn repeat_streamed_office(
    server: &Server,
    agent: &Value,
    task: &Value,
    renderer: &mut Renderer,
) {
    let store: Value = registration(
        server,
        agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name": "stream.docx", "size": 2, "description": "Stream"}),
    )
    .await
    .json()
    .await
    .unwrap();
    server
        .client
        .post(format!("{}&offset=0", store["upload"].as_str().unwrap()))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("content-type", "application/octet-stream")
        .body(b"PK".to_vec())
        .send()
        .await
        .unwrap();
    let key = Uuid::now_v7().to_string();
    let url = format!("{}&sent=2", store["upload"].as_str().unwrap());
    let first = tokio::spawn(
        server
            .client
            .post(&url)
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("Idempotency-Key", &key)
            .send(),
    );
    let call = next_extract_call(renderer).await;
    first.abort();
    call.answer(extract_json("Stream repeat", json!([]), Some(vec![0])));
    let resp = report_until_settled(|| {
        server
            .client
            .post(&url)
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("Idempotency-Key", &key)
    })
    .await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    assert_eq!(resp.json::<Value>().await.unwrap()["version"], 1);
}

async fn repeat_inline_web_office(
    server: &Server,
    agent: &Value,
    task: &Value,
    renderer: &mut Renderer,
) {
    let key = Uuid::now_v7().to_string();
    let body = inline_body("inline.docx", b"PK");
    let first = tokio::spawn(agent_upload_req(server, (agent, task), &key, body.clone()).send());
    let call = next_extract_call(renderer).await;
    first.abort();
    call.answer(extract_json("Inline repeat", json!([]), Some(vec![0])));
    let resp =
        report_until_settled(|| agent_upload_req(server, (agent, task), &key, body.clone())).await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    assert_eq!(resp.json::<Value>().await.unwrap()["version"], 1);
}

async fn repeat_inline_mcp_office(
    server: &Server,
    agent: &Value,
    task: &Value,
    renderer: &mut Renderer,
) {
    let k1 = Uuid::now_v7().to_string();
    let args = json!({"task_id": task["task_id"], "name": "mcp.docx", "description": "MCP",
        "size": 2, "content": BASE64_STANDARD.encode(b"PK"), "encoding": "base64", "idempotency_key": k1});
    let url = format!("http://{}{}", server.address, server.mcp_path().await);
    let mut body = request_body("tools/call", NEWEST_VERSION);
    body["params"]["name"] = json!("upload_file");
    body["params"]["arguments"] = args.clone();
    let first = tokio::spawn(
        server
            .client
            .post(&url)
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", NEWEST_VERSION)
            .header("mcp-method", "tools/call")
            .header("mcp-name", "upload_file")
            .json(&body)
            .send(),
    );
    let call = next_extract_call(renderer).await;
    first.abort();
    call.answer(extract_json(
        "MCP retried cleanly",
        json!([]),
        Some(vec![0]),
    ));
    let res2 = mcp_until_settled(server, agent, args).await;
    assert_eq!(res2["result"]["isError"], false);
    assert_eq!(res2["result"]["structuredContent"]["scanned"], true);
}

#[tokio::test]
async fn read_store_source_refuses_grant_when_not_current() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let k1 = Uuid::now_v7().to_string();
    let k2 = Uuid::now_v7().to_string();
    let up1 = tokio::spawn(
        agent_upload_req(&server, (&agent, &task), &k1, inline_body("a.docx", b"PK")).send(),
    );
    let call1 = next_extract_call(&mut renderer).await;
    let (src1, grant1) = (call1.source().to_owned(), call1.grant().to_owned());
    assert_refused(&server, &src1, Some("wrong")).await;
    let up2 = tokio::spawn(
        agent_upload_req(&server, (&agent, &task), &k2, inline_body("b.docx", b"PK")).send(),
    );
    let call_b = loop {
        let c = next_extract_call(&mut renderer).await;
        if c.source() != src1 {
            break c;
        }
        c.answer(extract_json("unexpected", json!([]), Some(vec![0])));
    };
    assert_refused(&server, &src1, Some(call_b.grant())).await;
    call_b.answer(extract_json("Store B", json!([]), Some(vec![0])));
    assert_eq!(up2.await.unwrap().unwrap().status(), StatusCode::CREATED);
    call1.answer(refusal(
        Answer::INTERNAL_SERVER_ERROR,
        "render.unrenderable",
        None,
    ));
    let call2 = next_extract_call(&mut renderer).await;
    let grant2 = call2.grant().to_owned();
    assert_refused(&server, &src1, Some(&grant1)).await;
    assert_eq!(
        read(&server, &src1, Some(&grant2)).await.status(),
        StatusCode::OK
    );
    call2.answer(extract_json("Committed", json!([]), Some(vec![0])));
    assert_eq!(up1.await.unwrap().unwrap().status(), StatusCode::CREATED);
    assert_refused(&server, &src1, Some(&grant2)).await;
    server.stop().await;
}

#[tokio::test]
async fn office_preview_text_sends_hidden_runs() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let runs_overlap =
        json!([{"start":0,"end":4,"kind":"hidden_style"},{"start":2,"end":6,"kind":"off_page"}]);
    assert_xlsx_text_runs(
        (&server, &browser),
        (&agent, &task),
        &mut renderer,
        (
            "join.xlsx",
            "ABCDEFG",
            runs_overlap,
            json!([{"start":0,"end":6}]),
            true,
            "G",
        ),
    )
    .await;
    assert_xlsx_text_runs(
        (&server, &browser),
        (&agent, &task),
        &mut renderer,
        (
            "plain.xlsx",
            "Cell A1",
            json!([]),
            json!([]),
            false,
            "Cell A1",
        ),
    )
    .await;
    let many_runs: Vec<Value> = (0..10_001)
        .map(|i| json!({"start": i * 2, "end": i * 2 + 1, "kind": "hidden_style"}))
        .collect();
    let s3 = send_inline_clean(
        &server,
        (&agent, &task),
        ("many.xlsx", b"PK"),
        &mut renderer,
        extract_json(&"ab".repeat(10_001), Value::Array(many_runs), Some(vec![0])),
    )
    .await;
    let body = rendition_state(
        &server,
        &browser,
        s3["id"].as_str().unwrap(),
        ("text", "failed"),
    )
    .await;
    assert_eq!(body["renditions"][0]["state"], "failed");
    assert_over_10k_docx_keeps_visual_renditions(&server, &browser, (&agent, &task), &mut renderer)
        .await;
    server.stop().await;
}

async fn assert_xlsx_text_runs(
    (server, browser): (&Server, &Value),
    agent_task: (&Value, &Value),
    renderer: &mut Renderer,
    (name, text, runs, expected_runs, expect_hash, cell): (&str, &str, Value, Value, bool, &str),
) {
    let saved = send_inline_clean(
        server,
        agent_task,
        (name, b"PK"),
        renderer,
        extract_json(text, runs, Some(vec![0])),
    )
    .await;
    let call = renderer.call().await;
    assert_eq!(
        (
            &call.request["rendition_kind"],
            &call.request["hidden_runs"]
        ),
        (&json!("text"), &expected_runs)
    );
    assert_eq!(call.request["text_sha256"].is_string(), expect_hash);
    call.answer(table_render_response(cell));
    assert_eq!(
        ready_state(server, browser, saved["id"].as_str().unwrap()).await["state"],
        "ready"
    );
}

async fn assert_over_10k_docx_keeps_visual_renditions(
    server: &Server,
    browser: &Value,
    (agent, task): (&Value, &Value),
    renderer: &mut Renderer,
) {
    let runs: Vec<Value> = (0..10_001)
        .map(|i| json!({"start": i * 2, "end": i * 2 + 1, "kind": "hidden_style"}))
        .collect();
    let saved = send_inline_clean(
        server,
        (agent, task),
        ("many.docx", b"PK"),
        renderer,
        extract_json(&"ab".repeat(10_001), Value::Array(runs), Some(vec![0])),
    )
    .await;
    for _ in 0..2 {
        let call = renderer.call().await;
        match call.request["rendition_kind"].as_str().unwrap() {
            "still" => call.answer(rendered(pack(PNG, STILL), json!({"pages": 1}))),
            "pages" => call.answer(rendered(pack(PNG, PAGES), json!({"pages": 1}))),
            other => {
                assert_eq!(other, "still");
            }
        }
    }
    let id = saved["id"].as_str().unwrap();
    rendition_state(server, browser, id, ("still", "ready")).await;
    let body = rendition_state(server, browser, id, ("pages", "ready")).await;
    assert_eq!(
        body["renditions"][2],
        json!({"kind":"text","state":"failed","reason":"failed","parts":0})
    );
}

#[tokio::test]
async fn person_upload_commits_office_file_after_extract() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let cli = cli_login_in(&server, &browser, "team").await;
    assert_web_person_draft(&server, &agent, &browser, &task, &mut renderer).await;
    let finish_path = format!(
        "{}/tasks/{}/finish",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    let done = request(
        &server,
        &agent,
        Method::POST,
        &finish_path,
        json!({"state":"done","result":{"headline":"Done"}}),
    )
    .await;
    assert_eq!(done.status(), StatusCode::OK);
    let cli_saved = upload_person_office(
        &server,
        (&cli, &task),
        ("cli.docx", false),
        &mut renderer,
        extract_json("Final CLI text", json!([]), Some(vec![0])),
    )
    .await;
    assert_eq!(
        (
            &cli_saved["scanned"],
            &cli_saved["state"],
            &cli_saved["added_by"]["name"]
        ),
        (&json!(true), &json!("final"), &json!(TEST_USERNAME))
    );
    assert_person_task_file(&server, &agent, &task, cli_saved["id"].as_str().unwrap()).await;
    assert_eq!(
        call(
            &server,
            &agent,
            "get_file",
            json!({"file_id": cli_saved["id"]})
        )
        .await["text"],
        "Final CLI text"
    );
    server.stop().await;
}

async fn assert_person_task_file(server: &Server, agent: &Value, task: &Value, file_id: &str) {
    let seen = call(
        server,
        agent,
        "get_task",
        json!({"task_id": task["task_id"]}),
    )
    .await;
    let added = seen["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == file_id)
        .unwrap();
    assert!(added["added_by"]["name"] == TEST_USERNAME && added.get("agent_id").is_none());
}

async fn assert_web_person_draft(
    server: &Server,
    agent: &Value,
    browser: &Value,
    task: &Value,
    renderer: &mut Renderer,
) {
    let hidden = json!([{"start":7,"end":13,"kind":"hidden_style"}]);
    let saved = upload_person_office(
        server,
        (browser, task),
        ("web.docx", true),
        renderer,
        extract_json("VisibleSecret", hidden, Some(vec![0])),
    )
    .await;
    assert_eq!(
        (
            &saved["scanned"],
            &saved["state"],
            &saved["added_by"]["name"]
        ),
        (&json!(true), &json!("draft"), &json!(TEST_USERNAME))
    );
    assert_person_task_file(server, agent, task, saved["id"].as_str().unwrap()).await;
    let read = call(server, agent, "get_file", json!({"file_id": saved["id"]})).await;
    assert_eq!(
        (&read["text"], &read["hidden_runs"]),
        (&json!("Visible"), &json!(1))
    );
}

async fn upload_person_office(
    server: &Server,
    session_task: (&Value, &Value),
    (name, internal): (&str, bool),
    renderer: &mut Renderer,
    extract: Response,
) -> Value {
    let req = person_upload_req(
        server,
        session_task,
        &Uuid::now_v7().to_string(),
        inline_body(name, b"PK"),
        internal,
    )
    .await;
    let up = tokio::spawn(req.send());
    next_extract_call(renderer).await.answer(extract);
    up.await.unwrap().unwrap().json().await.unwrap()
}

#[tokio::test]
async fn person_upload_refuses_office_file_when_text_holds_secret() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let key = Uuid::now_v7().to_string();
    let req = person_upload_req(
        &server,
        (&browser, &task),
        &key,
        inline_body("bad.docx", b"PK"),
        true,
    )
    .await;
    let up = tokio::spawn(req.send());
    next_extract_call(&mut renderer).await.answer(extract_json(
        "Page 1\npassword=secret12",
        json!([]),
        Some(vec![0, 7]),
    ));
    let p = assert_problem(
        up.await.unwrap().unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "file.secret_found",
    )
    .await;
    let detail = p["detail"].as_str().unwrap();
    assert!(
        detail.contains("page 2") && !detail.contains("secret12"),
        "{p}"
    );
    assert_eq!(
        list_page(
            &server,
            &agent,
            &format!("{}/files", namespace_space_path(SPACE)),
            &[]
        )
        .await["items"],
        json!([])
    );
    let repeat = person_upload_req(
        &server,
        (&browser, &task),
        &key,
        inline_body("bad.docx", b"PK"),
        true,
    )
    .await
    .send()
    .await
    .unwrap();
    assert_problem(
        repeat,
        StatusCode::UNPROCESSABLE_ENTITY,
        "file.secret_found",
    )
    .await;
    server.stop().await;
}

async fn run_sign_out_mid_scan_case(cli_mode: bool) {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let cred = if cli_mode {
        cli_login_in(&server, &browser, "team").await
    } else {
        browser
    };
    let key = Uuid::now_v7().to_string();
    let req = person_upload_req(
        &server,
        (&cred, &task),
        &key,
        inline_body("out.docx", b"PK"),
        !cli_mode,
    )
    .await;
    let upload = tokio::spawn(req.send());
    let call = renderer.call().await;
    let (source, grant) = (call.source().to_owned(), call.grant().to_owned());
    sign_out_now(&server, &cred, cli_mode).await;
    call.answer(extract_json(
        "Clean after sign out",
        json!([]),
        Some(vec![0]),
    ));
    let resp1 = timeout(TEST_TIMEOUT, upload)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_problem(
        resp1,
        StatusCode::SERVICE_UNAVAILABLE,
        "idempotency.in_progress",
    )
    .await;
    wait_grant_revoked(&server, &source, &grant).await;
    assert_task_files_empty(&server, &agent, &task).await;
    let expected = if cli_mode {
        "cli_sign_in.ended"
    } else {
        "session.ended"
    };
    assert_person_repeat_problem(
        &server,
        (&cred, &task),
        (&key, "out.docx", !cli_mode),
        (StatusCode::UNAUTHORIZED, expected),
    )
    .await;
    server.stop().await;
}

async fn sign_out_now(server: &Server, cred: &Value, cli_mode: bool) {
    let tok = cred["access_token"].as_str().unwrap();
    let req = if cli_mode {
        server
            .client
            .delete(format!("{}/v1/sign-in", server.api_base()))
    } else {
        server.internal(Method::DELETE, "/v1/sign-in", "127.0.0.1")
    };
    assert_eq!(
        req.bearer_auth(tok).send().await.unwrap().status(),
        StatusCode::OK
    );
}

async fn assert_person_repeat_problem(
    server: &Server,
    cred_task: (&Value, &Value),
    (key, name, internal): (&str, &str, bool),
    (status, code): (StatusCode, &str),
) {
    let rep = person_upload_req(server, cred_task, key, inline_body(name, b"PK"), internal)
        .await
        .send()
        .await
        .unwrap();
    assert_problem(rep, status, code).await;
}

async fn assert_task_files_empty(server: &Server, agent: &Value, task: &Value) {
    assert_eq!(
        call(
            server,
            agent,
            "get_task",
            json!({"task_id": task["task_id"]})
        )
        .await["files"],
        json!([])
    );
}

#[tokio::test]
async fn person_upload_does_not_commit_when_sign_in_ends_mid_scan() {
    run_sign_out_mid_scan_case(false).await;
    run_sign_out_mid_scan_case(true).await;
}

#[tokio::test]
async fn person_upload_does_not_commit_when_demoted_to_viewer_mid_scan() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (owner, agent, task) = prepare(&server).await;
    let members = format!("{}/members", namespace_space_path(SPACE));
    let invite = request(
        &server,
        &owner,
        Method::POST,
        &members,
        json!({"person": "bob", "role": "contributor"}),
    )
    .await;
    assert_eq!(invite.status(), StatusCode::CREATED);
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let key = Uuid::now_v7().to_string();
    let req = person_upload_req(
        &server,
        (&bob, &task),
        &key,
        inline_body("demote.docx", b"PK"),
        true,
    )
    .await;
    let upload = tokio::spawn(req.send());
    let call = renderer.call().await;
    let (source, grant) = (call.source().to_owned(), call.grant().to_owned());
    let demote = request(
        &server,
        &owner,
        Method::PATCH,
        &format!("{members}/bob"),
        json!({"role": "viewer", "confirm": true}),
    )
    .await;
    assert_eq!(demote.status(), StatusCode::OK);
    call.answer(extract_json(
        "Clean after demotion",
        json!([]),
        Some(vec![0]),
    ));
    wait_grant_revoked(&server, &source, &grant).await;
    assert_problem(
        upload.await.unwrap().unwrap(),
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_task_files_empty(&server, &agent, &task).await;
    assert_person_repeat_problem(
        &server,
        (&bob, &task),
        (&key, "demote.docx", true),
        (StatusCode::FORBIDDEN, "access.role_not_allowed"),
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn person_upload_refuses_office_file_when_name_taken() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let p_store: Value = server
        .internal(
            Method::POST,
            &format!(
                "/v1/namespaces/{}/spaces/{}/tasks/{}/upload",
                server.team_id().await,
                server.space_id(),
                task["task_id"].as_str().unwrap()
            ),
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"name": "report.docx", "size": 2}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let p_path = format!(
        "/v1/namespaces/{}/spaces/{}/files/{}/upload?store={}",
        server.team_id().await,
        server.space_id(),
        p_store["file"]["id"].as_str().unwrap(),
        p_store["id"].as_str().unwrap()
    );
    server
        .internal(Method::POST, &format!("{p_path}&offset=0"), "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .header("content-type", "application/octet-stream")
        .body(b"PK".to_vec())
        .send()
        .await
        .unwrap();
    send_inline_clean(
        &server,
        (&agent, &task),
        ("report.docx", b"PK"),
        &mut renderer,
        extract_json("Agent first", json!([]), Some(vec![0])),
    )
    .await;
    let rep_a = server
        .internal(Method::POST, &format!("{p_path}&sent=2"), "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .send()
        .await
        .unwrap();
    assert_problem(rep_a, StatusCode::CONFLICT, "file.store_name_taken").await;
    person_name_taken_mid_scan_daemon(&server, (&agent, &browser, &task), &mut renderer).await;
    server.stop().await;
}

async fn person_name_taken_mid_scan_daemon(
    server: &Server,
    (agent, browser, task): (&Value, &Value, &Value),
    renderer: &mut Renderer,
) {
    let key = Uuid::now_v7().to_string();
    let req = person_upload_req(
        server,
        (browser, task),
        &key,
        inline_body("notes.docx", b"PK"),
        true,
    )
    .await;
    let person_up = tokio::spawn(req.send());
    let person_call = next_extract_call(renderer).await;
    let (p_src, p_grant) = (
        person_call.source().to_owned(),
        person_call.grant().to_owned(),
    );
    let ak = Uuid::now_v7().to_string();
    let agent_up = tokio::spawn(
        agent_upload_req(server, (agent, task), &ak, inline_body("notes.docx", b"PK")).send(),
    );
    let agent_call = loop {
        let c = next_extract_call(renderer).await;
        if c.source() != p_src {
            break c;
        }
        c.answer(extract_json("unexpected", json!([]), Some(vec![0])));
    };
    agent_call.answer(extract_json("Agent first", json!([]), Some(vec![0])));
    assert_eq!(
        agent_up.await.unwrap().unwrap().status(),
        StatusCode::CREATED
    );
    person_call.answer(extract_json("Person second", json!([]), Some(vec![0])));
    wait_grant_revoked(server, &p_src, &p_grant).await;
    assert_problem(
        person_up.await.unwrap().unwrap(),
        StatusCode::CONFLICT,
        "file.store_name_taken",
    )
    .await;
    assert_single_agent_version(server, agent, task).await;
    let rep = person_upload_req(
        server,
        (browser, task),
        &key,
        inline_body("notes.docx", b"PK"),
        true,
    )
    .await
    .send()
    .await
    .unwrap();
    assert_problem(rep, StatusCode::CONFLICT, "file.store_name_taken").await;
}

async fn assert_single_agent_version(server: &Server, agent: &Value, task: &Value) {
    let files = call(
        server,
        agent,
        "get_task",
        json!({"task_id": task["task_id"]}),
    )
    .await["files"]
        .clone();
    let notes: Vec<_> = files
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["file_name"] == "notes.docx")
        .collect();
    assert_eq!(notes.len(), 1, "{files}");
    assert_eq!(
        (&notes[0]["version"], notes[0]["agent_id"].is_string()),
        (&json!(1), true)
    );
}

#[tokio::test]
async fn goal_check_office_upload_scans_before_recording_finding() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (owner, agent, _) = prepare(&server).await;
    let goals = format!("{}/goals", namespace_space_path(SPACE));
    let goal_in = json!({"title":"Launch","outcome":"Ready","checks":[{"wording":"Verified"}],"due":"2099-12-31"});
    assert_eq!(
        request(&server, &owner, Method::POST, &goals, goal_in)
            .await
            .status(),
        StatusCode::CREATED
    );
    let findings = format!("{goals}/G-1/checks/C-1/findings");
    let ok_body = json!({"verdict":"pass","wording_version":1,"file":{"name":"proof.docx","content":BASE64_STANDARD.encode(b"PK"),"encoding":"base64"}});
    let up1 = tokio::spawn(
        server
            .internal(Method::POST, &findings, "127.0.0.1")
            .bearer_auth(owner["access_token"].as_str().unwrap())
            .json(&ok_body)
            .send(),
    );
    next_extract_call(&mut renderer).await.answer(extract_json(
        "Clean goal proof",
        json!([]),
        Some(vec![0]),
    ));
    let resp1 = up1.await.unwrap().unwrap();
    assert_eq!(resp1.status(), StatusCode::CREATED);
    let rec: Value = resp1.json().await.unwrap();
    let file_id = rec["finding"]["evidence"]["file"]["id"].as_str().unwrap();
    assert_eq!(
        call(&server, &agent, "get_file", json!({"file_id": file_id})).await["text"],
        "Clean goal proof"
    );
    let bad_body = json!({"verdict":"pass","wording_version":1,"file":{"name":"bad.docx","content":BASE64_STANDARD.encode(b"PK"),"encoding":"base64"}});
    let up2 = tokio::spawn(
        server
            .internal(Method::POST, &findings, "127.0.0.1")
            .bearer_auth(owner["access_token"].as_str().unwrap())
            .json(&bad_body)
            .send(),
    );
    next_extract_call(&mut renderer).await.answer(extract_json(
        "password=secret12",
        json!([]),
        Some(vec![0]),
    ));
    assert_problem(
        up2.await.unwrap().unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "file.secret_found",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn goal_check_office_upload_returns_goal_refusal_when_goal_ends_mid_scan() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (owner, _, _) = prepare(&server).await;
    let goals = format!("{}/goals", namespace_space_path(SPACE));
    let goal_in = json!({"title":"Launch","outcome":"Ready","checks":[{"wording":"Verified"}],"due":"2099-12-31"});
    assert_eq!(
        request(&server, &owner, Method::POST, &goals, goal_in)
            .await
            .status(),
        StatusCode::CREATED
    );
    let findings = format!("{goals}/G-1/checks/C-1/findings");
    let body = json!({"verdict":"pass","wording_version":1,"file":{"name":"proof.docx","content":BASE64_STANDARD.encode(b"PK"),"encoding":"base64"}});
    let key = Uuid::now_v7().to_string();
    let up = tokio::spawn(
        server
            .internal(Method::POST, &findings, "127.0.0.1")
            .bearer_auth(owner["access_token"].as_str().unwrap())
            .header("Idempotency-Key", &key)
            .json(&body)
            .send(),
    );
    let call = next_extract_call(&mut renderer).await;
    assert_eq!(
        request(
            &server,
            &owner,
            Method::POST,
            &format!("{goals}/G-1/drop"),
            json!({"reason":"Stopped","confirm":true}),
        )
        .await
        .status(),
        StatusCode::OK
    );
    call.answer(extract_json("Clean after drop", json!([]), Some(vec![0])));
    assert_problem(
        up.await.unwrap().unwrap(),
        StatusCode::CONFLICT,
        "goal.state_invalid",
    )
    .await;
    let repeat = server
        .internal(Method::POST, &findings, "127.0.0.1")
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .header("Idempotency-Key", &key)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_problem(repeat, StatusCode::CONFLICT, "goal.state_invalid").await;
    server.stop().await;
}
