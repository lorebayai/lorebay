use std::time::Duration;

use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::agents::agent_files::helpers::{complete, prepare, registration};
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem,
    create_password_session_ok, observe_postgres_event_log, password_session, request,
};
use crate::tasks::helpers::SPACE;

// Close to the 1 MiB an inline upload takes, at 33 bytes a mask.
const MASK_CHAIN_LENGTH: usize = 30_000;
const LOGO_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60">
<rect width="60" height="60" fill="#c00000"/>
<text x="62" y="30" font-size="12">Logo &#x4E2D;&#x6587;</text>
<image x="0" y="0" width="60" height="60" href="/srv/private/badge.png"/>
</svg>"##;

#[tokio::test]
async fn get_file_preview_reads_ready_for_images_and_svgs() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    // turned.jpg is 80 × 40 with a quarter turn in its orientation tag; moving.gif repeats its first frame.
    let cases: [(&str, &[u8], u32, u32); 4] = [
        (
            "turned.jpg",
            include_bytes!("../fixtures/turned.jpg"),
            40,
            80,
        ),
        (
            "moving.gif",
            include_bytes!("../fixtures/moving.gif"),
            60,
            30,
        ),
        (
            "moving.webp",
            include_bytes!("../fixtures/moving.webp"),
            60,
            30,
        ),
        ("logo.svg", LOGO_SVG.as_bytes(), 120, 60),
    ];
    for (name, bytes, width, height) in cases {
        let file = store_inline(&server, &agent, &task, name, bytes).await;
        let id = file["id"].as_str().unwrap();
        let body = ready_state(&server, &browser, id).await;
        assert_eq!(body["state"], "ready", "{name}");
        assert!(body["reason"].is_null() && body["detail"].is_null());
        assert_eq!(
            body["renditions"],
            json!([
                {"kind":"still","state":"ready","reason":null,"parts":3},
                {"kind":"display","state":"ready","reason":null,"parts":1},
            ]),
            "{name}"
        );
        assert_eq!(
            body["facts"],
            json!({"width":width,"height":height,"pages":null,"slide_hashes":null,"duration_ms":null,"rows":null,"columns":null,"sheets":null,"entries":null,"frame_interval_ms":null,"plays_from_source":null}),
            "{name}"
        );
        assert!(body["changed_slides"].is_null());
        let version = body["version_id"].as_str().unwrap();
        Uuid::parse_str(version).unwrap();
        let response = preview(&server, &browser, id, version).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert!(!response.headers().contains_key("etag"));
        assert_eq!(response.json::<Value>().await.unwrap(), body);
    }
    server.stop().await;
}

#[tokio::test]
async fn get_file_preview_reads_ready_for_text_files() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let notes = format!(
        concat!(
            "# Plan \u{8BA1}\u{5212}\n\n**Note:** \u{4E2D}\u{6587} <!-- secret --> *done*\n\n",
            "3. three\n\n> quoted\n\n```text\na\nb\n```\n\n| Name |\n| --- |\n| a |\n\n",
            "![Logo](logo.png)\n\n---\n\n<div>raw</div>\n\n{} word\n",
        ),
        ">".repeat(40)
    );
    let report = format!(
        "{}\n\u{4E2D}\u{6587} cafe\u{301} \u{1}\n",
        "long ".repeat(200)
    );
    let cases = [
        ("notes.md", notes.as_str()),
        ("report.txt", report.as_str()),
        (
            "main.rs",
            "fn main() {\n\tlet name = \"\u{4E2D}\u{6587}\";\n}\n",
        ),
        ("data.json", r#"{"a": 1}"#),
    ];
    for (name, text) in cases {
        let file = store_inline(&server, &agent, &task, name, text.as_bytes()).await;
        let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
        assert_eq!(body["state"], "ready", "{name}");
        assert!(body["reason"].is_null() && body["detail"].is_null());
        assert_eq!(
            body["renditions"],
            json!([
                {"kind":"still","state":"ready","reason":null,"parts":3},
                {"kind":"text","state":"ready","reason":null,"parts":1},
            ]),
            "{name}"
        );
        assert_eq!(
            body["facts"],
            json!({"width":null,"height":null,"pages":null,"slide_hashes":null,"duration_ms":null,"rows":null,"columns":null,"sheets":null,"entries":null,"frame_interval_ms":null,"plays_from_source":null}),
            "{name}"
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn get_file_preview_reads_failed_when_image_cannot_be_drawn() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let chain = mask_chain();
    for (name, bytes) in [
        ("broken.png", b"ok".as_slice()),
        ("masks.svg", chain.as_bytes()),
    ] {
        let file = store_inline(&server, &agent, &task, name, bytes).await;
        let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
        assert_eq!(body["state"], "failed", "{name}");
        assert_eq!(body["reason"], "failed", "{name}");
    }
    let file = inline(&server, &agent, &task, "photo.png").await;
    let body = ready_state(&server, &browser, file["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "ready");
    server.stop().await;
}

#[tokio::test]
async fn get_file_preview_reads_failed_when_over_limit_or_without_preview() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let big = large_image(&server, &agent, &task).await;
    let response = preview(&server, &browser, big["file"]["id"].as_str().unwrap(), "1").await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["state"], "failed");
    assert_eq!(body["reason"], "over_limit");
    assert_eq!(body["detail"], "52 MB; previews stop at 40 MB");
    assert_eq!(body["renditions"], json!([]));
    for name in ["empty.pdf", "clip.mp4", "song.mp3", "blob.bin"] {
        let file = inline(&server, &agent, &task, name).await;
        let response = preview(&server, &browser, file["id"].as_str().unwrap(), "1").await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["state"], "failed");
        assert_eq!(body["reason"], "no_preview");
        assert_eq!(body["detail"], "no preview for this kind");
        assert_eq!(body["renditions"], json!([]));
    }
    server.stop().await;
}

#[tokio::test]
async fn get_file_preview_refuses_other_callers_namespaces_and_versions() {
    let server = Server::restart_with_users_configured(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| settings["release"]["previews"] = json!(true),
    )
    .await;
    let (person, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = inline(&server, &agent, &task, "notes.md").await;
    let id = file["id"].as_str().unwrap();
    for caller in [&person, &agent] {
        assert_problem(
            preview(&server, caller, id, "1").await,
            StatusCode::FORBIDDEN,
            "caller.browser_only",
        )
        .await;
    }
    assert_preview_versions(&server, &browser, id).await;
    let path = preview_path(id, "1");
    assert_preview_namespaces(&server, &browser, &person, &path).await;
    server.stop().await;
}

#[tokio::test]
async fn preview_text_reads_plain_text_lines() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let text = "one\r\ntwo\u{200B}x\nthree\n".as_bytes();
    let file = store_inline(&server, &agent, &task, "report.txt", text).await;
    let id = file["id"].as_str().unwrap();
    let body = text_state(&server, &browser, id, "ready").await;
    assert!(body["reason"].is_null() && body["detail"].is_null());
    let lines = json!({"form":"lines","language":null,"lines":[
        {"number":1,"spans":[{"text":"one","marks":[]}]},
        {"number":2,"spans":[{"text":"two","marks":[]},{"text":"\u{200B}","marks":["hidden"]},{"text":"x","marks":[]}]},
        {"number":3,"spans":[{"text":"three","marks":[]}]},
    ],"cut":null,"hidden_runs":1});
    for version in ["1", body["version_id"].as_str().unwrap()] {
        let response = preview_text(&server, &browser, id, version).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.json::<Value>().await.unwrap(), lines);
    }
    server.stop().await;
}

#[tokio::test]
async fn preview_text_cuts_long_plain_text() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let text = "x\n".repeat(5_001);
    let file = store_inline(&server, &agent, &task, "long.log", text.as_bytes()).await;
    let id = file["id"].as_str().unwrap();
    text_state(&server, &browser, id, "ready").await;
    let response = preview_text(&server, &browser, id, "1").await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["lines"].as_array().unwrap().len(), 5_000);
    assert_eq!(
        body["cut"],
        json!({"shown":5_000,"total":5_001,"unit":"lines"})
    );
    server.stop().await;
}

#[tokio::test]
async fn preview_text_reads_highlighted_code_and_json() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let code = "// a\u{200B}b\nfn main() {}\n".as_bytes();
    let file = store_inline(&server, &agent, &task, "main.rs", code).await;
    let id = file["id"].as_str().unwrap();
    text_state(&server, &browser, id, "ready").await;
    let response = preview_text(&server, &browser, id, "1").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.json::<Value>().await.unwrap(), highlighted_rust());
    let data = br#"{"a": 1}"#;
    let file = store_inline(&server, &agent, &task, "data.json", data).await;
    let id = file["id"].as_str().unwrap();
    text_state(&server, &browser, id, "ready").await;
    let response = preview_text(&server, &browser, id, "1").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.json::<Value>().await.unwrap(), highlighted_json());
    server.stop().await;
}

#[tokio::test]
async fn preview_text_reads_markdown_blocks() {
    let text = concat!(
        "# Title\n\n",
        "Some *emphasis*, **strong**, ~~strike~~, `code` and a [link](https://example.com/a).\n\n",
        "A <!-- secret --> <br> comment\nover two  \nlines.\n\n",
        "3. three\n4. four\n   1. nested\n\n",
        "> quoted\n\n",
        "```rust\nfn main() {}\n```\n\n",
        "| Name | Value |\n| --- | --- |\n| a | **b** |\n\n",
        "![Logo](logo.png)\n\n",
        "---\n\n",
        "<div>raw</div>\n",
    );
    let body = text_of("notes.md", text).await;
    assert_eq!(body, markdown_document());
}

#[tokio::test]
async fn preview_text_places_markdown_images() {
    let text = concat!(
        "before ![alt](a.png) after\n\n",
        "![one](1.svg) ![two](2.svg)\n\n",
        "- item ![i](i.png) tail\n\n",
        "| badge |\n| --- |\n| [![ci](ci.svg)](https://ci.example) |\n| ![plain](p.svg) |\n",
    );
    let body = text_of("notes.md", text).await;
    assert_eq!(body["blocks"], markdown_images());
}

#[tokio::test]
async fn preview_text_drops_classes_when_line_is_long() {
    let text = format!("// {}\nfn main() {{}}\n", "a".repeat(4_094));
    let body = text_of("long.rs", &text).await;
    assert_eq!(body["language"], "Rust");
    let spans: Vec<&Value> = body["lines"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|line| line["spans"].as_array().unwrap())
        .collect();
    assert_eq!(spans.len(), 2);
    assert!(spans.iter().all(|span| span.get("token").is_none()));
}

#[tokio::test]
async fn preview_text_cuts_long_markdown() {
    let text = format!("{}omitted\n", "x\n".repeat(5_000));
    let body = text_of("long.md", &text).await;
    assert_eq!(
        body["cut"],
        json!({"shown":5_000,"total":5_001,"unit":"lines"})
    );
    assert!(!body["blocks"].to_string().contains("omitted"));
}

#[tokio::test]
async fn preview_text_keeps_text_of_deeply_nested_markdown() {
    let text = format!("{} word\n", ">".repeat(10_000));
    let body = text_of("deep.md", &text).await;
    assert!(body["blocks"].to_string().contains("\"word\""));
}

#[tokio::test]
async fn preview_text_reads_csv_as_a_table() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let csv = concat!(
        "\u{FEFF}name,note\r\n",
        "\"Lamp, desk\",\"two\nlines\"\r\n",
        "\r\n",
        "\"say \"\"hi\"\"\",a\u{200B}b,extra\n",
        "x<!--c,d-->y,\n",
    );
    let file = store_inline(&server, &agent, &task, "data.csv", csv.as_bytes()).await;
    let id = file["id"].as_str().unwrap();
    let body = text_state(&server, &browser, id, "ready").await;
    assert_eq!(body["state"], "ready");
    assert!(body["reason"].is_null() && body["detail"].is_null());
    assert_eq!(
        body["renditions"],
        json!([{"kind":"text","state":"ready","reason":null,"parts":1}])
    );
    assert_eq!(
        body["facts"],
        json!({"width":null,"height":null,"pages":null,"slide_hashes":null,"duration_ms":null,"rows":4,"columns":3,"sheets":null,"entries":null,"frame_interval_ms":null,"plays_from_source":null})
    );
    let table = json!({"form":"table","sheets":[{"name":null,"rows_total":4,"columns_total":3,"rows":[["name","note"],["Lamp, desk","two\nlines"],["say \"hi\"","ab","extra"],["x","y",""]]}],"cut":null,"hidden_runs":3});
    for version in ["1", body["version_id"].as_str().unwrap()] {
        let response = preview_text(&server, &browser, id, version).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.json::<Value>().await.unwrap(), table);
    }
    server.stop().await;
}

#[tokio::test]
async fn preview_text_cuts_a_long_csv() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let wide = "é".repeat(5_200);
    let cases = [
        (
            "many.csv",
            "a,b,c,d,e,f,g,h,i\n".repeat(1_240),
            1_240,
            9,
            200,
            None,
        ),
        (
            "wide.csv",
            format!("{wide}\n").repeat(100),
            100,
            1,
            96,
            Some(wide),
        ),
    ];
    for (name, csv, total_rows, columns, shown, cell) in cases {
        let file = store_inline(&server, &agent, &task, name, csv.as_bytes()).await;
        let id = file["id"].as_str().unwrap();
        let preview = text_state(&server, &browser, id, "ready").await;
        assert_eq!(
            (&preview["facts"]["rows"], &preview["facts"]["columns"]),
            (&json!(total_rows), &json!(columns))
        );
        let response = preview_text(&server, &browser, id, "1").await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = response.json().await.unwrap();
        let sheet = &body["sheets"][0];
        let rows = sheet["rows"].as_array().unwrap();
        assert_eq!(
            (&sheet["rows_total"], &sheet["columns_total"], rows.len()),
            (&json!(total_rows), &json!(columns), shown)
        );
        if let Some(cell) = cell {
            assert!(rows.iter().all(|row| row == &json!([cell])));
        }
        assert_eq!(
            body["cut"],
            json!({"shown":shown,"total":total_rows,"unit":"rows"})
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn preview_text_hides_every_run_across_a_long_csv() {
    // 2,000 runs: both the stored run list and the text pass one 64 KiB frame.
    let shown = format!("{}y", "x".repeat(40));
    let cell = format!("{}\u{200B}y", "x".repeat(40));
    let row = [cell.as_str(); 10].join(",");
    let body = text_of("hidden.csv", &format!("{row}\n").repeat(200)).await;
    assert_eq!(body["hidden_runs"], 2_000);
    assert!(body["cut"].is_null());
    assert_eq!(body["sheets"][0]["rows"], json!(vec![vec![shown; 10]; 200]));
}

#[tokio::test]
async fn preview_text_refuses_unready_absent_and_other_callers() {
    let server = Server::restart_with_users_configured(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| settings["release"]["previews"] = json!(true),
    )
    .await;
    let (person, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    // Each of the link's 8,000 spans repeats its address, so the blocks pass the rendition's bound.
    let text = format!(
        "[{}](https://example.com/{})",
        "`a`b".repeat(4_000),
        "c".repeat(200_000)
    );
    let markdown = store_inline(&server, &agent, &task, "notes.md", text.as_bytes()).await;
    let id = markdown["id"].as_str().unwrap();
    text_state(&server, &browser, id, "failed").await;
    let response = preview_text(&server, &browser, id, "1").await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "previews.not_ready");
    assert_eq!(body["state"], "failed");
    assert_eq!(body["reason"], "failed");
    assert_eq!(body["exit_code"], 1);
    let image = inline(&server, &agent, &task, "photo.png").await;
    let response = preview_text(&server, &browser, image["id"].as_str().unwrap(), "1").await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    let file = inline(&server, &agent, &task, "report.txt").await;
    let id = file["id"].as_str().unwrap();
    for caller in [&person, &agent] {
        let response = preview_text(&server, caller, id, "1").await;
        assert_problem(response, StatusCode::FORBIDDEN, "caller.browser_only").await;
    }
    let path = format!("{}/text", preview_path(id, "1"));
    assert_preview_namespaces(&server, &browser, &person, &path).await;
    server.stop().await;
}

/// Stores `text` as `name` on a server of its own and reads its preview text once it is ready.
async fn text_of(name: &str, text: &str) -> Value {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let file = store_inline(&server, &agent, &task, name, text.as_bytes()).await;
    let id = file["id"].as_str().unwrap();
    text_state(&server, &browser, id, "ready").await;
    let response = preview_text(&server, &browser, id, "1").await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.json().await.unwrap();
    server.stop().await;
    body
}

/// An SVG whose masks each take the next as their own mask, deeper than a converter's stack.
fn mask_chain() -> String {
    let letters: Vec<char> = ('a'..='z').chain('A'..='Z').collect();
    let id = |n: usize| {
        [n / 2704, n / 52, n]
            .map(|digit| letters[digit % 52])
            .iter()
            .collect()
    };
    let masks: String = (0..MASK_CHAIN_LENGTH)
        .map(|n| {
            let (this, next): (String, String) = (id(n), id(n + 1));
            format!(r#"<mask id="{this}" mask="url(#{next})"/>"#)
        })
        .collect();
    let first: String = id(0);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">{masks}<rect width="9" height="9" mask="url(#{first})"/></svg>"#
    )
}

fn highlighted_rust() -> Value {
    json!({"form":"lines","language":"Rust","lines":[
        {"number":1,"spans":[
            {"text":"//","marks":[],"token":"punctuation"},
            {"text":" a","marks":[],"token":"comment"},
            {"text":"\u{200B}","marks":["hidden"],"token":"comment"},
            {"text":"b","marks":[],"token":"comment"},
        ]},
        {"number":2,"spans":[
            {"text":"fn","marks":[],"token":"storage"},
            {"text":" ","marks":[]},
            {"text":"main","marks":[],"token":"entity"},
            {"text":"()","marks":[],"token":"punctuation"},
            {"text":" ","marks":[]},
            {"text":"{}","marks":[],"token":"punctuation"},
        ]},
    ],"cut":null,"hidden_runs":1})
}

fn highlighted_json() -> Value {
    json!({"form":"lines","language":"JSON","lines":[
        {"number":1,"spans":[
            {"text":"{\"","marks":[],"token":"punctuation"},
            {"text":"a","marks":[],"token":"string"},
            {"text":"\":","marks":[],"token":"punctuation"},
            {"text":" ","marks":[]},
            {"text":"1","marks":[],"token":"constant"},
            {"text":"}","marks":[],"token":"punctuation"},
        ]},
    ],"cut":null,"hidden_runs":0})
}

fn markdown_document() -> Value {
    let plain = |text: &str| json!({"text":text,"marks":[]});
    let marked = |text: &str, mark: &str| json!({"text":text,"marks":[mark]});
    let block = |kind: &str, spans: Value| json!({"type":kind,"children":[],"spans":spans});
    let holder = |kind: &str, children: Value| json!({"type":kind,"children":children,"spans":[]});
    let item = |text: &str| block("item", json!([plain(text)]));
    let mut nested = holder("list", json!([item("nested")]));
    nested["level"] = json!(2);
    nested["start"] = json!(1);
    let mut four = item("four");
    four["children"] = json!([nested]);
    let mut list = holder("list", json!([item("three"), four]));
    list["level"] = json!(1);
    list["start"] = json!(3);
    let mut heading = block("heading", json!([plain("Title")]));
    heading["level"] = json!(1);
    let mut table = block("table", json!([]));
    table["rows"] = json!([
        [[plain("Name")], [plain("Value")]],
        [[plain("a")], [marked("b", "strong")]],
    ]);
    let mut image = block("image", json!([plain("Logo")]));
    image["src"] = json!("logo.png");
    json!({"form":"markdown","cut":null,"hidden_runs":1,"blocks":[
        heading,
        block("paragraph", json!([
            plain("Some "), marked("emphasis", "emphasis"), plain(", "),
            marked("strong", "strong"), plain(", "), marked("strike", "strike"), plain(", "),
            marked("code", "code"), plain(" and a "),
            {"text":"link","marks":["link"],"href":"https://example.com/a"}, plain("."),
        ])),
        block("paragraph", json!([
            plain("A "), marked("<!-- secret -->", "hidden"),
            plain(" <br> comment over two\nlines."),
        ])),
        list,
        holder("quote", json!([block("paragraph", json!([plain("quoted")]))])),
        block("code", json!([plain("fn main() {}\n")])),
        table,
        image,
        block("rule", json!([])),
        block("html_as_text", json!([plain("<div>raw</div>")])),
    ]})
}

fn markdown_images() -> Value {
    let span = |text: &str| json!({"text":text,"marks":[]});
    let block = |kind: &str, text: &str| json!({"type":kind,"children":[],"spans":[span(text)]});
    let image = |src: &str, alt: &str| {
        let mut image = block("image", alt);
        image["src"] = json!(src);
        image
    };
    let mut item = block("item", "item ");
    item["children"] = json!([image("i.png", "i"), block("paragraph", " tail")]);
    let badge = json!({"text":"ci","marks":["link"],"href":"https://ci.example"});
    let plain = json!({"text":"plain","marks":["link"],"href":"p.svg"});
    json!([
        block("paragraph", "before "),
        image("a.png", "alt"),
        block("paragraph", " after"),
        image("1.svg", "one"),
        image("2.svg", "two"),
        {"type":"list","level":1,"children":[item],"spans":[]},
        {"type":"table","children":[],"spans":[],"rows":[[[span("badge")]], [[badge]], [[plain]]]},
    ])
}

pub(crate) async fn inline(server: &Server, agent: &Value, task: &Value, name: &str) -> Value {
    let bytes = match name {
        "empty.pdf" => {
            include_bytes!("../../../../libs/rust/core/tests/fixtures/empty.pdf").as_slice()
        }
        "photo.png" => include_bytes!("../fixtures/photo.png").as_slice(),
        _ => b"ok".as_slice(),
    };
    store_inline(server, agent, task, name, bytes).await
}

pub(crate) async fn store_inline(
    server: &Server,
    agent: &Value,
    task: &Value,
    name: &str,
    bytes: &[u8],
) -> Value {
    let response = registration(server, agent, SPACE, task["task_id"].as_str().unwrap(), json!({"name":name,"size":bytes.len(),"description":"Preview source","content":BASE64_STANDARD.encode(bytes),"encoding":"base64"})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

pub(crate) async fn preview(
    server: &Server,
    caller: &Value,
    file: &str,
    version: &str,
) -> Response {
    internal_get(server, caller, &preview_path(file, version)).await
}

pub(crate) async fn preview_text(
    server: &Server,
    caller: &Value,
    file: &str,
    version: &str,
) -> Response {
    let path = format!("{}/text", preview_path(file, version));
    internal_get(server, caller, &path).await
}

fn preview_path(file: &str, version: &str) -> String {
    format!("/v1/namespaces/team/spaces/{SPACE}/files/{file}/versions/{version}/preview")
}

async fn internal_get(server: &Server, caller: &Value, path: &str) -> Response {
    server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(caller["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

pub(crate) async fn text_state(server: &Server, browser: &Value, file: &str, state: &str) -> Value {
    rendition_state(server, browser, file, ("text", state)).await
}

/// Waits until the version's rendition of `kind` reads `state`.
pub(crate) async fn rendition_state(
    server: &Server,
    browser: &Value,
    file: &str,
    (kind, state): (&str, &str),
) -> Value {
    let _event_log_visibility = observe_postgres_event_log().await;
    timeout(TEST_TIMEOUT, async {
        loop {
            let response = preview(server, browser, file, "1").await;
            let body: Value = response.json().await.unwrap();
            let renditions = body["renditions"].as_array().unwrap().iter();
            if renditions
                .filter(|rendition| rendition["kind"] == kind)
                .any(|rendition| rendition["state"] == state)
            {
                return body;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap()
}

/// Waits until the version's own state is no longer `preparing`.
pub(crate) async fn ready_state(server: &Server, browser: &Value, file: &str) -> Value {
    let _event_log_visibility = observe_postgres_event_log().await;
    timeout(TEST_TIMEOUT, async {
        loop {
            let response = preview(server, browser, file, "1").await;
            let body: Value = response.json().await.unwrap();
            if body["state"] != "preparing" {
                return body;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap()
}

pub(crate) async fn large_image(server: &Server, agent: &Value, task: &Value) -> Value {
    let response = registration(
        server,
        agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":"big.png","size":52_000_000,"description":"Large image"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut store: Value = response.json().await.unwrap();
    let mut offset = 0;
    while offset < 52_000_000 {
        let count = (52_000_000 - offset).min(8 * 1024 * 1024);
        let response = server
            .client
            .post(format!(
                "{}&offset={offset}",
                store["upload"].as_str().unwrap()
            ))
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("content-type", "application/octet-stream")
            .body(vec![0_u8; count])
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        offset += count;
    }
    store["declared_size"] = json!(52_000_000);
    let response = complete(server, agent, &store).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    store
}

async fn assert_preview_versions(server: &Server, browser: &Value, id: &str) {
    let current: Value = preview(server, browser, id, "1")
        .await
        .json()
        .await
        .unwrap();
    let uppercase = current["version_id"].as_str().unwrap().to_ascii_uppercase();
    for version in [
        "2",
        "0",
        "01",
        "abc",
        &uppercase,
        "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
    ] {
        assert_problem(
            preview(server, browser, id, version).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
}

async fn assert_preview_namespaces(server: &Server, browser: &Value, person: &Value, path: &str) {
    assert_problem(
        request(server, person, Method::GET, path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let response = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let bob: Value = response.json().await.unwrap();
    assert_problem(
        internal_get(server, &bob, path).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for caller in [browser, &bob] {
        let path = path.replacen("/namespaces/team/", "/namespaces/bob/", 1);
        let response = internal_get(server, caller, &path).await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
}
