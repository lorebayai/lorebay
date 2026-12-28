use axum::body::Body;
use axum::http::StatusCode as Answer;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use base64::{Engine, prelude::BASE64_STANDARD};
use lorebay_types::sha256_hex;
use reqwest::{Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

use crate::accounts::account_stop::cli_login_in;
use crate::agents::agent_files::helpers::{prepare, registration};
use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, STARTUP_TIMEOUT, Server, TEST_PASSWORD, TEST_USERNAME, call,
    create_password_session_ok, namespace_space_path, request, request_body,
};
use crate::previews_renderer::{
    Call, JSON, PAGES, PNG, Renderer, STILL, assert_refused, pack, read, rendered,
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
    assert_refused(server, call.source(), Some("wrong")).await;
}

#[tokio::test]
async fn upload_file_keeps_one_version_when_office_call_is_repeated() {
    let mut renderer = Renderer::start().await;
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| {
            renderer.configure(settings);
            settings["release"]["previews"] = json!(false);
        },
    )
    .await;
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
    assert_extract_request_and_source(server, &call, b"PK").await;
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
    let saved: Value = resp.json().await.unwrap();
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["scanned"], true);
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
    let saved: Value = resp.json().await.unwrap();
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["scanned"], true);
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
async fn person_upload_wires_browser_and_cli_callers_to_extract() {
    let mut renderer = Renderer::start().await;
    let server = renderer.lorebayd().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let cli = cli_login_in(&server, &browser, "team").await;
    for (credential, internal, name) in [(&browser, true, "web.docx"), (&cli, false, "cli.docx")] {
        let req = person_upload_req(
            &server,
            (credential, &task),
            &Uuid::now_v7().to_string(),
            inline_body(name, b"PK"),
            internal,
        )
        .await;
        let upload = tokio::spawn(req.send());
        next_extract_call(&mut renderer).await.answer(extract_json(
            "Person text",
            json!([]),
            Some(vec![0]),
        ));
        let response = upload.await.unwrap().unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let saved: Value = response.json().await.unwrap();
        assert_eq!(saved["scanned"], true);
        assert_eq!(
            call(&server, &agent, "get_file", json!({"file_id": saved["id"]})).await["text"],
            "Person text"
        );
    }
    server.stop().await;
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
    server.stop().await;
}
